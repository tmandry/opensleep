use bytes::BytesMut;

use crate::common::packet::{
    self, BedSide, HardwareInfo, Packet, PacketError, invalid_structure, validate_packet_at_least,
    validate_packet_size,
};

#[derive(Debug, PartialEq)]
pub enum FrozenPacket {
    /// next state (in_firmware)
    Pong(bool),
    HardwareInfo(HardwareInfo),
    /// unknown value
    JumpingToFirmware(u8),
    Message(String),
    Heartbeat(Heartbeat),
    ThermostatTelemetry(ThermostatTelemetry),
    HealthTelemetry(HealthTelemetry),
    CondensationTelemetry(CondensationTelemetry),
    TargetUpdate((BedSide, FrozenTarget)),
    TemperatureUpdate(TemperatureUpdate),
    GetTemperature(GetTemperature),
    PrimingStarted,
    GetFirmware,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FrozenTarget {
    pub enabled: bool,
    /// centidegrees celcius
    pub temp: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct TemperatureUpdate {
    /// centidegrees celsius
    pub left_temp: u16,
    /// centidegrees celsius
    pub right_temp: u16,
    /// centidegrees celsius (hub ambient thermistor)
    pub ambient_temp: u16,
    /// centidegrees celsius
    pub heatsink_temp: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct GetTemperature {
    /// centidegrees celsius
    pub left_temp: u16,
    /// centidegrees celsius
    pub right_temp: u16,
    /// centidegrees celsius (hub ambient thermistor)
    pub ambient_temp: u16,
    /// centidegrees celsius
    pub heatsink_temp: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Heartbeat {
    pub is_priming: bool,
    /// True when the water tank is present / not empty.
    pub water_ok: bool,
    /// Pod 4 FDC1004 capacitive water level reading when reported.
    pub capwater: Option<f32>,
    /// Pod 4 priming-needed counter/flag when reported.
    pub needs_prime: Option<u8>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct SideThermTelemetry {
    pub enabled: bool,
    pub valid: bool,
    pub target: f32,
    pub power: f32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct ThermostatTelemetry {
    pub version: u8,
    pub left: SideThermTelemetry,
    pub right: SideThermTelemetry,
}

#[derive(Debug, PartialEq, Clone)]
pub struct SideHealthTelemetry {
    pub pump_mode: u8,
    pub pump_water: bool,
    pub pump_rpm: u16,
    pub pump_pwm: f32,
    pub pump_current: f32,
    pub tec_current: f32,
    /// Temperature (°C) reported by the thermal flowrate sensor (`temps.flowrate`).
    pub flowrate_temp: f32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct HealthTelemetry {
    pub version: u8,
    pub left: SideHealthTelemetry,
    pub right: SideHealthTelemetry,
    pub top_fan_rpm: u16,
    pub bottom_fan_rpm: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CondensationTelemetry {
    pub version: u8,
    /// Internal hub condensation sensor temperature (deg C); self-heats when active.
    pub temp: f32,
    /// Relative humidity (%).
    pub humidity: f32,
    /// Dew point (deg C); Frozen clamps minimum cooling target to `dew_point - 1.0`.
    pub dew_point: f32,
    pub left_throttling: bool,
    pub right_throttling: bool,
}

impl Packet for FrozenPacket {
    fn parse(buf: BytesMut) -> Result<Self, PacketError> {
        // responses are cmd + 0x80
        match buf[0] {
            0x07 => packet::parse_message("Frozen/Message", buf).map(FrozenPacket::Message),
            0x41 => Self::parse_temperature_update(buf),
            0xC1 => Self::parse_get_temperature(buf),
            0x53 => Self::parse_heartbeat(buf),
            0x54 => Self::parse_thermostat_telemetry(buf),
            0x55 => Self::parse_health_telemetry(buf),
            0x56 => Self::parse_condensation_telemetry(buf),
            0x81 => packet::parse_pong("Frozen/Pong", buf).map(FrozenPacket::Pong),
            0x82 => packet::parse_hardware_info("Frozen/HardwareInfo", buf)
                .map(FrozenPacket::HardwareInfo),
            0x84 => Ok(FrozenPacket::GetFirmware),
            0x90 => packet::parse_jumping_to_firmware("Frozen/JumpingToFirmware", buf)
                .map(FrozenPacket::JumpingToFirmware),
            0xC0 => Self::parse_target_update(buf),
            0xD2 => Self::parse_priming_started(buf),
            _ => Err(PacketError::Unexpected {
                subsystem_name: "Frozen",
                buf: buf.freeze(),
            }),
        }
    }
}

fn read_f32_be(buf: &[u8], offset: usize) -> f32 {
    f32::from_be_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn read_u16_be(buf: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([buf[offset], buf[offset + 1]])
}

impl FrozenPacket {
    fn parse_priming_started(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_size("Frozen/PrimingStarted", &buf, 2)?;
        if buf[1] != 0 {
            log::warn!("PrimingStarted had unexpected value {}", buf[1]);
        }
        Ok(FrozenPacket::PrimingStarted)
    }

    fn parse_heartbeat(buf: BytesMut) -> Result<Self, PacketError> {
        // Pod 3 sends 3 bytes: [0x53, is_priming, water_ok].
        // Pod 4 sends 9 bytes: [0x53, is_priming, water_ok, capwater_valid, capwater(f32 BE), needs_prime].
        validate_packet_at_least("Frozen/Heartbeat", &buf, 3)?;

        let is_priming = buf[1] != 0;
        let water_ok = buf[2] != 0;
        let (capwater, needs_prime) = if buf.len() >= 8 {
            let capwater = if buf[3] != 0 {
                Some(read_f32_be(&buf, 4))
            } else {
                None
            };
            (capwater, buf.get(8).copied())
        } else {
            (None, None)
        };

        Ok(FrozenPacket::Heartbeat(Heartbeat {
            is_priming,
            water_ok,
            capwater,
            needs_prime,
        }))
    }

    fn parse_thermostat_telemetry(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_at_least("Frozen/ThermostatTelemetry", &buf, 22)?;

        Ok(FrozenPacket::ThermostatTelemetry(ThermostatTelemetry {
            version: buf[1],
            left: SideThermTelemetry {
                enabled: buf[2] != 0,
                valid: buf[4] != 0,
                target: read_f32_be(&buf, 6),
                power: read_f32_be(&buf, 14),
            },
            right: SideThermTelemetry {
                enabled: buf[3] != 0,
                valid: buf[5] != 0,
                target: read_f32_be(&buf, 10),
                power: read_f32_be(&buf, 18),
            },
        }))
    }

    fn parse_health_telemetry(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_at_least("Frozen/HealthTelemetry", &buf, 46)?;

        Ok(FrozenPacket::HealthTelemetry(HealthTelemetry {
            version: buf[1],
            left: SideHealthTelemetry {
                pump_mode: buf[2],
                pump_water: buf[4] != 0,
                pump_rpm: read_u16_be(&buf, 6),
                pump_pwm: read_f32_be(&buf, 10),
                pump_current: read_f32_be(&buf, 18),
                tec_current: read_f32_be(&buf, 26),
                flowrate_temp: read_f32_be(&buf, 34),
            },
            right: SideHealthTelemetry {
                pump_mode: buf[3],
                pump_water: buf[5] != 0,
                pump_rpm: read_u16_be(&buf, 8),
                pump_pwm: read_f32_be(&buf, 14),
                pump_current: read_f32_be(&buf, 22),
                tec_current: read_f32_be(&buf, 30),
                flowrate_temp: read_f32_be(&buf, 38),
            },
            top_fan_rpm: read_u16_be(&buf, 42),
            bottom_fan_rpm: read_u16_be(&buf, 44),
        }))
    }

    fn parse_condensation_telemetry(buf: BytesMut) -> Result<Self, PacketError> {
        // Newer Pod 4 firmware appends 4 trailing bytes (20 bytes total); accept >= 16.
        validate_packet_at_least("Frozen/CondensationTelemetry", &buf, 16)?;

        Ok(FrozenPacket::CondensationTelemetry(CondensationTelemetry {
            version: buf[1],
            temp: read_f32_be(&buf, 2),
            humidity: read_f32_be(&buf, 6),
            dew_point: read_f32_be(&buf, 10),
            left_throttling: buf[14] != 0,
            right_throttling: buf[15] != 0,
        }))
    }

    /// 0xC0, 00, side, state, temp_high, temp_low
    fn parse_target_update(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_size("Frozen/TargetUpdate", &buf, 6)?;

        let temp = u16::from_be_bytes([buf[4], buf[5]]);
        let side = BedSide::from_repr(buf[2]).ok_or(PacketError::InvalidBedSide {
            packet_name: "Frozen/TargetUpdate",
            bed_side: buf[2],
        })?;
        let state = buf[3] != 0;

        Ok(FrozenPacket::TargetUpdate((
            side,
            FrozenTarget {
                enabled: state,
                temp,
            },
        )))
    }

    fn parse_temperature_update(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_size("Frozen/TemperatureUpdate", &buf, 9)?;

        Ok(FrozenPacket::TemperatureUpdate(TemperatureUpdate {
            left_temp: u16::from_be_bytes([buf[1], buf[2]]),
            right_temp: u16::from_be_bytes([buf[3], buf[4]]),
            ambient_temp: u16::from_be_bytes([buf[5], buf[6]]),
            heatsink_temp: u16::from_be_bytes([buf[7], buf[8]]),
        }))
    }

    /// C1 00 01 0A 15 02 0A 0F 03 07 F5 04 09 3A
    /// 0  1  2  3  4  5  6  7  8  9  10 11 12 13
    fn parse_get_temperature(buf: BytesMut) -> Result<Self, PacketError> {
        validate_packet_size("Frozen/GetTemperature", &buf, 27)?;

        let indices_valid =
            buf[1] == 0 && buf[2] == 1 && buf[5] == 2 && buf[8] == 3 && buf[11] == 4;

        if !indices_valid {
            return Err(invalid_structure(
                "Frozen/GetTemperature",
                "invalid indices".to_string(),
                buf,
            ));
        }

        Ok(Self::GetTemperature(GetTemperature {
            left_temp: u16::from_be_bytes([buf[3], buf[4]]),
            right_temp: u16::from_be_bytes([buf[6], buf[7]]),
            ambient_temp: u16::from_be_bytes([buf[9], buf[10]]),
            heatsink_temp: u16::from_be_bytes([buf[12], buf[13]]),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::{Bytes, BytesMut};
    use hex_literal::hex;

    #[test]
    fn test_pong() {
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&hex!("81 00 46")[..])),
            Ok(FrozenPacket::Pong(true))
        );

        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&hex!("81 00 42")[..])),
            Ok(FrozenPacket::Pong(false))
        );

        assert!(FrozenPacket::parse(BytesMut::from(&hex!("81 00 FF")[..])).is_err());
        assert!(FrozenPacket::parse(BytesMut::from(&hex!("81 00")[..])).is_err());
    }

    #[test]
    fn test_jumping_to_firmware() {
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x90, 0x00][..])),
            Ok(FrozenPacket::JumpingToFirmware(0x00))
        );
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x90, 0x10][..])),
            Ok(FrozenPacket::JumpingToFirmware(0x10))
        );
        assert!(FrozenPacket::parse(BytesMut::from(&[0x90][..])).is_err());
    }

    #[test]
    fn test_message() {
        let data = hex!("07 00 48 65 6C 6C 6F");
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&data[..])),
            Ok(FrozenPacket::Message("Hello".into()))
        );

        let invalid_utf8 = hex!("07 00 FF FE FD");
        assert!(FrozenPacket::parse(BytesMut::from(&invalid_utf8[..])).is_err());

        assert!(FrozenPacket::parse(BytesMut::from(&hex!("07 00")[..])).is_err());
    }

    #[test]
    fn test_heartbeat() {
        // Pod 3 3-byte format
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x53, 0x00, 0x01][..])),
            Ok(FrozenPacket::Heartbeat(Heartbeat {
                is_priming: false,
                water_ok: true,
                capwater: None,
                needs_prime: None,
            }))
        );
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x53, 0x01, 0x00][..])),
            Ok(FrozenPacket::Heartbeat(Heartbeat {
                is_priming: true,
                water_ok: false,
                capwater: None,
                needs_prime: None,
            }))
        );
        // Pod 4 9-byte format from real capture: 53 00 00 01 3f 13 e8 80 03
        let pod4 = hex!("53 00 00 01 3F 13 E8 80 03");
        match FrozenPacket::parse(BytesMut::from(&pod4[..])).unwrap() {
            FrozenPacket::Heartbeat(hb) => {
                assert!(!hb.is_priming);
                assert!(!hb.water_ok);
                assert!((hb.capwater.unwrap() - 0.5777664).abs() < 1e-4);
                assert_eq!(hb.needs_prime, Some(3));
            }
            _ => panic!("Wrong packet type"),
        }
        assert!(FrozenPacket::parse(BytesMut::from(&[0x53, 0x00][..])).is_err());
    }

    #[test]
    fn test_pod4_telemetry_packets() {
        // 0x54 frzTherm capture
        let therm = hex!("54 01 00 00 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00");
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&therm[..])).unwrap(),
            FrozenPacket::ThermostatTelemetry(ThermostatTelemetry {
                version: 1,
                left: SideThermTelemetry {
                    enabled: false,
                    valid: true,
                    target: 0.0,
                    power: 0.0,
                },
                right: SideThermTelemetry {
                    enabled: false,
                    valid: true,
                    target: 0.0,
                    power: 0.0,
                },
            })
        );

        // 0x54 frzTherm with non-zero left/right target and power floats
        // Left: enabled=true, valid=true, target=25.0 (41C80000), power=0.5 (3F000000)
        // Right: enabled=true, valid=true, target=22.75 (41B60000), power=-0.25 (BE800000)
        let therm_active = hex!(
            "54 01 01 01 01 01"
            "41 C8 00 00 41 B6 00 00"
            "3F 00 00 00 BE 80 00 00"
        );
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&therm_active[..])).unwrap(),
            FrozenPacket::ThermostatTelemetry(ThermostatTelemetry {
                version: 1,
                left: SideThermTelemetry {
                    enabled: true,
                    valid: true,
                    target: 25.0,
                    power: 0.5,
                },
                right: SideThermTelemetry {
                    enabled: true,
                    valid: true,
                    target: 22.75,
                    power: -0.25,
                },
            })
        );

        // 0x55 frzHealth capture
        let health = hex!(
            "55 01 01 01 00 00 00 00 00 00"
            "47 7F FE 00 47 7F FE 00"
            "BF 80 00 00 BF 80 00 00"
            "BF 80 00 00 BF 80 00 00"
            "41 C4 80 00 41 BE 80 00"
            "01 92 00 00"
        );
        match FrozenPacket::parse(BytesMut::from(&health[..])).unwrap() {
            FrozenPacket::HealthTelemetry(h) => {
                assert_eq!(h.version, 1);
                assert!(!h.left.pump_water);
                assert!(!h.right.pump_water);
                assert_eq!(h.left.flowrate_temp, 24.5625);
                assert_eq!(h.right.flowrate_temp, 23.8125);
                assert_eq!(h.top_fan_rpm, 402);
                assert_eq!(h.bottom_fan_rpm, 0);
            }
            _ => panic!("Wrong packet type"),
        }

        // 0x56 frzCond 20-byte capture (with 4 extra trailing bytes)
        let cond = hex!("56 01 41 E6 E3 F0 42 04 73 64 41 30 2F 16 00 00 F4 09 00 00");
        match FrozenPacket::parse(BytesMut::from(&cond[..])).unwrap() {
            FrozenPacket::CondensationTelemetry(c) => {
                assert_eq!(c.version, 1);
                assert!((c.temp - 28.861).abs() < 0.01);
                assert!((c.humidity - 33.113).abs() < 0.01);
                assert!((c.dew_point - 11.011).abs() < 0.01);
                assert!(!c.left_throttling);
                assert!(!c.right_throttling);
            }
            _ => panic!("Wrong packet type"),
        }
    }

    #[test]
    fn test_target_update() {
        let data = hex!("C0 00 00 01 0B B8");
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&data[..])),
            Ok(FrozenPacket::TargetUpdate((
                BedSide::Left,
                FrozenTarget {
                    enabled: true,
                    temp: 3000
                }
            )))
        );

        let data = hex!("C0 00 01 00 0A C0");
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&data[..])),
            Ok(FrozenPacket::TargetUpdate((
                BedSide::Right,
                FrozenTarget {
                    enabled: false,
                    temp: 2752
                }
            )))
        );

        // invalid bed side
        let data = hex!("C0 00 02 01 0B B8");
        let result = FrozenPacket::parse(BytesMut::from(&data[..]));
        assert!(matches!(result, Err(PacketError::InvalidBedSide { .. })));

        assert!(FrozenPacket::parse(BytesMut::from(&hex!("C0 00 00")[..])).is_err());
    }

    #[test]
    fn test_state_update() {
        let data = hex!("41 09 F6 0A 73 08 FC 09 00");
        let result = FrozenPacket::parse(BytesMut::from(&data[..])).unwrap();
        match result {
            FrozenPacket::TemperatureUpdate(state) => {
                assert_eq!(state.left_temp, 2550);
                assert_eq!(state.right_temp, 2675);
                assert_eq!(state.ambient_temp, 2300);
                assert_eq!(state.heatsink_temp, 2304);
            }
            _ => panic!("Wrong packet type"),
        }

        let data = hex!("41 0B B8 0C 1C 0A 8C 0A FF");
        let result = FrozenPacket::parse(BytesMut::from(&data[..])).unwrap();
        match result {
            FrozenPacket::TemperatureUpdate(state) => {
                assert_eq!(state.left_temp, 3000);
                assert_eq!(state.right_temp, 3100);
                assert_eq!(state.ambient_temp, 2700);
                assert_eq!(state.heatsink_temp, 2815);
            }
            _ => panic!("Wrong packet type"),
        }

        assert!(FrozenPacket::parse(BytesMut::from(&hex!("41 00 00 00")[..])).is_err());
    }

    #[test]
    fn test_get_firmware() {
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x84][..])),
            Ok(FrozenPacket::GetFirmware)
        );
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x84, 0xFF, 0xFF][..])),
            Ok(FrozenPacket::GetFirmware)
        );
    }

    #[test]
    fn test_unexpected() {
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0x99, 0x01, 0x02][..])),
            Err(PacketError::Unexpected {
                subsystem_name: "Frozen",
                buf: Bytes::from(&[0x99, 0x01, 0x02][..])
            })
        );
        assert_eq!(
            FrozenPacket::parse(BytesMut::from(&[0xFF][..])),
            Err(PacketError::Unexpected {
                subsystem_name: "Frozen",
                buf: Bytes::from(&[0xFF][..])
            })
        );
    }
}
