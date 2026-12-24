use chrono::Duration;
use std::error::Error;
use std::{thread};
use warp10::{Data, Label, Value};
use reqwest::header::{HeaderMap, HeaderName};
use warp10::Warp10Serializable;


use crate::config::{Config, Frisquet, WarpConfig};
use crate::connect::ConnectError;
use crate::connect::sensors::{SensorsMsg, connect_sensors};
use crate::homeassistant::Publisher;
use crate::rf::RFClient;

/// Requests per reading, when the answers come back garbled.
const MAX_ATTEMPTS: u32 = 3;

pub fn run(rf: &mut Box<dyn RFClient>, config: &mut Config) -> Result<(), Box<dyn Error>> {
    let mut ha = match &config.ha_mqtt {
        Some(config) => Some(Publisher::new(config)?),
        None => None,
    };

    loop {
        match read_sensors(rf, config.frisquet()?) {
            Err(err) => {
                println!("rf error: {:?}", err);
                if let Some(ha) = &mut ha {
                    ha.missed();
                }
            }
            Ok(sensor) => {
                if let Some(ha) = &mut ha {
                    ha.publish(&sensor);
                }
                send_metrics(sensor, config.warp()?)
            }
        }

        thread::sleep(Duration::seconds(30).to_std()?);
    }
}

/// Reads the sensors, asking again when the answer is garbled.
fn read_sensors(
    rf: &mut Box<dyn RFClient>,
    config: &mut Frisquet,
) -> Result<SensorsMsg, ConnectError> {
    for _ in 0..MAX_ATTEMPTS {
        let (_meta, sensors) = connect_sensors(rf, config)?;
        if !sensors.is_garbled() {
            return Ok(sensors);
        }
        println!("garbled reading, ignored");
        thread::sleep(std::time::Duration::from_secs(2));
    }
    Err(ConnectError::new("only garbled readings"))
}

fn send_metrics(sensor: SensorsMsg, config: &WarpConfig) {
    let client = reqwest::blocking::Client::new();
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("x-warp10-token"), 
        config.token.parse().unwrap()
    );


    let data = vec![
        new_gts_with_temp("ecs", sensor.temp_ecs),
        new_gts_with_temp("cdc", sensor.temp_cdc),
        new_gts_with_temp("depart", sensor.temp_depart_1),
        new_gts_with_temp("ambiance", sensor.temp_ambi_1),
        new_gts_with_temp("consigne", sensor.temp_cons_1),
        new_gts_with_temp("exterieur", sensor.temp_exterieur),
    ];

    let response = client
        .post(&config.url)
        .headers(headers)
        .header("content-type", "text/plain; charset=utf-8")
        .body(serialize_data(&data))
        .send();

    if response.is_err() {
        let err = response.unwrap_err();
        println!("error: {:?}", err);
        println!("http error: {:?}", err.status());
    }
}

fn new_gts_with_temp(name: &str, temp: i16) -> Data{
    Data::new_without_time(
        None,
        format!("home.boiler.temperature.{}", name),
        vec![
            Label::new("name", "frisquet"),
        ],
        Value::Double(temp as f64 / 10.0),
    )
}

fn serialize_data(data: &[Data]) -> String {
    data.iter()
        .map(|d| d.warp10_serialize())
        .collect::<Vec<_>>()
        .join("\n")
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::rf::{RecvError, RecvTimeoutError, SendError};

    const GOOD: &str = "3801a0027b017604f604f6017100000000000000001400000d017f0000000000000000000000db04f604f6018000c600c600dc00000000008d";
    const HALVED: &str = "3801a0027b017604f604f6017100000000000000001400000d017f00000000000000000000006d827b027b00c000630063006e000000000046";

    /// Answers each request with the next reply, under the id of the request.
    struct Boiler {
        replies: Vec<&'static str>,
        request_id: u8,
    }

    impl RFClient for Boiler {
        fn set_network_id(&mut self, _: Vec<u8>) -> Result<(), String> {
            Ok(())
        }
        fn recv(&mut self) -> Result<Vec<u8>, RecvError> {
            unimplemented!()
        }
        fn recv_timeout(&mut self, _: std::time::Duration) -> Result<Vec<u8>, RecvTimeoutError> {
            if self.replies.is_empty() {
                return Err(RecvTimeoutError::Timeout);
            }
            let header = format!("3f7e803a{:02x}8103", self.request_id);
            Ok(hex::decode(header + self.replies.remove(0)).unwrap())
        }
        fn send(&mut self, payload: Vec<u8>) -> Result<(), SendError> {
            self.request_id = payload[4];
            Ok(())
        }
        fn sleep(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    fn read(replies: Vec<&'static str>) -> Result<SensorsMsg, ConnectError> {
        let mut rf: Box<dyn RFClient> = Box::new(Boiler { replies, request_id: 0 });
        let mut config = Frisquet {
            send_init: None,
            network_id: Some([1, 2, 3, 4]),
            association_id: Some(0x3a),
            request_id: Some(0),
        };
        read_sensors(&mut rf, &mut config)
    }

    #[test]
    fn test_asks_again_after_a_garbled_reading() {
        let sensors = read(vec![HALVED, GOOD]).unwrap();
        assert_eq!(sensors.temp_ambi_1, 219);
        assert_eq!(sensors.temp_cons_1, 220);
    }

    #[test]
    fn test_gives_up_when_every_reading_is_garbled() {
        assert!(read(vec![HALVED, HALVED, HALVED, GOOD]).is_err());
    }
}
