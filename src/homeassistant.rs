//! Publishes the boiler readings to Home Assistant, through MQTT discovery.

use std::time::Duration;

use paho_mqtt as mqtt;
use serde_json::{Value, json};

use crate::config::HaMqttConfig;
use crate::connect::sensors::SensorsMsg;

const STATE_TOPIC: &str = "frisquet/state";
const AVAILABILITY_TOPIC: &str = "frisquet/availability";

/// What the boiler sends for a probe that is not installed (127.0 °C).
const NO_PROBE: i16 = 1270;

/// Unanswered requests in a row before the sensors are marked unavailable:
/// a single lost radio frame is not an outage.
const MAX_MISSED: u32 = 3;

/// (key, name in Home Assistant)
const SENSORS: [(&str, &str); 6] = [
    ("ecs", "ECS"),
    ("cdc", "Corps de chauffe"),
    ("depart", "Départ"),
    ("ambiance", "Ambiance"),
    ("consigne", "Consigne"),
    ("exterieur", "Extérieur"),
];

pub struct Publisher {
    client: mqtt::Client,
    username: Option<String>,
    password: Option<String>,
    missed: u32,
}

impl Publisher {
    /// Does not connect: a broker that is down must not stop the readings.
    pub fn new(config: &HaMqttConfig) -> Result<Publisher, mqtt::Error> {
        let options = mqtt::CreateOptionsBuilder::new()
            .server_uri(&config.broker)
            .client_id(&config.client_id)
            .persistence(mqtt::PersistenceType::None)
            .finalize();
        let mut client = mqtt::Client::new(options)?;
        client.set_timeout(Duration::from_secs(5));

        Ok(Publisher {
            client,
            username: config.username.clone(),
            password: config.password.clone(),
            missed: 0,
        })
    }

    /// The boiler answered.
    pub fn publish(&mut self, sensors: &SensorsMsg) {
        self.missed = 0;
        self.report(|p| {
            p.connect()?;
            p.send(STATE_TOPIC, state(sensors).to_string(), false)?;
            p.send(AVAILABILITY_TOPIC, "online".into(), true)
        });
    }

    /// The boiler did not answer.
    pub fn missed(&mut self) {
        self.missed = self.missed.saturating_add(1);
        if self.missed < MAX_MISSED {
            return;
        }
        self.report(|p| {
            p.connect()?;
            p.send(AVAILABILITY_TOPIC, "offline".into(), true)
        });
    }

    fn report(&self, action: impl Fn(&Publisher) -> Result<(), mqtt::Error>) {
        if let Err(err) = action(self) {
            println!("home assistant mqtt error: {}", err);
        }
    }

    /// Connects if needed, and announces the sensors on each new connection.
    fn connect(&self) -> Result<(), mqtt::Error> {
        if self.client.is_connected() {
            return Ok(());
        }

        // If this program dies, the broker marks the sensors unavailable.
        let will = mqtt::Message::new_retained(AVAILABILITY_TOPIC, "offline", 1);
        let mut options = mqtt::ConnectOptionsBuilder::new();
        options
            .keep_alive_interval(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(5))
            .clean_session(true)
            .will_message(will);
        if let Some(username) = &self.username {
            options.user_name(username);
        }
        if let Some(password) = &self.password {
            options.password(password);
        }
        self.client.connect(options.finalize())?;

        for (key, name) in SENSORS {
            self.send(&discovery_topic(key), discovery(key, name).to_string(), true)?;
        }
        Ok(())
    }

    fn send(&self, topic: &str, payload: String, retained: bool) -> Result<(), mqtt::Error> {
        let message = if retained {
            mqtt::Message::new_retained(topic, payload, 1)
        } else {
            mqtt::Message::new(topic, payload, 1)
        };
        self.client.publish(message)
    }
}

fn discovery_topic(key: &str) -> String {
    format!("homeassistant/sensor/frisquet/{}/config", key)
}

fn discovery(key: &str, name: &str) -> Value {
    json!({
        "name": name,
        "unique_id": format!("frisquet_temp_{}", key),
        "default_entity_id": format!("sensor.chaudiere_temp_{}", key),
        "device_class": "temperature",
        "state_class": "measurement",
        "unit_of_measurement": "°C",
        "state_topic": STATE_TOPIC,
        "value_template": format!("{{{{ value_json.{} }}}}", key),
        "availability_topic": AVAILABILITY_TOPIC,
        "device": {
            "identifiers": ["frisquet"],
            "name": "Chaudière",
            "manufacturer": "Frisquet",
        },
    })
}

fn state(sensors: &SensorsMsg) -> Value {
    json!({
        "ecs": celsius(sensors.temp_ecs),
        "cdc": celsius(sensors.temp_cdc),
        "depart": celsius(sensors.temp_depart_1),
        "ambiance": celsius(sensors.temp_ambi_1),
        "consigne": celsius(sensors.temp_cons_1),
        "exterieur": celsius(sensors.temp_exterieur),
    })
}

/// `None` becomes a JSON null, which Home Assistant shows as unknown.
fn celsius(tenths: i16) -> Option<f64> {
    (tenths != NO_PROBE).then(|| tenths as f64 / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect::from_bytes;

    fn reading(hex: &str) -> SensorsMsg {
        let (_, sensors) = from_bytes(&hex::decode(hex).unwrap()).unwrap();
        sensors
    }

    #[test]
    fn test_state_of_a_real_reading() {
        let sensors = reading(
            "3f7e803af8810338014f0253018d04f604f6017f00000000000000000c00000d01680000000000000000000000de04f604f6018a00c600c600dc00000000007c",
        );
        assert_eq!(
            state(&sensors),
            json!({"ecs": 33.5, "cdc": 59.5, "depart": 39.7, "ambiance": 22.2, "consigne": 22.0, "exterieur": 12.4})
        );
    }

    #[test]
    fn test_negative_and_missing_probe() {
        assert_eq!(celsius(-35), Some(-3.5));
        assert_eq!(celsius(NO_PROBE), None);
    }

    #[test]
    fn test_discovery_matches_state() {
        let sensors = reading(
            "3f7e803af8810338014f0253018d04f604f6017f00000000000000000c00000d01680000000000000000000000de04f604f6018a00c600c600dc00000000007c",
        );
        let state = state(&sensors);
        for (key, name) in SENSORS {
            assert!(state.get(key).is_some(), "{} is not published", key);
            assert_eq!(
                discovery(key, name)["value_template"],
                format!("{{{{ value_json.{} }}}}", key)
            );
        }
    }
}
