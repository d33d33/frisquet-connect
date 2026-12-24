use chrono::Duration;
use std::error::Error;
use std::{thread};
use warp10::{Data, Label, Value};
use reqwest::header::{HeaderMap, HeaderName};
use warp10::Warp10Serializable;


use crate::config::{Config, WarpConfig};
use crate::connect::sensors::{SensorsMsg, connect_sensors};
use crate::homeassistant::Publisher;
use crate::rf::RFClient;

pub fn run(rf: &mut Box<dyn RFClient>, config: &mut Config) -> Result<(), Box<dyn Error>> {
    let mut ha = match &config.ha_mqtt {
        Some(config) => Some(Publisher::new(config)?),
        None => None,
    };

    loop {
        match connect_sensors(rf, config.frisquet()?) {
            Err(err) => {
                println!("rf error: {:?}", err);
                if let Some(ha) = &mut ha {
                    ha.missed();
                }
            }
            Ok((_meta, sensor)) => {
                if let Some(ha) = &mut ha {
                    ha.publish(&sensor);
                }
                send_metrics(sensor, config.warp()?)
            }
        }

        thread::sleep(Duration::seconds(30).to_std()?);
    }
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