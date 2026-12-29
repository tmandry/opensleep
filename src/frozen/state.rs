use std::fmt;

use rumqttc::AsyncClient;

use crate::{
    common::{
        packet::{BedSide, HardwareInfo},
        serial::DeviceMode,
    },
    config::WaterAlertConfig,
    frozen::packet::{
        CondensationTelemetry, FrozenPacket, FrozenTarget, HealthTelemetry, Heartbeat,
        TemperatureUpdate, ThermostatTelemetry,
    },
    mqtt::{publish_guaranteed_wait, publish_high_freq},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WaterWarning {
    #[default]
    Ok,
    Low,
    Empty,
}

impl fmt::Display for WaterWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::Low => f.write_str("low"),
            Self::Empty => f.write_str("empty"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrozenState {
    pub device_mode: DeviceMode,
    pub temp: Option<TemperatureUpdate>,
    pub left_target: Option<FrozenTarget>,
    pub right_target: Option<FrozenTarget>,
    pub hardware_info: Option<HardwareInfo>,
    pub is_priming: Option<bool>,
    pub water_ok: Option<bool>,
    pub water_level: Option<f32>,
    level_low: bool,
    pub water_warning: Option<WaterWarning>,
    pub needs_prime: Option<u8>,
    pub leak_detected: Option<bool>,
    pub left_pump_water: Option<bool>,
    pub right_pump_water: Option<bool>,
    pub left_throttling: Option<bool>,
    pub right_throttling: Option<bool>,
}

const TOPIC_MODE: &str = "opensleep/state/frozen/mode";
const TOPIC_HWINFO: &str = "opensleep/state/frozen/hwinfo";
const TOPIC_LEFT_TEMP: &str = "opensleep/state/frozen/left_temp";
const TOPIC_RIGHT_TEMP: &str = "opensleep/state/frozen/right_temp";
const TOPIC_AMBIENT_TEMP: &str = "opensleep/state/frozen/ambient_temp";
const TOPIC_HEATSINK_TEMP: &str = "opensleep/state/frozen/heatsink_temp";
const TOPIC_LEFT_TARGET_TEMP: &str = "opensleep/state/frozen/left_target_temp";
const TOPIC_RIGHT_TARGET_TEMP: &str = "opensleep/state/frozen/right_target_temp";

const TOPIC_WATER_OK: &str = "opensleep/state/frozen/water_ok";
const TOPIC_LOW_WATER: &str = "opensleep/state/frozen/low_water";
const TOPIC_WATER_LEVEL: &str = "opensleep/state/frozen/water_level";
const TOPIC_WATER_WARNING: &str = "opensleep/state/frozen/water_warning";
const TOPIC_IS_PRIMING: &str = "opensleep/state/frozen/is_priming";
const TOPIC_NEEDS_PRIME: &str = "opensleep/state/frozen/needs_prime";
const TOPIC_LEAK_DETECTED: &str = "opensleep/state/frozen/leak_detected";

const TOPIC_LEFT_POWER: &str = "opensleep/state/frozen/left_power";
const TOPIC_RIGHT_POWER: &str = "opensleep/state/frozen/right_power";

const TOPIC_LEFT_PUMP_WATER: &str = "opensleep/state/frozen/left_pump_water";
const TOPIC_RIGHT_PUMP_WATER: &str = "opensleep/state/frozen/right_pump_water";
const TOPIC_LEFT_FLOWRATE_TEMP: &str = "opensleep/state/frozen/left_flowrate_temp";
const TOPIC_RIGHT_FLOWRATE_TEMP: &str = "opensleep/state/frozen/right_flowrate_temp";
const TOPIC_TOP_FAN_RPM: &str = "opensleep/state/frozen/top_fan_rpm";
const TOPIC_BOTTOM_FAN_RPM: &str = "opensleep/state/frozen/bottom_fan_rpm";

const TOPIC_HUB_TEMP: &str = "opensleep/state/frozen/hub_temp";
const TOPIC_HUB_HUMIDITY: &str = "opensleep/state/frozen/hub_humidity";
const TOPIC_DEW_POINT: &str = "opensleep/state/frozen/dew_point";
const TOPIC_LEFT_THROTTLING: &str = "opensleep/state/frozen/left_throttling";
const TOPIC_RIGHT_THROTTLING: &str = "opensleep/state/frozen/right_throttling";

async fn publish_if_changed<T: PartialEq + ToString>(
    slot: &mut Option<T>,
    value: T,
    client: &mut AsyncClient,
    topic: &'static str,
) -> bool {
    if slot.as_ref() != Some(&value) {
        let payload = value.to_string();
        *slot = Some(value);
        publish_guaranteed_wait(client, topic, true, payload).await;
        true
    } else {
        false
    }
}

impl FrozenState {
    pub fn is_awake(&self) -> bool {
        self.device_mode == DeviceMode::Firmware
    }

    /// Compute the current water warning state, applying hysteresis to `water_level`.
    pub fn compute_water_warning(&mut self, cfg: &WaterAlertConfig) -> WaterWarning {
        if let Some(level) = self.water_level {
            if level < cfg.low_threshold {
                self.level_low = true;
            } else if level > cfg.low_clear_threshold {
                self.level_low = false;
            }
        }
        if self.water_ok == Some(false) {
            WaterWarning::Empty
        } else if self.level_low {
            WaterWarning::Low
        } else {
            WaterWarning::Ok
        }
    }

    pub async fn sync_water_warning(
        &mut self,
        client: &mut AsyncClient,
        cfg: &WaterAlertConfig,
    ) -> WaterWarning {
        let warning = self.compute_water_warning(cfg);
        if publish_if_changed(&mut self.water_warning, warning, client, TOPIC_WATER_WARNING).await {
            log::info!("Water warning: {warning}");
        }
        warning
    }

    pub async fn set_device_mode(&mut self, client: &mut AsyncClient, mode: DeviceMode) {
        let prev = self.device_mode;
        self.device_mode = mode;

        if prev != mode {
            log::info!("Device mode: {prev:?} -> {mode:?}");
            publish_guaranteed_wait(client, TOPIC_MODE, false, mode.to_string()).await;
        }
    }

    pub fn is_active(&self) -> bool {
        self.left_target.as_ref().is_some_and(|t| t.enabled)
            || self.right_target.as_ref().is_some_and(|t| t.enabled)
    }

    pub async fn publish_reset(&self, client: &mut AsyncClient) {
        publish_guaranteed_wait(client, TOPIC_MODE, false, DeviceMode::Unknown.to_string()).await;
    }

    async fn set_water_ok(&mut self, client: &mut AsyncClient, ok: bool) {
        if publish_if_changed(&mut self.water_ok, ok, client, TOPIC_WATER_OK).await {
            publish_guaranteed_wait(client, TOPIC_LOW_WATER, true, (!ok).to_string()).await;
            if ok {
                log::info!("Water tank status: ok");
            } else {
                log::info!("Water tank status: empty");
            }
        }
    }

    async fn handle_heartbeat(&mut self, client: &mut AsyncClient, hb: Heartbeat) {
        log::debug!(
            "Heartbeat - priming: {}, water_ok: {}, capwater: {:?}, needs_prime: {:?}",
            hb.is_priming,
            hb.water_ok,
            hb.capwater,
            hb.needs_prime
        );

        publish_if_changed(&mut self.is_priming, hb.is_priming, client, TOPIC_IS_PRIMING).await;
        self.set_water_ok(client, hb.water_ok).await;

        if let Some(level) = hb.capwater {
            self.water_level = Some(level);
            publish_high_freq(client, TOPIC_WATER_LEVEL, format!("{level:.4}"));
        }

        if let Some(needs) = hb.needs_prime {
            publish_if_changed(&mut self.needs_prime, needs, client, TOPIC_NEEDS_PRIME).await;
        }
    }

    fn handle_thermostat_telemetry(&self, client: &mut AsyncClient, t: ThermostatTelemetry) {
        log::debug!(
            "Thermostat telemetry - L(en={}, target={:.2}, power={:.3}) R(en={}, target={:.2}, power={:.3})",
            t.left.enabled,
            t.left.target,
            t.left.power,
            t.right.enabled,
            t.right.target,
            t.right.power
        );
        publish_high_freq(client, TOPIC_LEFT_POWER, format!("{:.3}", t.left.power));
        publish_high_freq(client, TOPIC_RIGHT_POWER, format!("{:.3}", t.right.power));
    }

    async fn handle_health_telemetry(&mut self, client: &mut AsyncClient, h: HealthTelemetry) {
        log::debug!(
            "Health telemetry - L(water={}, rpm={}, flow_temp={:.2}) R(water={}, rpm={}, flow_temp={:.2}) Fans(top={}, bot={})",
            h.left.pump_water,
            h.left.pump_rpm,
            h.left.flowrate_temp,
            h.right.pump_water,
            h.right.pump_rpm,
            h.right.flowrate_temp,
            h.top_fan_rpm,
            h.bottom_fan_rpm
        );

        publish_if_changed(
            &mut self.left_pump_water,
            h.left.pump_water,
            client,
            TOPIC_LEFT_PUMP_WATER,
        )
        .await;
        publish_if_changed(
            &mut self.right_pump_water,
            h.right.pump_water,
            client,
            TOPIC_RIGHT_PUMP_WATER,
        )
        .await;
        publish_high_freq(
            client,
            TOPIC_LEFT_FLOWRATE_TEMP,
            format!("{:.2}", h.left.flowrate_temp),
        );
        publish_high_freq(
            client,
            TOPIC_RIGHT_FLOWRATE_TEMP,
            format!("{:.2}", h.right.flowrate_temp),
        );
        publish_high_freq(client, TOPIC_TOP_FAN_RPM, h.top_fan_rpm.to_string());
        publish_high_freq(client, TOPIC_BOTTOM_FAN_RPM, h.bottom_fan_rpm.to_string());
    }

    async fn handle_condensation_telemetry(
        &mut self,
        client: &mut AsyncClient,
        c: CondensationTelemetry,
    ) {
        log::debug!(
            "Condensation telemetry - temp={:.2}C, humidity={:.2}%, dew_point={:.2}C, throttle=({},{})",
            c.temp,
            c.humidity,
            c.dew_point,
            c.left_throttling,
            c.right_throttling
        );

        publish_high_freq(client, TOPIC_HUB_TEMP, format!("{:.2}", c.temp));
        publish_high_freq(client, TOPIC_HUB_HUMIDITY, format!("{:.2}", c.humidity));
        publish_high_freq(client, TOPIC_DEW_POINT, format!("{:.2}", c.dew_point));
        publish_if_changed(
            &mut self.left_throttling,
            c.left_throttling,
            client,
            TOPIC_LEFT_THROTTLING,
        )
        .await;
        publish_if_changed(
            &mut self.right_throttling,
            c.right_throttling,
            client,
            TOPIC_RIGHT_THROTTLING,
        )
        .await;
    }

    pub async fn handle_packet(&mut self, client: &mut AsyncClient, packet: FrozenPacket) {
        match packet {
            FrozenPacket::Pong(in_firmware) => {
                self.set_device_mode(client, DeviceMode::from_pong(in_firmware))
                    .await;
            }
            FrozenPacket::TemperatureUpdate(u) => {
                log::debug!(
                    "Temperature update - Left: {}, Right: {}, Ambient: {}, Heatsink: {}",
                    u.left_temp,
                    u.right_temp,
                    u.ambient_temp,
                    u.heatsink_temp
                );

                publish_high_freq(client, TOPIC_LEFT_TEMP, u.left_temp.to_string());
                publish_high_freq(client, TOPIC_RIGHT_TEMP, u.right_temp.to_string());
                publish_high_freq(client, TOPIC_AMBIENT_TEMP, u.ambient_temp.to_string());
                publish_high_freq(client, TOPIC_HEATSINK_TEMP, u.heatsink_temp.to_string());

                self.temp = Some(u);
            }
            FrozenPacket::Heartbeat(hb) => {
                self.handle_heartbeat(client, hb).await;
            }
            FrozenPacket::ThermostatTelemetry(t) => {
                self.handle_thermostat_telemetry(client, t);
            }
            FrozenPacket::HealthTelemetry(h) => {
                self.handle_health_telemetry(client, h).await;
            }
            FrozenPacket::CondensationTelemetry(c) => {
                self.handle_condensation_telemetry(client, c).await;
            }
            FrozenPacket::TargetUpdate((side, u)) => {
                log::debug!(
                    "Target update - Side: {:?}, Enabled: {}, Temp: {}",
                    side,
                    u.enabled,
                    u.temp
                );
                let payload = match u.enabled {
                    true => &u.temp.to_string(),
                    false => "disabled",
                };
                let topic = match side {
                    BedSide::Left => {
                        self.left_target = Some(u);
                        TOPIC_LEFT_TARGET_TEMP
                    }
                    BedSide::Right => {
                        self.right_target = Some(u);
                        TOPIC_RIGHT_TARGET_TEMP
                    }
                };
                publish_high_freq(client, topic, payload);
            }
            FrozenPacket::HardwareInfo(info) => {
                log::info!("Hardware info: {info}");
                publish_guaranteed_wait(client, TOPIC_HWINFO, true, info.to_string()).await;
                self.hardware_info = Some(info);
            }
            FrozenPacket::JumpingToFirmware(code) => {
                log::debug!("Jumping to firmware with code: 0x{code:02X}");
                self.set_device_mode(client, DeviceMode::Firmware).await;
            }
            FrozenPacket::Message(msg) => {
                if msg == "FW: water empty -> full" {
                    log::info!("Water tank reinserted");
                    self.set_water_ok(client, true).await;
                } else if msg == "FW: water full -> empty" {
                    log::info!("Water tank removed");
                    self.set_water_ok(client, false).await;
                } else if msg == "FW: [hub-leaks] leak detected" {
                    log::error!("Hub leak detected!");
                    publish_if_changed(&mut self.leak_detected, true, client, TOPIC_LEAK_DETECTED)
                        .await;
                } else if msg == "FW: [hub-leaks] leak resolved" {
                    log::info!("Hub leak resolved");
                    publish_if_changed(&mut self.leak_detected, false, client, TOPIC_LEAK_DETECTED)
                        .await;
                } else if let Some(stripped) = msg.strip_prefix("FW: [priming] ") {
                    // Known firmware messages: "start ...", "empty phase ...", "purge ...",
                    // "done", "done (short)", "done because empty", "cancelled".
                    log::info!("Priming Message: {stripped}");

                    if stripped == "done because empty" {
                        self.set_water_ok(client, false).await;
                        publish_if_changed(&mut self.is_priming, false, client, TOPIC_IS_PRIMING)
                            .await;
                    } else if stripped == "done" || stripped.starts_with("done ") || stripped == "cancelled" {
                        publish_if_changed(&mut self.is_priming, false, client, TOPIC_IS_PRIMING)
                            .await;
                    } else if stripped == "start" || stripped.starts_with("start ") {
                        publish_if_changed(&mut self.is_priming, true, client, TOPIC_IS_PRIMING)
                            .await;
                    }
                } else {
                    log::debug!("Message: {msg}")
                }
            }
            FrozenPacket::PrimingStarted => {
                log::info!("Priming started!");
                publish_if_changed(&mut self.is_priming, true, client, TOPIC_IS_PRIMING).await;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_warning_hysteresis_and_empty_priority() {
        let cfg = WaterAlertConfig::default();
        let mut state = FrozenState::default();

        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Ok);

        // Above low threshold stays Ok
        state.water_ok = Some(true);
        state.water_level = Some(0.16);
        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Ok);

        // Drop below low_threshold (0.15) -> Low
        state.water_level = Some(0.14);
        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Low);

        // Stay Low inside hysteresis band [0.15, 0.20]
        state.water_level = Some(0.18);
        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Low);

        // Empty outranks Low
        state.water_ok = Some(false);
        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Empty);

        // Refill above low_clear_threshold (0.20) clears back to Ok
        state.water_ok = Some(true);
        state.water_level = Some(0.83);
        assert_eq!(state.compute_water_warning(&cfg), WaterWarning::Ok);
    }
}
