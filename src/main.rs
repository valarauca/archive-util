#![allow(unused_imports,dead_code)]
pub mod internals;
mod config;
use self::config::{load,InternalsCommand,Command};

pub mod operations;

fn main() -> Result<(), Box<dyn std::error::Error>> {

    // load CLI & configuration
    let (cmd,_config) = match load(None) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{:?}", e);
            std::process::exit(1);
        }
    };

    if let Some(internals) = cmd.get_internal() {
        internals.exec()?;
        return Ok(());
    }

    // TODO more complex things

    return Ok(())
}
