use colored::Colorize;
use deku::prelude::*;
use hex;
use std::fmt;
use std::time::Duration;

use crate::config;
use crate::connect::{filter, from_bytes, send_cmd, Cmd, ConnectError, Metadata};
use crate::rf::RFClient;

use super::Assert;

#[derive(Debug, PartialEq, DekuRead, DekuWrite)]
#[deku(endian = "big")]
pub struct SensorsMsg {
    len: u8,
    pub temp_ecs: i16,
    pub temp_cdc: i16,
    pub temp_depart_1: i16,
    temp_depart_2: i16,
    temp_depart_3: i16,
    data: [u8; 26],
    pub temp_ambi_1: i16,
    temp_ambi_2: i16,
    temp_ambi_3: i16,
    data2: [u8; 6],
    pub temp_cons_1: i16,
    temp_cons_2: i16,
    temp_cons_3: i16,
    pub temp_exterieur: i16,
}

impl fmt::Display for SensorsMsg {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.to_bytes().map(hex::encode) {
            Ok(data) => {
                write!(
                    f,
                    "{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
                    data[0..2].white(),
                    data[2..6].yellow(),
                    data[6..10].purple(),
                    data[10..14].blue(),
                    data[14..18].red(),
                    data[18..22].green(),
                    data[22..74].white(),
                    data[74..78].magenta(),
                    data[78..82].yellow(),
                    data[82..86].blue(),
                    data[86..98].white(),
                    data[98..102].green(),
                    data[102..106].red(),
                    data[106..110].blue(),
                    data[110..114].magenta(),
                )?;

                write!(f, "\n    SensorsMessage")?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp ECS: {}", self.temp_ecs).yellow()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp CDC: {}", self.temp_cdc).purple()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Depart 1: {}", self.temp_depart_1).blue()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Depart 2: {}", self.temp_depart_2).red()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Depart 3: {}", self.temp_depart_3).green()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Ambi 1: {}", self.temp_ambi_1).magenta()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Ambi 2: {}", self.temp_ambi_2).yellow()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Ambi 3: {}", self.temp_ambi_3).blue()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Cons 1: {}", self.temp_cons_1).green()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Cons 2: {}", self.temp_cons_2).red()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Cons 3: {}", self.temp_cons_3).blue()
                )?;
                write!(
                    f,
                    "\n\t {}",
                    format!("Temp Exterireur: {}", self.temp_exterieur).magenta()
                )
            }
            Err(_) => write!(f, "ERROR"),
        }
    }
}

/// What the boiler sends for a probe that is not installed (127.0 °C).
pub const NO_PROBE: i16 = 1270;

impl SensorsMsg {
    /// Now and then the radio drops or adds one bit in the middle of a message.
    /// Everything after it is shifted, so the room, setpoint and outside
    /// temperatures come out halved or doubled.
    ///
    /// Zones 2 and 3 give it away: a zone without a flow probe must not have a
    /// room probe either (both read exactly 127.0), and a room is never
    /// outside 0 to 50 °C. If zones 2 and 3 are both installed, a halved
    /// reading can still look plausible and go unnoticed.
    pub fn is_garbled(&self) -> bool {
        [
            (self.temp_depart_2, self.temp_ambi_2),
            (self.temp_depart_3, self.temp_ambi_3),
        ]
        .iter()
        .any(|&(flow, room)| {
            (flow == NO_PROBE) != (room == NO_PROBE)
                || (room != NO_PROBE && !(0..=500).contains(&room))
        })
    }
}

impl Assert for SensorsMsg {
    fn assert(&self) -> bool {
        self.len as usize == 0x38 // length is expected to represent the msg length(56)
    }
}

pub fn connect_sensors(
    rf: &mut Box<dyn RFClient>,
    config: &mut config::Frisquet,
) -> Result<(Metadata, SensorsMsg), ConnectError> {
    rf.set_network_id(Vec::from(config.network_id()?))?;

    let req_id = config.next_req_id()?;
    // 79e0001c
    send_cmd(
        rf,
        0x7e, // from
        0x80, // to
        config.association_id()?,
        req_id,
        1,
        03,
        &Cmd {
            data: vec![0x79, 0xe0, 0x00, 0x1c],
        },
    )?;

    loop {
        match filter(
            &rf.recv_timeout(Duration::new(5, 0))?,
            0x80,
            0x7e,
            config.association_id()?,
            req_id,
        )? {
            Some(payload) => {
                let (meta, data) = from_bytes(&payload)?;
                println!("RECV {} {}", meta, data);
                return Ok((meta, data));
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn garbled(data: &str) -> bool {
        let data = hex::decode(data).unwrap();
        let (_, sensors) = SensorsMsg::from_bytes((&data, 0)).unwrap();
        sensors.is_garbled()
    }

    // Real messages from the boiler.
    #[test]
    fn test_good_readings() {
        for data in [
            "3801a0027b017604f604f6017100000000000000001400000d017f0000000000000000000000db04f604f6018000c600c600dc00000000008d",
            "3801a402bf018d04f604f601e700690000000800001400000d01970000000000000000000000db04f604f6018500c600c600dc000000000089",
        ] {
            assert!(!garbled(data), "{}", data);
        }
    }

    #[test]
    fn test_halved_readings() {
        for data in [
            "3801a0027b017604f604f6017100000000000000001400000d017f00000000000000000000006d827b027b00c000630063006e000000000046",
            "38015902bf019204f604f601e700a50000000800000e00000d018900000000000000000000006e827b027b00c800630063006e00000000003d",
        ] {
            assert!(garbled(data), "{}", data);
        }
    }

    #[test]
    fn test_doubled_reading() {
        assert!(garbled(
            "3801a0024b017104f604f6016800000000000000001400000d01840000000000000000000001b609ec09ec0302018c018c01b8000000000116"
        ));
    }
}
