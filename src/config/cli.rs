use std::{
    path::{Path,PathBuf},
};

use clap::{Parser,Subcommand};


#[derive(Parser,Debug,Clone)]
#[command(version = "0.1.", about = "deduplication utility", author="wlc <codylaeder@gmail.com>")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
	#[arg(short='C',long="config",env="ARCHIVE_UTIL_CONFIG", help="override default config")]
	pub config: Option<PathBuf>,
	#[arg(short='s',long="sock",env="ARCHIVE_UTIL_SOCKET", help="override socket value found in config")]
	pub socket: Option<PathBuf>,
	#[arg(short='i',long="index",env="ARCHIVE_UTIL_INDEX", help="override the config index")]
	pub index: Option<PathBuf>,
	#[arg(short='L',long="log-dir",env="ARCHIVE_UTIL_LOGS", help="override logging directory")]
	pub logs: Option<PathBuf>,
}

#[derive(Subcommand,Debug,Clone)]
pub enum Command {
    /// Low-level filesystem and IO operations
    Internals {
        #[command(subcommand)]
        command: InternalsCommand,
    },
    /// Run the backup daemon
    Daemon,
    /// Run a backup
    Backup,
    /// Build or update the index
    Index,
}
impl Command {
    pub fn get_internal(&self) -> Option<&InternalsCommand> {
        match self {
            Self::Internals { command } => Some(command),
            _ => None,
        }
    }
}

#[derive(Subcommand,Debug,Clone)]
pub enum InternalsCommand {
    Fiemap {
        path: PathBuf,
    },
    Reflink {
        src: PathBuf,
        dst: PathBuf,
    },
    Hardlink {
        src: PathBuf,
        dst: PathBuf,
    },
    Symlink {
        src: PathBuf,
        dst: PathBuf,
    },
    Perms {
        src: PathBuf,
        dst: PathBuf,
    },
}
impl InternalsCommand {
    pub fn exec(&self) -> anyhow::Result<()> {
        match self {
            InternalsCommand::Fiemap { path } => {
                let f = std::fs::OpenOptions::new().read(true).write(false).open(&path)?;
                let map = crate::internals::fs::native_wrappers::read_extents(&f)?;
                println!("{:#?}", &map);
                Ok(())
            },
            /*todo*/
            _ => Ok(())
        }
    }
}


