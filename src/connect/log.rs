extern crate chrono;
use chrono::offset::Utc;
use chrono::DateTime;

use colored::Colorize;
use deku::prelude::*;
use hex;
use std::collections::HashMap;
use std::time;

use crate::config;
use crate::connect::{area, boiler, from_bytes, holiday, sensors, ConnectError, Metadata};
use crate::rf::RFClient;

pub fn connect_log(
    rf: &mut Box<dyn RFClient>,
    config: &mut config::Frisquet,
) -> Result<(), ConnectError> {
    rf.set_network_id(Vec::from(config.network_id()?))?;

    let mut inflight: HashMap<u8, String> = HashMap::new();

    println!("         {} {} {} {} {} {}", 
                            "ECS".blue(),
                            "CFG".red(),
                            "CDC".purple(),
                            "AMB".yellow(),
                            "SET".cyan(),
                            "EXT".green()
                        );

    loop {
        let payload = &rf.recv()?;
        let meta = match Metadata::from_bytes((payload, 0)) {
            Ok((_, meta)) => meta,
            Err(e) => {
                println!("meta err: {}", e.to_string());
                continue;
            }
        };

        // if meta.from_addr != 0x7e && meta.to_addr != 0x7e {
        //     continue;
        // }

        match inflight.get(&meta.request_id) {
            None => match meta.msg_type {
                0x17 => {
                    match payload[7..11] {
                        [0xa1, 0x54, 0x00, 0x18] => {
                            let _data = match from_bytes::<area::AreaMsg>(payload) {
                                Ok((_, data)) => data,
                                Err(e) => {
                                    println!(
                                        "ProgMsg err: {} - {}",
                                        e.to_string(),
                                        hex::encode(&payload[7..])
                                    );
                                    continue;
                                }
                            };
                            inflight.insert(meta.request_id, "a1540018".into());
                        }
                        [0xa0, 0xf0, 0x00, 0x15] => {
                            match meta.from_addr {
                                0x7e => {
                                    let _data = match from_bytes::<holiday::HolidayMsg>(payload) {
                                        Ok((_, data)) => data,
                                        Err(e) => {
                                            println!(
                                                "HolidayMsg err: {} - {}",
                                                e.to_string(),
                                                hex::encode(&payload[7..])
                                            );
                                            continue;
                                        }
                                    };
                                }
                                _ => {
                                    let _data = match from_bytes::<boiler::BoilerMsg>(payload) {
                                        Ok((_, data)) => data,
                                        Err(e) => {
                                            println!(
                                                "ProgMsg err: {} - {}",
                                                e.to_string(),
                                                hex::encode(&payload[7..])
                                            );
                                            continue;
                                        }
                                    };
                                }
                            };
                            inflight.insert(meta.request_id, "a0f00015".into());
                        }
                        _ => {
                            let _data = hex::encode(&payload[7..]);
                            inflight.insert(meta.request_id, "17".into());
                        }
                    }
                }
                _ => {
                    let data = hex::encode(&payload[7..]);
                    inflight.insert(meta.request_id, data);
                }
            },
            Some(req) => {
                match req.as_str() {
                    "79e0001c" => {
                        let data = match from_bytes::<sensors::SensorsMsg>(payload) {
                            Ok((_, data)) => data,
                            Err(e) => {
                                println!(
                                    "SensorsMsg err: {} - {}",
                                    e.to_string(),
                                    hex::encode(&payload[7..])
                                );
                                continue;
                            }
                        };
                        let system_time = time::SystemTime::now();
                        let datetime: DateTime<Utc> = system_time.into();
                        println!("{} {} {} {} {} {} {}", 
                            format!("{}", datetime.format("%H:%M:%S")),
                            format!("{:03}", data.temp_ecs).blue(),
                            format!("{:03}", data.temp_depart_1).red(),
                            format!("{:03}", data.temp_cdc).purple(),
                            format!("{:03}", data.temp_ambi_1).yellow(),
                            format!("{:03}", data.temp_cons_1).cyan(),
                            format!("{:03}", data.temp_exterieur).green()
                        );
                    },
                    &_ => {}
                };
                inflight.remove(&meta.request_id);
            }
        }

        // let (_, data) = T::from_bytes((&payload[7..], 0))?;
        // match filter(&rf.recv()?, 0x80, 0x7e, config.association_id()?, req_id)? {
        //     Some(payload) => {
        //         let (meta, data) = from_bytes(&payload)?;
        //         println!("RECV {} {}", meta, data);
        //         return Ok((meta, data));
        //     }
        //     None => {}
        // }
    }
}
