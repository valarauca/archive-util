use std::{
    sync::{Arc},
    ops::{DerefMut,Not},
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
        native_wrappers::{get_fs_info_path},
    },
    db::tables::{
        inode::{lookup_inode_checksum,upsert_inode,update_inode_clean,set_inode_path,set_inode_checksum,Fid},
        fs::{fs_exists,insert_or_update_fs},
        path::{upsert_path},
        checksums::{ChecksumData,upsert_checksum},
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
            lookup_inode_checksum::<C>(&tx, fid)
        }).await
    }

    /// Provides a means to concurrently update a file systems descriptor
    pub async fn update_node_during_fs_walk<M>(&self, stat: M, path: String, now: i64) -> anyhow::Result<()>
    where
        M: MetadataExt + Sized + Send + 'static,
    {
        self.access_concurrent(move |conn| -> anyhow::Result<()> {
            let tx = conn.transaction()?;
            if fs_exists(&tx, &stat)?.not() {
                let statfs = get_fs_info_path(&path, &stat)?;
                insert_or_update_fs(&tx, &statfs)?;
            }
            let (fid, _) = upsert_inode(&tx, &stat, now)?;
            let ppk = upsert_path(&tx, &path)?;
            set_inode_path(&tx, ppk, fid)?;
            tx.commit()?;
            Ok(())
        }).await
    }

    /// Accesses the internal Sqlite database from a thread, as to not block concurrent work.
    async fn access_concurrent<F,R>(&self, lambda: F) -> R
    where
        F: FnOnce(&mut Connection) -> R + Send + 'static,
        R: Send + 'static,
    {
        let guard = self.inner.clone().lock_owned().await;
        tokio::task::spawn_blocking(|| -> R {
            let mut guard = guard;
            (lambda)(guard.deref_mut())
        }).await.unwrap()
    }

    /// Lets the executor know that this thread will be blocked for an indefinate amount
    /// of time, so other threads can steal work. This does have some weird side effects
    /// for futures running within the same future this is spawned from, so this method
    /// should be used with caution.
    async fn access_inplace<F,R>(&self, lambda: F) -> R
    where
        F: FnOnce(&mut Connection) -> R,
    {
        let guard = self.inner.clone().lock_owned().await;
        tokio::task::block_in_place(|| -> R {
            let mut guard = guard;
            (lambda)(guard.deref_mut())
        })
    }
}
