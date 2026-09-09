use std::error::Error;

use crate::config::Config;
use crate::connect::log::connect_log;
use crate::rf::RFClient;

pub fn run(rf: &mut Box<dyn RFClient>, config: &mut Config) -> Result<(), Box<dyn Error>> {
    connect_log(rf, config.frisquet()?)?;

    Ok(())
}
