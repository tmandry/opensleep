# Home Assistant opensleep Setup

## configuration.yaml

```yaml
...
mqtt:
  - text:
      name: "opensleep sleep time"
      command_topic: "opensleep/actions/set_profile"
      command_template: >
        {% if value %}
            both.sleep={{ value }}
        {% endif %}
      retain: false
      pattern: ^([01][0-9]|2[0-3]):[0-5][0-9](?::[0-5][0-9])?$
      state_topic: "opensleep/state/config/profile/left/sleep"
  - text:
      name: "opensleep wake time"
      command_topic: "opensleep/actions/set_profile"
      command_template: >
        {% if value %}
            both.wake={{ value }}
        {% endif %}
      retain: false
      pattern: ^([01][0-9]|2[0-3]):[0-5][0-9](?::[0-5][0-9])?$
      state_topic: "opensleep/state/config/profile/left/wake"
  - text:
      name: "opensleep alarm"
      command_topic: "opensleep/actions/set_profile"
      command_template: >
        {% if value %}
            both.alarm={{ value }}
        {% endif %}
      retain: false
      state_topic: "opensleep/state/config/profile/left/alarm"
  - text:
      name: "opensleep target temp"
      command_topic: "opensleep/state/frozen/left_target_temp" # RO
      retain: false
      state_topic: "opensleep/state/frozen/left_target_temp"
  - text:
      name: "opensleep current temp"
      command_topic: "opensleep/state/frozen/left_temp" # RO
      retain: false
      state_topic: "opensleep/state/frozen/left_temp"
  - switch:
      name: "opensleep away mode"
      command_topic: "opensleep/set_away_mode"
      state_topic: "opensleep/state/config/away_mode"
      retain: false
  - text:
      name: "opensleep temperatures"
      command_topic: "opensleep/actions/set_profile"
      command_template: >
        {% if value %}
            both.temperatures={{ value }}
        {% endif %}
      retain: false
      state_topic: "opensleep/state/config/profile/left/temperatures"
```

