# MQTT Spec

- `opensleep/`

  - `availability`: `string` (retained; `"online"` or `"offline"` via LWT)

  - `device/`
    - `name`: `string` ("opensleep")
    - `version`: `string`
    - `label`: `string` (ex. "20500-0000-F00-00001234")

  - `state/`
    - `presence/`: Person Presense Detection
      - `any`: `bool`
      - `left`: `bool`
      - `right`: `bool`

    - `sensor/` Sensor Subsystem Info
      - `mode`: `DeviceMode`
      - `hwinfo`: `HardwareInfo`
      - `piezo_ok`: `bool`
      - `vibration_enabled`: `bool`
      - `bed_temp`: `[centidegrees_celcius; 6]`
      - `ambient_temp`: `centidegrees_celcius`
      - `humidity`: `u16`
      - `mcu_temp`: `centidegrees_celcius`

    - `frozen/`: Frozen Subsystem Info
      - `mode`: `DeviceMode`
      - `hwinfo`: `HardwareInfo`
      - `left_temp`: `centidegrees_celcius` (left side water temperature)
      - `right_temp`: `centidegrees_celcius` (right side water temperature)
      - `ambient_temp`: `centidegrees_celcius` (hub ambient thermistor temperature)
      - `heatsink_temp`: `centidegrees_celcius` (heatsink temperature)
      - `left_target_temp`: `centidegrees_celcius`|`disabled` (target left side water temperature)
      - `right_target_temp`: `centidegrees_celcius`|`disabled`
      - `water_ok`: `bool` (retained; true when water tank is present/not empty)
      - `low_water`: `bool` (retained; inverse of `water_ok`)
      - `water_level`: `f32` (Pod 4 capacitive water sensor reading)
      - `water_warning`: `"ok"`|`"low"`|`"empty"` (retained; Pod-owned two-tier water alert state computed from `water_ok` and `water_level` with hysteresis)
      - `is_priming`: `bool` (retained)
      - `needs_prime`: `u8` (retained; Pod 4 prime counter/flag)
      - `leak_detected`: `bool` (retained; Pod 4 hub leak detector)
      - `left_power`, `right_power`: `f32` (Pod 4 TEC/PID power output)
      - `left_pump_water`, `right_pump_water`: `bool` (retained; Pod 4 per-side pump reservoir water)
      - `left_flowrate_temp`, `right_flowrate_temp`: `f32` (Pod 4 thermal flowrate-sensor temperature in deg C)
      - `top_fan_rpm`, `bottom_fan_rpm`: `u16` (Pod 4 fan speeds)
      - `hub_temp`: `f32` (Pod 4 internal condensation sensor temp in deg C; self-heats when active)
      - `hub_humidity`: `f32` (Pod 4 internal condensation sensor relative humidity %)
      - `dew_point`: `f32` (Pod 4 dew point in deg C; cooling clamps to `dew_point - 1.0`)
      - `left_throttling`, `right_throttling`: `bool` (retained; Pod 4 condensation throttling state)

    - `led`: JSON (retained, volatile across restarts – resets to `"OFF"` when opensleep starts; HA MQTT JSON Light override state: `{"state":"ON"|"OFF","color_mode":"rgb","brightness":0..255,"color":{"r":0..255,"g":0..255,"b":0..255},"effect":"solid"|...}`)

    - `config/`: Published config from `config.ron`. Modifications via `actions/set_*` will be saved back to `config.ron`.
      - `timezone`: `string`
      - `away_mode`: `bool`
      - `prime`: `time`
      - `led/`
        - `idle`: `LedPattern`
        - `active`: `LedPattern`
        - `band`: `CurrentBand`
      - `water_alert/`
        - `low`: `LedPattern` (default `SlowBreath(255, 100, 0)`)
        - `empty`: `LedPattern` (default `FastPulse(255, 0, 0)`)
        - `low_threshold`: `f32` (default `0.15`)
        - `low_clear_threshold`: `f32` (default `0.20`)
        - `show_when_active`: `bool` (default `false`; suppresses water alert LED while a bed side is running)
      - `left_target`: `celcius`|`"none"` (manual target temperature for left side)
      - `right_target`: `celcius`|`"none"` (manual target temperature for right side)
      - `left_enabled`: `bool` (whether left side is enabled)
      - `right_enabled`: `bool` (whether right side is enabled)
      - `profile/`
        - `type`: `string` ("couples", "solo", or "none")
        - `left/`, `right/` (solo mode only publishes to `left/`)
          - `sleep`: `time`
          - `wake`: `time`
          - `temperatures`: `Vec<celcius>`
          - `alarm/`: `AlarmConfig`
      - `presence/`
        - `baselines`: `[u16; 6]`
        - `threshold`: `u16`
        - `debounce_count`: `u8`

  - `actions/` NOTE `set_*` actions save changes back to `config.ron`; `calibrate`, `prime`, and `led/*` are runtime actions and do not modify `config.ron`.
    - `calibrate`: triggers presence calibration, do not sit on the bed during this time
    - `prime`: triggers an immediate prime cycle (does not modify the daily `prime` time)
    - `led/set` (JSON): Home Assistant MQTT JSON Light override command (`state`: `"ON"`/`"OFF"`, `brightness`: `0..255`, `color`: `{"r","g","b"}`, `effect`: `"solid"`, `"slow_breath"`, `"fast_breath"`, `"slow_pulse"`, `"pulse"`, `"fast_pulse"`, `"slow_rainbow"`, `"fast_rainbow"`). Volatile across restarts; turning `OFF` returns control to the underlying water-alert / active / idle pattern.
    - `led/flash` (JSON, optional/empty payload uses defaults): briefly flashes the LED and restores the prior state. Fields: `color` (`{"r","g","b"}`, default white), `brightness` (`0..255`, default `128`), `duration_ms` (`20..=5000`, default `250`), `count` (`1..=10`, default `1`), `gap_ms` (`20..=2000`, default `150`). Out-of-range values return an `error` result.
    - `set_away_mode` (`bool`): sets away mode config
    - `set_prime` (`time`): sets time to prime
    - `set_profile` (`TARGET.FIELD=VALUE`)
      - `TARGET` must be `left` or `right` for couples mode or `both` for solo
      - `FIELD` is one of `sleep`, `wake`, `temperatures`, `alarm`
      - Ex: `left.sleep=20:30`
    - `set_target` (`SIDE=VALUE`): sets manual target temperature for a side
      - `SIDE` must be `left` or `right`
      - `VALUE` is a temperature in degrees celsius or `none` to clear
      - Ex: `left=23.5`, `right=none`
      - When set, overrides profile interpolation for that side
    - `set_enabled` (`SIDE=VALUE`): enables or disables a side entirely
      - `SIDE` must be `left` or `right`
      - `VALUE` must be `true` or `false`
      - Ex: `left=false`, `right=true`
    - `set_presence_config` (`FIELD=VALUE`)
      - `FIELD` must be one of `baselines`, `threshold`, `debounce_count`
      - Ex: `threshold=50`

  - `result/`
    - `action`: `string` (ex "set_away_mode")
    - `status`: `string` ("success" or "error")
    - `message`: `string`
  
