use crate::common::{
    codec::PacketCodec,
    packet::BedSide,
    serial::{SerialError, create_framed_port},
};
use crate::config::{Config, SidesConfig};
use crate::frozen::{FrozenCommand, FrozenPacket, packet::FrozenTarget, state::FrozenState};
use crate::led::{
    IS31FL3194Controller, LedCommand, LedState, state::TOPIC_LED_STATE,
};
use crate::mqtt::publish_guaranteed_wait;
use embedded_hal::i2c::I2c;
use futures_util::{SinkExt, StreamExt, stream::SplitSink};
use jiff::{SignedDuration, Timestamp, civil::Time, tz::TimeZone};
use rumqttc::AsyncClient;
use thiserror::Error;
use tokio::sync::{mpsc, watch};
use tokio::time::{Duration, Instant, interval, sleep, sleep_until};
use tokio_serial::SerialStream;
use tokio_util::codec::Framed;

pub const PORT: &str = "/dev/ttyS1";
const BAUD: u32 = 38400;

const HWINFO_INT: Duration = Duration::from_secs(1);
const TEMP_INT: Duration = Duration::from_secs(10);
const MAX_WAKE_ATTEMPTS: u32 = 5;

struct CommandTimers {
    last_wake: Instant,
    last_hwinfo: Instant,
    last_left_temp: Instant,
    last_right_temp: Instant,
    last_prime: Instant,
}

