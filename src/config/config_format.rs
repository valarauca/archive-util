use std::{
    path::{Path,PathBuf},
};
use bytesize::{ByteSize};
use serde::{Serialize,Deserialize};
use anyhow::{Context};

use super::env::{Xdg};

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
pub struct Config {
    pub limits: Limits,
    pub daemon: Daemon,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
pub struct Daemon {
    pub index: Option<PathBuf>,
    pub socket: Option<PathBuf>,
    pub logs: Option<PathBuf>,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
pub struct Limits {
    pub memory: Option<ByteSize>,
    pub fds: Option<usize>,
}


pub fn get_config(
    provided: &Option<&Path>,
    socket: &Option<&Path>,
    index: &Option<&Path>,
    logs: &Option<&Path>,
    xdg: &Xdg,
) -> anyhow::Result<Config> {
    let config_path = get_config_path(provided,xdg)?;
    let mut config = if config_path.exists() {
        let config: String = std::fs::read_to_string(&config_path)
            .with_context(|| format!("failed to load config path '{}'", config_path.display()))?;
        let config = toml::from_str(&config)
            .with_context(|| format!("failed to parse config '{}'", config_path.display()))?;
        config
    } else {
        Config::default()
    };

    if let Some(socket) = socket {
        config.daemon.socket = Some(socket.to_path_buf());
    }
    if let Some(index) = index {
        config.daemon.index = Some(index.to_path_buf());
    }
    if let Some(logs) = logs {
        config.daemon.logs = Some(logs.to_path_buf());
    }

    /*
     * Setup some defaults
     *
     */
    if config.daemon.logs.is_none() {
        config.daemon.logs = Some(xdg.append(|x| &x.state_home, ["archive-util", "logs"]));
    }
    if config.daemon.index.is_none() {
        config.daemon.index = Some(xdg.append(|x| &x.state_home, ["archive-util", "db", "sqlite"]));
    }
    if config.daemon.index.is_none() {
        config.daemon.socket = Some(xdg.append(|x| &x.runtime_dir, ["archive-util", "socket", "sock"]));
    }

    Ok(config)
}

fn get_config_path(provided: &Option<&Path>,xdg: &Xdg) -> anyhow::Result<PathBuf> {
    if let Some(cli) = provided {
        match cli.try_exists() {
            Ok(true) => return Ok(cli.to_path_buf()),
            Ok(false) => anyhow::bail!("cli provided config path: '{}' does not exist", cli.display()),
            Err(e) => anyhow::bail!("error: '{:?}' occured while checking if cli config path '{}' exists", e, cli.display()),
        };
    }
    let mut config_home = xdg.config_home.as_ref().to_path_buf();
    config_home.push("archive-util");
    config_home.push("archive-util.toml");
    Ok(config_home)
}
