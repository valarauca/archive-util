use std::{
    path::{Path},
    io::{self},
};

use crate::internals::{
    digest::{
        ChecksumHasher,
        xxhash64::{XXHash64Wrapper},
        blake3::{Blake3Wrapper},
    }
    fs::smart_wrappers::system_info::{SystemInfo},
    db::{
        tables::fs::{Dev},
        syncwrapper::{SQLiteDB},
    },
};

pub async fn file_digest<C: ChecksumHasher>(
    path: &Path,
    limits: &SystemInfo,
) -> io::Result<()> {

    let fd = limits.acquire_fd_permit(1).await;
    let m = tokio::fs::metadata(path).await?;
    let d = Dev::new(&m);
    let fieclone_support = limits.get_fs_info(d).unwrap().fieclone;
    let fd = OpenOptions::new().read(true).open(path).await?;



    drop(fd);
    Ok(())
}
