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
    time::{now},
    fs::{
        smart_wrappers::system_info::{SystemInfo},
        native_wrappers::{FileHashes,file_hasher,extent_checksums},
    db::{
        tables::{inode::{Fid},checksums::ChecksumData},
        syncwrapper::{SQLiteDB},
    },
};


/*
#[cfg(target_pointer_width = "64")]
pub async fn file_digest(
    path: &Path,
    limits: &SystemInfo,
    db: &SqliteDB,
) -> io::Result<Option<FileHashes>> {
    let stat = tokio::fs::symlink_metadata(path).await?;
    if stat.is_symlink() || !stat.is_file() {
        return Ok(None);
    }

    let _fd_permit = limits.acquire_fd_permit(1).await;



    todo!("factory integration needed")
    /*

    let current = now() as i64;
    let m = tokio::fs::metadata(path).await?;
    let size = m.len() as usize;
    let fid = Fid::new(&m);

    match db.lookup_inode_checksum::<C>(fid).await {
        Ok(Some(c)) => return Ok(FileHashes::new_minimal(m.len() as usize, c)),
        Err(e) => panic!("figure out error handling '{:?}'", e),
        Ok(None) => { }
    };

    let mem_permit = limits.acquire_memory_permits(MEM_REGION).await.unwrap();

    let fd = OpenOptions::new().read(true).open(path).await?.into_std().await;
    let map = tokio::task::spawn_blocking(move || -> io::Result<FileHashes> {
        file_hasher::<C>(&fd, MEM_REGION, size)
    }).await.unwrap()?;

    drop(fd_permit);
    drop(mem_permit);
    Ok(map)
    */
}
*/
