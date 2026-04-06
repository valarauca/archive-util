use std::{
    sync::{Arc},
    ops::{DerefMut},
    path::PathBuf,
};
use tokio::{
    sync::{Mutex},
};
use rusqlite::{
    Connection,
};

use crate::internals::{
    digest::{ChecksumHasher},
    db::tables::{
        inode::{LookupInodeChecksum,Fid},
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
        self.access(move |con| -> rusqlite::Result<Option<ChecksumData>> {
            let tx = con.unchecked_transaction()?;
            let mut query = LookupInodeChecksum::new(&tx)?;
            query.exec::<C>(fid)
        }).await
    }

    /// Provides a method to interact with the underlying sqlite database while letting the tokio
    /// executor know that we'll be blocking
    async fn access<F,R>(&self, lambda: F) -> rusqlite::Result<R>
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


}