#[derive(Error, Debug)]
pub enum FrozenError {
    #[error("Serial: {0}")]
    Serial(#[from] SerialError),
    #[error("Failed to wake up Frozen")]
    FailedToWake,
}

type Writer = SplitSink<Framed<SerialStream, PacketCodec<FrozenPacket>>, FrozenCommand>;

pub async fn run<T: I2c>(
    port: &'static str,
    mut config_rx: watch::Receiver<Config>,
    mut led: IS31FL3194Controller<T>,
    mut led_rx: mpsc::Receiver<LedCommand>,
    mut prime_rx: mpsc::Receiver<()>,
    mut client: AsyncClient,
) -> Result<(), FrozenError> {
    log::info!("Initializing Frozen Subsystem...");

    let cfg = config_rx.borrow_and_update();
    let mut led_state = LedState::from_config(&cfg.led, &cfg.water_alert);
    apply_pending_led(&mut led, &mut led_state);
    let timezone = cfg.timezone.clone();
    let mut away_mode = cfg.away_mode;
    let mut prime = cfg.prime;
    let mut side_config = cfg.profile.clone();
    let mut left_target = cfg.left_target;
    let mut right_target = cfg.right_target;
    let mut left_enabled = cfg.left_enabled;
    let mut right_enabled = cfg.right_enabled;
    let mut water_alert = cfg.water_alert.clone();
    drop(cfg);

    publish_guaranteed_wait(&mut client, TOPIC_LED_STATE, true, led_state.light_state_json()).await;

    let (mut writer, mut reader) = create_framed_port::<FrozenPacket>(port, BAUD)?.split();

    let mut state = FrozenState::default();
    state.publish_reset(&mut client).await;

    // grab hwinfo @ boot
    send_command(&mut writer, FrozenCommand::Ping).await;
    sleep(Duration::from_millis(200)).await;
    send_command(&mut writer, FrozenCommand::GetHardwareInfo).await;

    let mut interval = interval(Duration::from_millis(20));
    let mut timers = CommandTimers::default();
    let mut was_active = false;
    let mut wake_attempts = 0;
    let mut pending_prime = false;

    loop {
        let flash_deadline = led_state.next_deadline();
        tokio::select! {
            Some(result) = reader.next() => match result {
                Ok(packet) => {
                    state.handle_packet(&mut client, packet).await;

                    let is_active = state.is_active();
                    if is_active != was_active {
                        log::info!(
                            "{}",
                            if is_active {
                                "Starting profile!"
                            } else {
                                "Profile ended!"
                            }
                        );
                        was_active = is_active;
                    }
                    let warning = state.sync_water_warning(&mut client, &water_alert).await;
                    led_state.set_active(is_active);
                    led_state.set_water_warning(warning);
                    apply_pending_led(&mut led, &mut led_state);
                }
                Err(e) => {
                    log::error!("Packet decode error: {e}");
                }
            },

            Some(cmd) = led_rx.recv() => {
                match cmd {
                    LedCommand::SetLight(light_cmd) => {
                        let state_json = led_state.apply_light_command(light_cmd);
                        publish_guaranteed_wait(&mut client, TOPIC_LED_STATE, true, state_json).await;
                    }
                    LedCommand::Flash(flash_cmd) => {
                        led_state.start_flash(flash_cmd, Instant::now());
                    }
                }
                apply_pending_led(&mut led, &mut led_state);
            },

            _ = async {
                match flash_deadline {
                    Some(deadline) => sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                led_state.tick(Instant::now());
                apply_pending_led(&mut led, &mut led_state);
            },

            Some(()) = prime_rx.recv() => {
                log::info!("Immediate prime requested via MQTT");
                pending_prime = true;
            },

            // sends commands separated by 20ms
            // before sending any commands, wakes the device by sending ping + jump fw
            _ = interval.tick() => if let Some(cmd) = get_next_command(
                &mut timers,
                &state,
                &timezone,
                &away_mode,
                &prime,
                &mut pending_prime,
                &side_config,
                &left_target,
                &right_target,
                &left_enabled,
                &right_enabled,
            ) {
                let now = Instant::now();

                // ready to send command
                if state.is_awake() {
                    wake_attempts = 0;
                    send_command(&mut writer, cmd).await;
                }

                // keep trying to wake it up, give it 2 seconds every attempt
                else if now.duration_since(timers.last_wake) > Duration::from_secs(2) {
                    timers.last_wake = now;
                    wake_attempts += 1;

                    if wake_attempts > MAX_WAKE_ATTEMPTS {
                        break Err(FrozenError::FailedToWake)
                    }

                    if let Err(e) = writer.send(FrozenCommand::Ping).await {
                        log::error!("Failed to ping: {e}");
                    }
                    sleep(Duration::from_millis(200)).await;
                    if let Err(e) = writer.send(FrozenCommand::JumpToFirmware).await {
                        log::error!("Failed to send JumpToFirmware: {e}");
                    }
                }
            },

            Ok(_) = config_rx.changed() => {
                let (led_cfg, new_water_alert) = {
                    let cfg = config_rx.borrow();
                    away_mode = cfg.away_mode;
                    prime = cfg.prime;
                    side_config = cfg.profile.clone();
                    left_target = cfg.left_target;
                    right_target = cfg.right_target;
                    left_enabled = cfg.left_enabled;
                    right_enabled = cfg.right_enabled;
                    (cfg.led.clone(), cfg.water_alert.clone())
                };
                water_alert = new_water_alert;
                let warning = state.sync_water_warning(&mut client, &water_alert).await;
                led_state.set_water_warning(warning);
                led_state.update_config(&led_cfg, &water_alert);
                apply_pending_led(&mut led, &mut led_state);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn get_next_command(
    timers: &mut CommandTimers,
    state: &FrozenState,
    timezone: &TimeZone,
    away_mode: &bool,
    prime_time: &Time,
    pending_prime: &mut bool,
    side_config: &Option<SidesConfig>,
    left_target: &Option<f32>,
    right_target: &Option<f32>,
    left_enabled: &bool,
    right_enabled: &bool,
) -> Option<FrozenCommand> {
    let now = Instant::now();

    if state.hardware_info.is_none() && now.duration_since(timers.last_hwinfo) > HWINFO_INT {
        timers.last_hwinfo = now;
        return Some(FrozenCommand::GetHardwareInfo);
    }

    if *pending_prime {
        if state.is_awake() {
            *pending_prime = false;
            timers.last_prime = now;
        }
        return Some(FrozenCommand::Prime);
    }

    if now.duration_since(timers.last_left_temp) > TEMP_INT {
        let wanted_left =
            FrozenTarget::calc_wanted(timezone, away_mode, side_config, &BedSide::Left, left_target, left_enabled);
        timers.last_left_temp = now;
        if state.left_target.as_ref() != Some(&wanted_left) {
            return Some(FrozenCommand::SetTargetTemperature {
                side: BedSide::Left,
                tar: wanted_left,
            });
        }
    }

    if now.duration_since(timers.last_right_temp) > TEMP_INT {
        let wanted_right =
            FrozenTarget::calc_wanted(timezone, away_mode, side_config, &BedSide::Right, right_target, right_enabled);
        timers.last_right_temp = now;

        if state.right_target.as_ref() != Some(&wanted_right) {
            return Some(FrozenCommand::SetTargetTemperature {
                side: BedSide::Right,
                tar: wanted_right,
            });
        }
    }

    let now_local = Timestamp::now().to_zoned(timezone.clone()).time();

    // TODO verify it actually started priming
    if !away_mode
        // prime if we are within 30 seconds of prime time AND we havn't tried to prime in the last minute
        && now.duration_since(timers.last_prime) > Duration::from_secs(60)
        && now_local.duration_until(*prime_time).abs() < SignedDuration::from_secs(30)
    {
        timers.last_prime = now;
        return Some(FrozenCommand::Prime);
    }

    None
}

async fn send_command(writer: &mut Writer, cmd: FrozenCommand) {
    let name = cmd.to_string();
    log::debug!(" -> {name}");
    if let Err(e) = writer.send(cmd).await {
        log::error!("Failed to write {name}: {e}");
    }
}

fn apply_pending_led<T: I2c>(led: &mut IS31FL3194Controller<T>, led_state: &mut LedState) {
    if let Some((pattern, led_cfg)) = led_state.pending_config() {
        match led.set(&led_cfg) {
            Ok(()) => led_state.mark_applied(pattern),
            Err(e) => log::error!("Failed to set LED: {e:?}"),
        }
    }
}

impl Default for CommandTimers {
    fn default() -> Self {
        let now = Instant::now();
        let ago = now - Duration::from_secs(60);
        Self {
            last_wake: now,
            last_hwinfo: now,
            last_left_temp: ago,
            last_right_temp: ago,
            last_prime: ago,
        }
    }
}