## Types
`time` is a zero-padding 24-hour time string. For example:
 - `12:00`, `06:00` valid
 - `6:00`, `5:00 PM`, `5:00pm` invalid

`Vec<T>` is a comma separated list. For example: `111,146,160,185,192,209`

`[T; N]` is a fixed-size comma separated list.

`LedPattern` is a string representation of the Rust enum:
 - `Fixed( 0, 255, 0, )`
 - `SlowBreath( 255, 0, 0, )`
 - `FastBreath( 255, 0, 0, )`
 - See code for more patterns

`CurrentBand`:
 - `One`: 0mA\~10mA, Imax=10mA
 - `Two`: 0mA\~20mA, Imax=20mA
 - `Three`: 0mA\~30mA, Imax=30mA
 - `Four`: 0mA\~40mA, Imax=40mA

`AlarmConfig` may be "disabled" or a comma-separated list of config, where `PATTERN,INTENSITY,DURATION,OFFSET`. For example:
 - `double,80,600,0`
 - `single,20,600,0`

`centidegrees_celcius` a u16 representing a temperature in centidegrees celcius IE `deg C * 100`

`celcius` an f32 representing a temperature in degrees celcius

`DeviceMode` one of `Unknown`, `Bootloader`, `Firmware`. `Firmware` means the device is initialized and working properly.


`HardwareInfo`: ex. `SN 000157e2 PN 20500 SKU 2 HWREV 0502 FACTORYFLAG 1 DATECODE 16070c`
