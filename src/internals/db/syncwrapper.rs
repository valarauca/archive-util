use std::{
    sync::{Arc},
    ops::{DerefMut,Not},
    path::PathBuf,
    collections::{HashSet},
	os::unix::fs::MetadataExt,
    fs::{Metadata,OpenOptions},
};
use tokio::{
    sync::{Mutex},
};
use rusqlite::{
    Connection,
};

use crate::internals::{
    digest::{ChecksumName,ChecksumData},
    fs::native_wrappers::{get_fs_info_path,read_extents,FileMap},
    db::tables::{
        find_reflink_candidate,bulk_upsert_extents,
        inode::{lookup_inode_checksum,upsert_inode,set_inode_path,Fid,set_inode_checksum},
        fs::{fs_exists,insert_or_update_fs},
        path::{upsert_path},
        checksums::{upsert_checksum,HashDataStatus},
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
    pub async fn lookup_inode_checksum(&self, fid: Fid, name: ChecksumName) -> rusqlite::Result<Option<ChecksumData>> {
        self.access_concurrent(move |con| -> rusqlite::Result<Option<ChecksumData>> {
            let tx = con.unchecked_transaction()?;
            lookup_inode_checksum(&tx, fid, name)
        }).await
    }

    /// Provides a means to concurrently update a file systems descriptor
    pub async fn update_node_during_fs_walk<M>(&self, stat: M, path: String) -> anyhow::Result<Option<(Fid,HashDataStatus)>>
    where
        M: MetadataExt + Sized + Send + 'static,
    {
        self.access_concurrent(move |conn| -> anyhow::Result<Option<(Fid,HashDataStatus)>> {
            let tx = conn.transaction()?;
            if fs_exists(&tx, &stat)?.not() {
                let statfs = get_fs_info_path(&path, &stat)?;
                insert_or_update_fs(&tx, &statfs)?;
            }
            let is_file = (stat.mode() & libc::S_IFREG) != 0;
            let (fid, state) = upsert_inode(&tx, &stat)?;
            let ppk = upsert_path(&tx, &path)?;
            set_inode_path(&tx, ppk, fid)?;
            tx.commit()?;
            Ok(is_file.then(|| (fid,state)))
        }).await
    }

    /*
    /// All stat calls take a transactions to ensure the DB is fully up-to-date with the on-disk
    /// information
    pub async fn stat(&self, path: String) -> anyhow::Result<(Fid,Metadata,Option<HashDataStatus>)> {
        self.access_concurrent(move |conn| -> anyhow::Result<(Fid,Metadata)> {
            let tx = conn.transaction()?;

            let stat = std::fs::symlink_metdata(&path).with_context(||path)?;
            if fs_exists(&tx, &stat)?.not() {
                let statfs = get_fs_info_path(&path, &stat)?;
                insert_or_update_fs(&tx, &statfs)?;
            }
            let (fid, status) = upsert_inode(&tx, &m)?;
            let ppk = upsert_path(&tx, &path)?;
            set_inode_path(&tx, ppk, fid)?;

            let is_file = (stat.mode() & libc::S_IFREG) != 0;
            tx.commit()?;
            (fid, m, status)
        }
    }
    */

    pub async fn check_if_reflinked(&self, stat: Metadata, path: String) -> anyhow::Result<(FileMap,Option<HashSet<String>>)> {
        self.access_concurrent(move |conn| -> anyhow::Result<(FileMap,Option<HashSet<String>>)> {
            let tx = conn.transaction()?;
            let f = OpenOptions::new().read(true).write(false).open(&path)?;
            let extents = read_extents(&f)?;
            let fid = Fid::new(&stat);
            bulk_upsert_extents(&tx, &fid, &extents.extents)?;
            let reflinks = if extents.all_shared() {
                find_reflink_candidate(&tx, &fid)?
            } else {
                None
            };
            tx.commit()?;
            Ok((extents,reflinks))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use crate::internals::{
        digest::{ChecksumData},
        db::tables::inode::{update_inode_clean},
    };

    #[derive(Clone)]
    struct MockMetadata {
        ino: u64,
        dev: u64,
        nlink: u64,
        uid: u32,
        gid: u32,
        size: u64,
        mode: u32,
        atime: i64,
        ctime: i64,
        mtime: i64,
    }

    impl MetadataExt for MockMetadata {
        fn dev(&self) -> u64 { self.dev }
        fn ino(&self) -> u64 { self.ino }
        fn mode(&self) -> u32 { self.mode }
        fn nlink(&self) -> u64 { self.nlink }
        fn uid(&self) -> u32 { self.uid }
        fn gid(&self) -> u32 { self.gid }
        fn rdev(&self) -> u64 { 0 }
        fn size(&self) -> u64 { self.size }
        fn atime(&self) -> i64 { self.atime }
        fn atime_nsec(&self) -> i64 { 0 }
        fn mtime(&self) -> i64 { self.mtime }
        fn mtime_nsec(&self) -> i64 { 0 }
        fn ctime(&self) -> i64 { self.ctime }
        fn ctime_nsec(&self) -> i64 { 0 }
        fn blksize(&self) -> u64 { 4096 }
        fn blocks(&self) -> u64 { (self.size + 511) / 512 }
    }

    fn mock_file(ino: u64, size: u64) -> MockMetadata {
        MockMetadata {
            ino,
            dev: 100,
            nlink: 1,
            uid: 1000,
            gid: 1000,
            size,
            mode: libc::S_IFREG | 0o644,
            atime: 1000000000,
            ctime: 1000000000,
            mtime: 1000000000,
        }
    }

    async fn setup_test_db() -> SQLiteDB {
        let conn = tokio::task::spawn_blocking(|| -> rusqlite::Result<Connection> {
            let conn = Connection::open_in_memory()?;
            conn.execute_batch(include_str!("schema.sql"))?;
            conn.execute(
                "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
                (),
            )?;
            Ok(conn)
        }).await.unwrap().unwrap();
        SQLiteDB { inner: Arc::new(Mutex::new(conn)) }
    }

    #[tokio::test]
    async fn test_update_node_during_fs_walk_inserts_new_inode() {
        let db = setup_test_db().await;
        let meta = mock_file(1, 1024);

        let _ = db.update_node_during_fs_walk(meta, "/test/file.txt".to_string()).await.unwrap();

        let result = db.access_concurrent(|conn| -> anyhow::Result<(i64, i64, i64)> {
            let tx = conn.unchecked_transaction()?;
            let result: (i64, i64, i64) = tx.query_row(
                "SELECT ino, dev, hash_data_dirty FROM inode WHERE ino = 1 AND dev = 100",
                (),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            )?;
            Ok(result)
        }).await.unwrap();

        assert_eq!(result.0, 1);
        assert_eq!(result.1, 100);
        assert_eq!(result.2, 2);
    }

    #[tokio::test]
    async fn test_update_node_during_fs_walk_updates_existing_inode() {
        let db = setup_test_db().await;
        let meta = mock_file(1, 1024);

        let meta1 = meta.clone();
        db.update_node_during_fs_walk(meta1, "/test/file.txt".to_string()).await.unwrap();

        let mut meta2 = meta.clone();
        meta2.size = 1024;
        db.update_node_during_fs_walk(meta2, "/test/file.txt".to_string()).await.unwrap();

        let count = db.access_concurrent(|conn| -> anyhow::Result<i64> {
            let tx = conn.unchecked_transaction()?;
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM inode WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            Ok(count)
        }).await.unwrap();

        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn test_update_node_during_fs_walk_marks_dirty_on_metadata_change() {
        let db = setup_test_db().await;
        let meta = mock_file(1, 1024);

        let meta1 = meta.clone();
        db.update_node_during_fs_walk(meta1, "/test/file.txt".to_string()).await.unwrap();

        let meta2 = meta.clone();
        db.access_concurrent(move |conn| -> anyhow::Result<()> {
            let tx = conn.transaction()?;
            let fid = Fid::new(&meta2);
            let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
            let checksum_pk = upsert_checksum(&tx, &checksum)?;
            set_inode_checksum(&tx, checksum_pk, fid)?;
            update_inode_clean(&tx, fid)?;
            tx.commit()?;
            Ok(())
        }).await.unwrap();

        let mut meta3 = meta.clone();
        meta3.size = 2046;
        meta3.mtime = 3000000000;
        db.update_node_during_fs_walk(meta3, "/test/file.txt".to_string()).await.unwrap();

        let (hash_status, hash_count) = db.access_concurrent(|conn| -> anyhow::Result<(i64, i64)> {
            let tx = conn.unchecked_transaction()?;
            let status: i64 = tx.query_row(
                "SELECT hash_data_dirty FROM inode WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM file_hashes WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            Ok((status, count))
        }).await.unwrap();

        assert_eq!(hash_status, 1);
        assert_eq!(hash_count, 0);
    }

    #[tokio::test]
    async fn test_update_node_during_fs_walk_preserves_clean_when_unchanged() {
        let db = setup_test_db().await;
        let meta = mock_file(1, 1024);

        let meta1 = meta.clone();
        db.update_node_during_fs_walk(meta1, "/test/file.txt".to_string()).await.unwrap();

        let meta2 = meta.clone();
        db.access_concurrent(move |conn| -> anyhow::Result<()> {
            let tx = conn.transaction()?;
            let fid = Fid::new(&meta2);
            let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
            let checksum_pk = upsert_checksum(&tx, &checksum)?;
            set_inode_checksum(&tx, checksum_pk, fid)?;
            update_inode_clean(&tx, fid)?;
            tx.commit()?;
            Ok(())
        }).await.unwrap();

        let meta3 = meta.clone();
        db.update_node_during_fs_walk(meta3, "/test/file.txt".to_string()).await.unwrap();

        let (hash_status, hash_count) = db.access_concurrent(|conn| -> anyhow::Result<(i64, i64)> {
            let tx = conn.unchecked_transaction()?;
            let status: i64 = tx.query_row(
                "SELECT hash_data_dirty FROM inode WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM file_hashes WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            Ok((status, count))
        }).await.unwrap();

        assert_eq!(hash_status, 0);
        assert_eq!(hash_count, 1);
    }

    #[tokio::test]
    async fn test_update_node_during_fs_walk_creates_path_relationship() {
        let db = setup_test_db().await;
        let meta = mock_file(1, 1024);

        db.update_node_during_fs_walk(meta, "/test/file.txt".to_string()).await.unwrap();

        let (path_count, rel_count) = db.access_concurrent(|conn| -> anyhow::Result<(i64, i64)> {
            let tx = conn.unchecked_transaction()?;
            let paths: i64 = tx.query_row(
                "SELECT COUNT(*) FROM path WHERE path = '/test/file.txt'",
                (),
                |row| row.get(0)
            )?;
            let rels: i64 = tx.query_row(
                "SELECT COUNT(*) FROM path_inode_relationship WHERE ino = 1 AND dev = 100",
                (),
                |row| row.get(0)
            )?;
            Ok((paths, rels))
        }).await.unwrap();

        assert_eq!(path_count, 1);
        assert_eq!(rel_count, 1);
    }
}
