
use std::{
    ffi::{OsString},
};

use clap::{Parser};

mod cli;
mod config_format;
use self::config_format::{get_config};
pub mod env;
pub use self::env::{Xdg};
pub mod utils;
pub mod regex_helper;

#[allow(unused_imports)]
pub use self::config_format::{Limits,Daemon,Config};
#[allow(unused_imports)]
pub use self::cli::{Command,InternalsCommand,Cli};

/// optional escape hatch for testing
#[allow(invalid_type_param_default)]
pub fn load<I=Option<&'static str>>(iter: I) -> anyhow::Result<(Command,Config)>
where
    I: IntoIterator<Item=&'static str>,
{
    let args: Vec<OsString> = iter.into_iter().map(OsString::from).collect();
    let cli = if !args.is_empty() {
        Cli::try_parse_from(args)?
    } else {
        Cli::parse()
    };

    let xdg = Xdg::new()?;
    let config = get_config(
        &cli.config.as_ref().map(AsRef::as_ref),
        &cli.socket.as_ref().map(AsRef::as_ref),
        &cli.index.as_ref().map(AsRef::as_ref),
        &cli.logs.as_ref().map(AsRef::as_ref),
        &xdg
    )?;
    Ok((cli.command, config))
}

