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
        inode::{lookup_inode_checksum,upsert_inode,set_inode_path,set_inode_checksum,Fid},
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

    /// Update information for an inode
    pub async fn update_node<M:MetadataExt>(&self, inode: &M, path: &str, now: i64, csum: &[ChecksumData]) -> anyhow::Result<()> {
        self.access_inplace(move |conn| -> anyhow::Result<()> {
            let tx = conn.transaction()?;
            if !fs_exists(&tx, inode)? {
                let f = std::fs::OpenOptions::new().read(true).open(path)?;
                let statfs = get_fs_info(&f)?;
                insert_or_update_fs(&tx, &statfs)?;
            }
            let (fid, _) = upsert_inode(&tx, inode, now, false)?;
            let ppk = upsert_path(&tx, path)?;
            set_inode_path(&tx, ppk, fid)?;

            // load bearing if statement, we should skip the last upsert if we haven't inserted
            // checksums
            if !csum.is_empty() {
                for c in csum {
                    let cpk = upsert_checksum(&tx, c)?;
                    set_inode_checksum(&tx, cpk)?;
                }
                let _ = upsert_inode(&tx, inode, now, true)?;
            }
            tx.commit()?;
            Ok(())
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
