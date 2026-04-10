use std::{
    collections::{HashMap},
    sync::{LazyLock},
    env::{vars,home_dir},
    borrow::Cow,
    path::{Path,PathBuf},
	ffi::{OsStr},
};
use anyhow::{Context};

use super::utils::{maybe_once_with,into_path_buf};

/// Returns XDG directories
#[allow(dead_code)]
pub struct Xdg {
    pub config_home: Cow<'static,Path>,
    pub data_home: Cow<'static,Path>,
    pub state_home: Cow<'static,Path>,
    pub data_dirs: Cow<'static,Path>,
    pub config_dirs: Cow<'static,Path>,
    pub cache_home: Cow<'static,Path>,
    pub runtime_dir: Cow<'static,Path>,
}
impl Xdg {
	/// Returns XDG based directories
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self {
            data_home: get_xdg_value("XDG_DATA_HOME", "~/.local/share")?,
            config_home: get_xdg_value("XDG_CONFIG_HOME", "~/.config")?,
            state_home: get_xdg_value("XDG_STATE_HOME", "~/.local/state")?,
            data_dirs: get_xdg_value("XDG_DATA_DIRS", "/usr/local/share:/usr/share")?,
            config_dirs: get_xdg_value("XDG_CONFIG_DIRS", "/etc/xdg")?,
            cache_home: get_xdg_value("XDG_CACHE_HOME", "~/.cache")?,
            runtime_dir: get_xdg_value("XDG_RUNTIME_DIR", "/tmp/")?,
        })
    }

    /// Append something to an interior specification
    pub fn append<F,I>(&self, lambda: F, iter: I) -> PathBuf
    where
        F: for<'a> FnOnce(&'a Self) -> &'a Cow<'static,Path>,
        I: IntoIterator<Item=&'static str>,
    {
        let mut p = lambda(self).to_path_buf();
        for i in iter {
            p.push(i);
        }
        p
    }
}



fn get_xdg_value(env: &str, default: &'static str) -> anyhow::Result<Cow<'static,Path>> {
    let path_str = get_env_with(env,default);
    let path = Path::new(path_str);
    if path_str.starts_with(".") {
        anyhow::bail!("refusing to use '{}' for (env: '{}'), relative directories are nonsense", path_str, env);
    }
    if path_str.starts_with("~") {
        let home: &'static Path = HOME.as_ref()
            .map(|c| c.as_ref())
            .ok_or_else(|| anyhow::anyhow!("no HOME directory found"))?;
		return Ok(Cow::from(into_path_buf(home.components().chain(path.components().filter(|s| s.as_os_str() != OsStr::new("~"))))));
    }
    if path.is_absolute() {
		return Ok(Cow::from(Path::new(path)));
    }

    anyhow::bail!("path: '{}' for (env: '{}', default: '{}') makes no sense", path.display(), env, default);
}

static ENV: LazyLock<HashMap<String,String>> = LazyLock::new(|| std::env::vars().collect::<HashMap<String,String>>());

pub fn get_env(var: &str) -> Option<&'static str> {
    ENV.get(var).map(|x| x.as_str())
}

pub fn get_env_with(var: &str, default: &'static str) -> &'static str {
    ENV.get(var).map(|x| x.as_str()).unwrap_or(default)
}

static HOME: LazyLock<Option<Cow<'static,Path>>> = LazyLock::new(|| setup_home());

fn setup_home() -> Option<Cow<'static,Path>> {
    let home: Cow<'static,Path> = get_env("HOME")
        .into_iter()
        .map(|p| Cow::from(Path::new(p)))
        .chain(maybe_once_with(|| home_dir().map(|p| Cow::from(p))))
        .next()?;
    let s: std::fs::Metadata = home.as_ref()
        .metadata()
        .ok()?;
    s.is_dir().then(|| home)
}

