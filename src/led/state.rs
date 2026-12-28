use serde::{Deserialize, Serialize};
use tokio::time::{Duration, Instant};

use crate::config::{LEDConfig, WaterAlertConfig};
use crate::frozen::state::WaterWarning;
use crate::led::{IS31FL3194Config, LedPattern};

pub const TOPIC_LED_STATE: &str = "opensleep/state/led";
pub const TOPIC_LED_SET: &str = "opensleep/actions/led/set";
pub const TOPIC_LED_FLASH: &str = "opensleep/actions/led/flash";

const FLASH_DURATION_MIN_MS: u64 = 20;
const FLASH_DURATION_MAX_MS: u64 = 5_000;
const FLASH_GAP_MIN_MS: u64 = 20;
const FLASH_GAP_MAX_MS: u64 = 2_000;
const FLASH_COUNT_MIN: u8 = 1;
const FLASH_COUNT_MAX: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self {
            r: 255,
            g: 255,
            b: 255,
        }
    }
}

impl RgbColor {
    pub fn scaled(self, brightness: u8) -> Self {
        let scale = |c: u8| ((u32::from(c) * u32::from(brightness)) / 255) as u8;
        Self {
            r: scale(self.r),
            g: scale(self.g),
            b: scale(self.b),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Power {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedEffect {
    #[default]
    Solid,
    SlowBreath,
    FastBreath,
    SlowPulse,
    Pulse,
    FastPulse,
    SlowRainbow,
    FastRainbow,
}

impl LedEffect {
    pub fn to_pattern(self, color: RgbColor, brightness: u8) -> LedPattern {
        let RgbColor { r, g, b } = color.scaled(brightness);
        match self {
            Self::Solid => LedPattern::Fixed(r, g, b),
            Self::SlowBreath => LedPattern::SlowBreath(r, g, b),
            Self::FastBreath => LedPattern::FastBreath(r, g, b),
            Self::SlowPulse => LedPattern::SlowPulse(r, g, b),
            Self::Pulse => LedPattern::Pulse(r, g, b),
            Self::FastPulse => LedPattern::FastPulse(r, g, b),
            Self::SlowRainbow => LedPattern::SlowRainbowBreath,
            Self::FastRainbow => LedPattern::FastRainbowBreath,
        }
    }
}

/// Home Assistant MQTT JSON Light command payload.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct HaLightCommand {
    pub state: Option<Power>,
    pub brightness: Option<u8>,
    pub color: Option<RgbColor>,
    pub effect: Option<LedEffect>,
}

/// One-shot flash command payload that temporarily overrides the LED and restores it afterwards.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct FlashCommand {
    pub color: RgbColor,
    pub brightness: u8,
    pub duration_ms: u64,
    pub count: u8,
    pub gap_ms: u64,
}

impl Default for FlashCommand {
    fn default() -> Self {
        Self {
            color: RgbColor::default(),
            brightness: 128,
            duration_ms: 250,
            count: 1,
            gap_ms: 150,
        }
    }
}

impl FlashCommand {
    pub fn validate(&self) -> Result<(), String> {
        if !(FLASH_DURATION_MIN_MS..=FLASH_DURATION_MAX_MS).contains(&self.duration_ms) {
            return Err(format!(
                "duration_ms must be between {FLASH_DURATION_MIN_MS} and {FLASH_DURATION_MAX_MS}, got {}",
                self.duration_ms
            ));
        }
        if !(FLASH_GAP_MIN_MS..=FLASH_GAP_MAX_MS).contains(&self.gap_ms) {
            return Err(format!(
                "gap_ms must be between {FLASH_GAP_MIN_MS} and {FLASH_GAP_MAX_MS}, got {}",
                self.gap_ms
            ));
        }
        if !(FLASH_COUNT_MIN..=FLASH_COUNT_MAX).contains(&self.count) {
            return Err(format!(
                "count must be between {FLASH_COUNT_MIN} and {FLASH_COUNT_MAX}, got {}",
                self.count
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedCommand {
    SetLight(HaLightCommand),
    Flash(FlashCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightState {
    pub on: bool,
    pub brightness: u8,
    pub color: RgbColor,
    pub effect: LedEffect,
}

impl Default for LightState {
    fn default() -> Self {
        Self {
            on: false,
            brightness: 255,
            color: RgbColor::default(),
            effect: LedEffect::Solid,
        }
    }
}

#[derive(Serialize)]
struct LightStatePayload<'a> {
    state: &'a str,
    color_mode: &'static str,
    brightness: u8,
    color: RgbColor,
    effect: LedEffect,
}

impl LightState {
    pub fn to_json(&self) -> String {
        let payload = LightStatePayload {
            state: if self.on { "ON" } else { "OFF" },
            color_mode: "rgb",
            brightness: self.brightness,
            color: self.color,
            effect: self.effect,
        };
        serde_json::to_string(&payload).expect("LightState serialization cannot fail")
    }

    pub fn apply_command(&mut self, cmd: HaLightCommand) {
        if let Some(effect) = cmd.effect {
            self.effect = effect;
        }
        if let Some(color) = cmd.color {
            self.color = color;
        }
        if let Some(brightness) = cmd.brightness {
            self.brightness = brightness;
        }
        if let Some(power) = cmd.state {
            self.on = matches!(power, Power::On);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveFlash {
    color: RgbColor,
    brightness: u8,
    duration: Duration,
    gap: Duration,
    remaining_pulses: u8,
    lit: bool,
    deadline: Instant,
}

/// Choose the LED pattern by priority: temporary flash, HA override, water alert,
/// active pattern, then idle pattern.
pub struct LedState {
    led: LEDConfig,
    water_alert: WaterAlertConfig,
    is_active: bool,
    water_warning: WaterWarning,
    light: LightState,
    flash: Option<ActiveFlash>,
    last_applied: Option<LedPattern>,
}

impl LedState {
    pub fn from_config(led: &LEDConfig, water_alert: &WaterAlertConfig) -> Self {
        Self {
            led: led.clone(),
            water_alert: water_alert.clone(),
            is_active: false,
            water_warning: WaterWarning::Ok,
            light: LightState::default(),
            flash: None,
            last_applied: None,
        }
    }

    pub fn update_config(&mut self, led: &LEDConfig, water_alert: &WaterAlertConfig) {
        if self.led != *led || self.water_alert != *water_alert {
            self.led = led.clone();
            self.water_alert = water_alert.clone();
            self.last_applied = None;
        }
    }

    pub fn set_active(&mut self, active: bool) {
        self.is_active = active;
    }

    pub fn set_water_warning(&mut self, warning: WaterWarning) {
        self.water_warning = warning;
    }

    pub fn light_state_json(&self) -> String {
        self.light.to_json()
    }

    pub fn apply_light_command(&mut self, cmd: HaLightCommand) -> String {
        self.light.apply_command(cmd);
        self.light.to_json()
    }

    pub fn start_flash(&mut self, cmd: FlashCommand, now: Instant) {
        let duration = Duration::from_millis(
            cmd.duration_ms
                .clamp(FLASH_DURATION_MIN_MS, FLASH_DURATION_MAX_MS),
        );
        let gap = Duration::from_millis(cmd.gap_ms.clamp(FLASH_GAP_MIN_MS, FLASH_GAP_MAX_MS));
        let count = cmd.count.clamp(FLASH_COUNT_MIN, FLASH_COUNT_MAX);
        self.flash = Some(ActiveFlash {
            color: cmd.color,
            brightness: cmd.brightness,
            duration,
            gap,
            remaining_pulses: count,
            lit: true,
            deadline: now + duration,
        });
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.flash.as_ref().map(|f| f.deadline)
    }

    /// Advance the active flash state machine when `now >= deadline`.
    pub fn tick(&mut self, now: Instant) {
        let Some(flash) = self.flash.as_mut() else {
            return;
        };
        if now < flash.deadline {
            return;
        }
        if flash.lit {
            if flash.remaining_pulses <= 1 {
                self.flash = None;
            } else {
                flash.remaining_pulses -= 1;
                flash.lit = false;
                flash.deadline = now + flash.gap;
            }
        } else {
            flash.lit = true;
            flash.deadline = now + flash.duration;
        }
    }

    pub fn effective_pattern(&self) -> LedPattern {
        if let Some(flash) = &self.flash {
            return if flash.lit {
                let RgbColor { r, g, b } = flash.color.scaled(flash.brightness);
                LedPattern::Fixed(r, g, b)
            } else {
                LedPattern::Off
            };
        }

        if self.light.on {
            return if self.light.brightness == 0 {
                LedPattern::Off
            } else {
                self.light
                    .effect
                    .to_pattern(self.light.color, self.light.brightness)
            };
        }

        if !self.is_active || self.water_alert.show_when_active {
            match self.water_warning {
                WaterWarning::Empty => return self.water_alert.empty.clone(),
                WaterWarning::Low => return self.water_alert.low.clone(),
                WaterWarning::Ok => {}
            }
        }

        if self.is_active {
            self.led.active.clone()
        } else {
            self.led.idle.clone()
        }
    }

    /// Return the next hardware config if the effective LED pattern differs from `last_applied`.
    pub fn pending_config(&self) -> Option<(LedPattern, IS31FL3194Config)> {
        let pattern = self.effective_pattern();
        if self.last_applied.as_ref() == Some(&pattern) {
            return None;
        }
        let cfg = pattern.get_config(self.led.band.clone());
        Some((pattern, cfg))
    }

    pub fn mark_applied(&mut self, pattern: LedPattern) {
        self.last_applied = Some(pattern);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::led::CurrentBand;

    fn test_led_config() -> LEDConfig {
        LEDConfig {
            idle: LedPattern::Off,
            active: LedPattern::Fixed(0, 0, 10),
            band: CurrentBand::Three,
        }
    }

    #[test]
    fn water_alert_suppressed_when_active_by_default() {
        let led_cfg = test_led_config();
        let water_cfg = WaterAlertConfig::default();
        let mut led = LedState::from_config(&led_cfg, &water_cfg);

        assert_eq!(led.effective_pattern(), LedPattern::Off);

        // When idle, Low and Empty warnings drive their respective patterns.
        led.set_water_warning(WaterWarning::Low);
        assert_eq!(led.effective_pattern(), LedPattern::SlowBreath(255, 100, 0));

        led.set_water_warning(WaterWarning::Empty);
        assert_eq!(led.effective_pattern(), LedPattern::FastPulse(255, 0, 0));

        // Turning a bed side on suppresses water alerts by default (avoiding sleep hours).
        led.set_active(true);
        assert_eq!(led.effective_pattern(), LedPattern::Fixed(0, 0, 10));

        // Opting in via show_when_active lets water alerts show while active.
        let mut show_active = water_cfg.clone();
        show_active.show_when_active = true;
        led.update_config(&led_cfg, &show_active);
        assert_eq!(led.effective_pattern(), LedPattern::FastPulse(255, 0, 0));
    }

    #[test]
    fn priority_flash_over_light_over_water_alert() {
        let mut led = LedState::from_config(&test_led_config(), &WaterAlertConfig::default());
        led.set_water_warning(WaterWarning::Empty);
        assert_eq!(led.effective_pattern(), LedPattern::FastPulse(255, 0, 0));

        led.apply_light_command(HaLightCommand {
            state: Some(Power::On),
            brightness: Some(128),
            color: Some(RgbColor { r: 0, g: 255, b: 0 }),
            effect: Some(LedEffect::Pulse),
        });
        assert_eq!(led.effective_pattern(), LedPattern::Pulse(0, 128, 0));

        let t0 = Instant::now();
        led.start_flash(
            FlashCommand {
                color: RgbColor { r: 0, g: 0, b: 255 },
                brightness: 255,
                duration_ms: 200,
                count: 2,
                gap_ms: 100,
            },
            t0,
        );
        assert_eq!(led.effective_pattern(), LedPattern::Fixed(0, 0, 255));
        assert_eq!(led.next_deadline(), Some(t0 + Duration::from_millis(200)));

        // Advance to gap between pulses
        let t1 = t0 + Duration::from_millis(200);
        led.tick(t1);
        assert_eq!(led.effective_pattern(), LedPattern::Off);
        assert_eq!(led.next_deadline(), Some(t1 + Duration::from_millis(100)));

        // Advance to second pulse
        let t2 = t1 + Duration::from_millis(100);
        led.tick(t2);
        assert_eq!(led.effective_pattern(), LedPattern::Fixed(0, 0, 255));

        // Advance past end of second pulse -> restores HA light state
        let t3 = t2 + Duration::from_millis(200);
        led.tick(t3);
        assert_eq!(led.next_deadline(), None);
        assert_eq!(led.effective_pattern(), LedPattern::Pulse(0, 128, 0));

        // Turning HA light OFF falls back to empty water alert
        led.apply_light_command(HaLightCommand {
            state: Some(Power::Off),
            ..Default::default()
        });
        assert_eq!(led.effective_pattern(), LedPattern::FastPulse(255, 0, 0));

        // Clearing water warning falls back to idle
        led.set_water_warning(WaterWarning::Ok);
        assert_eq!(led.effective_pattern(), LedPattern::Off);
    }

    #[test]
    fn mqtt_json_deserialization_and_state_schema() {
        // Real HA JSON light payload includes unknown fields like `transition`.
        let cmd: HaLightCommand = serde_json::from_str(
            r#"{"state":"ON","brightness":200,"color":{"r":255,"g":100,"b":0},"effect":"fast_pulse","transition":0}"#,
        )
        .unwrap();

        let mut led = LedState::from_config(&test_led_config(), &WaterAlertConfig::default());
        let json = led.apply_light_command(cmd);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["state"], "ON");
        assert_eq!(v["color_mode"], "rgb");
        assert_eq!(v["brightness"], 200);
        assert_eq!(v["color"]["r"], 255);
        assert_eq!(v["color"]["g"], 100);
        assert_eq!(v["color"]["b"], 0);
        assert_eq!(v["effect"], "fast_pulse");

        // Partial update preserves previous fields.
        let partial: HaLightCommand = serde_json::from_str(r#"{"effect":"slow_breath"}"#).unwrap();
        let json = led.apply_light_command(partial);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["state"], "ON");
        assert_eq!(v["brightness"], 200);
        assert_eq!(v["effect"], "slow_breath");

        // Invalid state or effect is rejected by serde.
        assert!(serde_json::from_str::<HaLightCommand>(r#"{"state":"maybe"}"#).is_err());
        assert!(serde_json::from_str::<HaLightCommand>(r#"{"effect":"strobe"}"#).is_err());

        // FlashCommand empty object uses defaults; out-of-range values fail validation.
        let flash: FlashCommand = serde_json::from_str("{}").unwrap();
        assert_eq!(flash, FlashCommand::default());
        assert!(flash.validate().is_ok());

        let bad_count = FlashCommand {
            count: 0,
            ..Default::default()
        };
        assert!(bad_count.validate().is_err());

        let bad_duration = FlashCommand {
            duration_ms: 10_000,
            ..Default::default()
        };
        assert!(bad_duration.validate().is_err());
    }

    #[test]
    fn pending_config_deduplicates_and_ignores_unrelated_config_updates() {
        let led_cfg = test_led_config();
        let water_cfg = WaterAlertConfig::default();
        let mut led = LedState::from_config(&led_cfg, &water_cfg);

        let (pat, _) = led.pending_config().unwrap();
        // Before mark_applied, a failed write retries on the next check.
        assert!(led.pending_config().is_some());

        led.mark_applied(pat);
        assert!(led.pending_config().is_none());

        // Unchanged LED + water_alert config does not force a rewrite.
        led.update_config(&led_cfg, &water_cfg);
        assert!(led.pending_config().is_none());

        // Changing water_alert config forces a rewrite.
        let mut changed = water_cfg.clone();
        changed.show_when_active = true;
        led.update_config(&led_cfg, &changed);
        assert!(led.pending_config().is_some());
    }
}
