use std::{
    path::{PathBuf},
    io::{Write},
};

use clap::{Parser,Subcommand,ValueEnum};
use super::regex_helper::{RegexFilter};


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

#[derive(Debug,Clone,Copy,ValueEnum)]
pub enum StrongHash {
    #[value(alias("blake3"))]
    Blake3,
    #[value(alias("sha-256"))]
    Sha256,
    #[value(alias("sha-512"))]
    Sha512,
}

#[derive(Debug,Clone,Copy,ValueEnum)]
pub enum WeakHash {
    #[value(alias("xxhash64"))]
    XXHash64,
    #[value(alias("xxhash128"))]
    XXHash128,
    #[value(alias("xxhash64v3"))]
    XXHashv364,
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
    #[command(about = "indexes part of a file system")]
    Index {
        #[arg(long="progress", help="display progress bar")]
        progress: Option<bool>,
        #[arg(long="skip-hidden", help="skip hidden files")]
        skip_hidden: Option<bool>,
        #[arg(long="skip-hidden-dirs", help="skip hidden-directories")]
        skip_hidden_dirs: Option<bool>,
        #[arg(long="same-fs",help="do not cross filesystem boundaries")]
        same_fs: Option<bool>,
        #[arg(long="no-follow-symlinks",help="do not follow symlinks")]
        no_follow_symlinks: Option<bool>,
        #[arg(long="no-hashing", help = "only collect information about inodes, do not hash")]
        no_hashing: Option<bool>,
        #[arg(long="no-strong-hashing", help = "only collect information about inodes, do not hash")]
        no_strong_hashing: Option<bool>,
        #[arg(long="no-weak-hashing", help = "only collect information about inodes, do not hash")]
        no_weak_hashing: Option<bool>,
        #[arg(long="no-extent-hashing", help = "only collect information about extents, do not hash them")]
        no_extent_hashing: Option<bool>,
        #[arg(long="strong-hash", help="strong hashing algorithm", default_value="blake-3")]
        strong_hash: Option<Vec<StrongHash>>,
        #[arg(long="weak-hash", help="weak hashing algorithm", default_value="xxhash128")]
        weak_hash: Option<Vec<WeakHash>>,
        #[arg(long="skip-dir", help="do not descend into specific directories")]
        skip_dir: Option<Vec<RegexFilter>>,
    }
}
impl Command {
    pub fn get_internal(&self) -> Option<&InternalsCommand> {
        match self {
            Self::Internals { command } => Some(command),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum FSKind {
    #[value(aliases = ["f", "file"])]
    File,
    #[value(aliases = ["d", "dir"])]
    Dir,
    #[value(aliases = ["s", "sym", "symlink"])]
    Symlink,
}

#[derive(Subcommand,Debug,Clone)]
pub enum InternalsCommand {
    #[command(about="dumps information about the extent map")]
    Fiemap {
        #[arg(help = "file whos extent map will be read")]
        path: PathBuf,
        #[arg(short='o',long="output", help = "file to write the fiemap information to")]
        output: Option<PathBuf>,
    },
    Search {
        path: PathBuf,
        #[arg(short='t', long="type", help="skip hidden files")]
        kind: Option<FSKind>,
        #[arg(short='a',long="skip-hidden", default_value_t = false, help="skip hidden files & directories")]
        skip_hidden: bool,
        #[arg(short='x', long="same-fs",help="do not cross filesystem boundaries")]
        same_fs: Option<bool>,
        #[arg(short='P', long="no-follow-symlinks",help="do not follow symlinks")]
        no_follow_symlinks: Option<bool>,
        #[arg(short='n',long = "name", help="attempt to match file name", conflicts_with="regex")]
        name: Option<String>,
        #[arg(short='p',long= "path", help="use a regex against the path", conflicts_with="name")]
        regex: Option<String>,
    },
    #[command(about="reflinks 2 files")]
    Reflink {
        #[arg(help="source, already existing file")]
        src: PathBuf,
        #[arg(help="destination, to be created file")]
        dst: PathBuf,
        #[arg(short='y', long="yes", help="confirm to remove/truncate already present files")]
        yes: Option<bool>,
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
            InternalsCommand::Fiemap { path, output } => {
                let f = std::fs::OpenOptions::new().read(true).write(false).open(&path)?;
                let map = crate::internals::fs::native_wrappers::read_extents(&f)?;
                match output {
                    None => println!("{:#?}", &map),
                    Some(output) => {
                        let s = serde_json::to_string(&map).unwrap();
                        let mut f2 = std::fs::OpenOptions::new().read(true).write(true).create(true).open(output)?;
                        f2.write_all(s.as_bytes())?;
                        f2.sync_all()?;
                    }
                };
                Ok(())
            },
            InternalsCommand::Reflink { src, dst, yes } => {
                let confirm = yes.clone().unwrap_or(false);
                let src = std::fs::OpenOptions::new().read(true).write(false).open(&src)?;
                let dst = if dst.try_exists()? {
                    if !confirm {
                        eprintln!("dst already exists, pass '-y' to overwrite");
                        return Ok(());
                    }
                    std::fs::OpenOptions::new().read(true).write(true).truncate(true).create(true).open(&dst)?
                } else {
                    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&dst)?
                };
                crate::internals::fs::native_wrappers::reflink(&src,&dst)?;
                Ok(())
            },
            InternalsCommand::Search { .. } => {
                todo!("idk");
            },
            /*todo*/
            _ => Ok(())
        }
    }
}


