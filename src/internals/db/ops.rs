use std::{
	os::unix::fs::MetadataExt,
    io::{ErrorKind},
    fs::{Metadata},
    ops::{Not},
};
use rusqlite::{
    Transaction,
};
use super::tables::{
    inode::{upsert_inode,Fid},
    checksums::{ChecksumData,ChecksumPK},
    path::{PathPK,upsert_path},
};

#[derive(Clone)]
pub(crate) enum DBStat {
    /// DBStat was invoked on a path that does not exist
    Tocou,
    /// DBStat was invoked on an irregular file (e.g.: pipe, socket, block, etc.)
    Irregular,
    /// Recusive symlink resolution required > 40 steps.
    /// As of Linux v4.2 this many symlinks will trigger `ELOOP`
    TooRecursive,
}

/*
pub(crate) fn db_sync_stat(tx: &Transaction<'_>, path: &str, depth: usize) -> anyhow::Result<DBStat> {
    if depth >= 40 {
        return Ok(DBStat::TooRecursive);
    }

    let stat = match std::fs::symlink_metdata(&path) {
        Ok(stat) => stat,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            delete_path(tx, path)?;
            return Ok(DBStat::Tocou);
        }
        Err(e) => return Err(e.into()),
    };

    if !stat.is_file() || !stat.is_dir() || !stat.is_symlink() {
        return Ok(DBStat::Irregular);
    }

    if fs_exists(&tx, &stat)?.not() {
        let statfs = get_fs_info_path(&path, &stat)?;
        insert_or_update_fs(&tx, &statfs)?;
    }
    let (fid, status) = upsert_inode(&tx, &m)?;
    let ppk = upsert_path(&tx, &path)?;
    set_inode_path(&tx, ppk, fid)?;

    if stat.is_symlink() {
        let target = match std::fs::read_link(&path) {
            Ok(target) => target,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                delete_path(tx, path)?;
                return Ok(DBStat::Tocou);
            }
            Err(e) => return Err(e.into()),
        };
    }
}
*/