```yaml
  - climate:
      name: "opensleep left"
      unique_id: "opensleep_climate_left"
      modes:
        - "off"
        - "heat_cool"
      mode_command_topic: "opensleep/actions/set_enabled"
      mode_command_template: "left={{ 'true' if value == 'heat_cool' else 'false' }}"
      mode_state_topic: "opensleep/state/config/left_enabled"
      mode_state_template: "{{ 'heat_cool' if value == 'true' else 'off' }}"
      temperature_command_topic: "opensleep/actions/set_target"
      temperature_command_template: "left={{ value }}"
      temperature_state_topic: "opensleep/state/frozen/left_target_temp"
      temperature_state_template: "{{ value | float / 100.0 if value != 'disabled' else '' }}"
      current_temperature_topic: "opensleep/state/frozen/left_temp"
      current_temperature_template: "{{ value | float / 100.0 }}"
      min_temp: 15
      max_temp: 45
      temp_step: 0.5
      temperature_unit: "C"
  - climate:
      name: "opensleep right"
      unique_id: "opensleep_climate_right"
      modes:
        - "off"
        - "heat_cool"
      mode_command_topic: "opensleep/actions/set_enabled"
      mode_command_template: "right={{ 'true' if value == 'heat_cool' else 'false' }}"
      mode_state_topic: "opensleep/state/config/right_enabled"
      mode_state_template: "{{ 'heat_cool' if value == 'true' else 'off' }}"
      temperature_command_topic: "opensleep/actions/set_target"
      temperature_command_template: "right={{ value }}"
      temperature_state_topic: "opensleep/state/frozen/right_target_temp"
      temperature_state_template: "{{ value | float / 100.0 if value != 'disabled' else '' }}"
      current_temperature_topic: "opensleep/state/frozen/right_temp"
      current_temperature_template: "{{ value | float / 100.0 }}"
      min_temp: 15
      max_temp: 45
      temp_step: 0.5
      temperature_unit: "C"

  - light:
      name: "opensleep LED"
      unique_id: "opensleep_led"
      schema: json
      command_topic: "opensleep/actions/led/set"
      state_topic: "opensleep/state/led"
      brightness: true
      supported_color_modes:
        - rgb
      effect: true
      effect_list:
        - solid
        - slow_breath
        - fast_breath
        - slow_pulse
        - pulse
        - fast_pulse
        - slow_rainbow
        - fast_rainbow

  - button:
      name: "opensleep prime"
      unique_id: "opensleep_prime_now"
      command_topic: "opensleep/actions/prime"
      payload_press: "PRESS"

  - binary_sensor:
      name: "opensleep low water"
      unique_id: "opensleep_low_water"
      device_class: problem
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/low_water"
      payload_on: "true"
      payload_off: "false"
  - binary_sensor:
      name: "opensleep priming"
      unique_id: "opensleep_is_priming"
      device_class: running
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/is_priming"
      payload_on: "true"
      payload_off: "false"
  - binary_sensor:
      name: "opensleep leak detected"
      unique_id: "opensleep_leak_detected"
      device_class: moisture
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/leak_detected"
      payload_on: "true"
      payload_off: "false"
  - binary_sensor:
      name: "opensleep right pump water"
      unique_id: "opensleep_right_pump_water"
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/right_pump_water"
      payload_on: "true"
      payload_off: "false"
  - binary_sensor:
      name: "opensleep right throttling"
      unique_id: "opensleep_right_throttling"
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/right_throttling"
      payload_on: "true"
      payload_off: "false"

  - sensor:
      name: "opensleep water warning"
      unique_id: "opensleep_water_warning"
      device_class: enum
      options:
        - "ok"
        - "low"
        - "empty"
      availability_topic: "opensleep/availability"
      state_topic: "opensleep/state/frozen/water_warning"
  - sensor:
      name: "opensleep ambient temperature"
      unique_id: "opensleep_ambient_temp"
      device_class: temperature
      state_class: measurement
      unit_of_measurement: "°C"
      state_topic: "opensleep/state/frozen/ambient_temp"
      value_template: "{{ (value | float / 100.0) | round(2) }}"
  - sensor:
      name: "opensleep heatsink temperature"
      unique_id: "opensleep_heatsink_temp"
      device_class: temperature
      state_class: measurement
      unit_of_measurement: "°C"
      state_topic: "opensleep/state/frozen/heatsink_temp"
      value_template: "{{ (value | float / 100.0) | round(2) }}"
  - sensor:
      name: "opensleep dew point"
      unique_id: "opensleep_dew_point"
      device_class: temperature
      state_class: measurement
      unit_of_measurement: "°C"
      state_topic: "opensleep/state/frozen/dew_point"
  - sensor:
      name: "opensleep hub humidity"
      unique_id: "opensleep_hub_humidity"
      device_class: humidity
      state_class: measurement
      unit_of_measurement: "%"
      state_topic: "opensleep/state/frozen/hub_humidity"
  - sensor:
      name: "opensleep water level"
      unique_id: "opensleep_water_level"
      state_class: measurement
      state_topic: "opensleep/state/frozen/water_level"
  - sensor:
      name: "opensleep right flowrate"
      unique_id: "opensleep_right_flowrate"
      state_class: measurement
      state_topic: "opensleep/state/frozen/right_flowrate"
  - sensor:
      name: "opensleep right power"
      unique_id: "opensleep_right_power"
      state_class: measurement
      state_topic: "opensleep/state/frozen/right_power"
  - sensor:
      name: "opensleep top fan rpm"
      unique_id: "opensleep_top_fan_rpm"
      state_class: measurement
      unit_of_measurement: "RPM"
      state_topic: "opensleep/state/frozen/top_fan_rpm"
```

## Dashboard

```yaml
views:
  - title: # ...
    # ...
    cards:
      - type: entities
         entities:
           - entity: text.opensleep_sleep_time
             name: sleep time
             icon: mdi:bed-clock
           - entity: text.opensleep_wake_time
             icon: mdi:sun-clock
             name: wake time
           - entity: text.opensleep_temperatures
             name: temperatures
             icon: mdi:thermometer
           - entity: text.opensleep_alarm
             icon: mdi:alarm
             name: alarm
```

## Automations

```yaml
alias: "opensleep leave bed"
description: ""
triggers:
  - trigger: mqtt
    topic: opensleep/state/presence/any
    payload: "false"
conditions: []
actions:
  - action: light.turn_on
    metadata: {}
    data:
      brightness_pct: 100
    target:
      area_id: 107d
mode: single
```
