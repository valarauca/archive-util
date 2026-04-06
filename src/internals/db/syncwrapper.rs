use std::{
    sync::{Arc},
    ops::{DerefMut},
    path::PathBuf,
	os::unix::fs::MetadataExt,
};
use tokio::{
    sync::{Mutex},
};
use rusqlite::{
    Connection,
};

use crate::internals::{
    digest::{ChecksumHasher},
    fs::{
        native_wrappers::{get_fs_info},
    },
    db::tables::{
        inode::{LookupInodeChecksum,UpsertInode,SetInodePath,SetInodeChecksum,Fid},
        fs::{fs_exists,insert_or_update_fs},
        checksums::{ChecksumData},
    },
};

#[derive(Clone)]
pub struct SQLiteDB {
    inner: Arc<Mutex<Connection>>,
}
impl SQLiteDB {

    /// Open a connection
    pub async fn open(path: PathBuf) -> rusqlite::Result<Self> {
        let conn = tokio::task::spawn_blocking(|| -> rusqlite::Result<Connection> {
            Connection::open(path)
        }).await.unwrap()?;
        Ok(Self { inner: Arc::new(Mutex::new(conn)) })
    }

    /// Inspect DB to see if we have checksum data on a inode
    pub async fn lookup_inode_checksum<C: ChecksumHasher>(&self, fid: Fid) -> rusqlite::Result<Option<ChecksumData>> {
        self.access_concurrent(move |con| -> rusqlite::Result<Option<ChecksumData>> {
            let tx = con.unchecked_transaction()?;
            let mut query = LookupInodeChecksum::new(&tx)?;
            query.exec::<C>(fid)
        }).await
    }

    pub async fn update_node<M:MetadataExt>(&self, inode: &M, path: &Path, now: i64, csum: &[ChecksumData]) -> anyhow::Result<()> {

        self.access_inplace(move |conn| -> anyhow::Result<()> {
            let tx = con.transaction()?;

            if !fs_exists(&tx, inode)? {
                let f = std::fs::OpenOptions::new().read(true).open(path)?;
                let statfs = get_fs_info(&f)?;
                insert_or_update_fs(&tx, &statfs)?;
            }

            let (fid, _) = upsert_inode.exec(inode, now, false)?;
        })
    }

    /// Provides a method to interact with the underlying sqlite database while letting the tokio
    /// executor know that we'll be blocking
    async fn access_concurrent<F,R>(&self, lambda: F) -> rusqlite::Result<R>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let guard = self.inner.clone().lock_owned().await;
        tokio::task::spawn_blocking(|| -> rusqlite::Result<R> {
            let mut guard = guard;
            (lambda)(guard.deref_mut())
        }).await.unwrap()
    }

    async fn access_inplace<F,R>(&self, lambda: F) -> rusqlite::Result<R>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<R>,
    {
        let guard = self.inner.clone().lock_owned().await;
        tokio::task::block_in_place(|| -> rusqlite::Result<R> {
            let mut guard = guard;
            (lambda)(guard.deref_mut())
        })
    }


}
