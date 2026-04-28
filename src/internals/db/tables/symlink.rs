
use rusqlite::Transaction;

use super::Fid;

/// Upsert a symlink into the symlink_info table
pub fn upsert_symlink(
    tx: &Transaction,
    symlink_ino: Fid,
    target_ino: Option<Fid>,
    is_broken: bool,
    path_data: &str,
) -> rusqlite::Result<()> {
    let target_i = target_ino.map(|f| f.ino());
    let target_d = target_ino.map(|f| f.dev());
    tx.execute(
        include_str!("../queries/upsert_symlink.sql"),
        (
            symlink_ino.ino(),
            symlink_ino.dev(),
            target_i,
            target_d,
            is_broken,
            path_data,
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use crate::internals::db::tables::{
        fs::{Dev, StatFS, FSMagic, insert_or_update_fs},
        inode::{Fid, Ino, upsert_inode},
    };
    use std::os::unix::fs::MetadataExt;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../schema.sql")).unwrap();
        conn
    }

    #[derive(Clone)]
    struct MockMetadata {
        ino: u64,
        dev: u64,
        mode: u32,
    }

    impl MetadataExt for MockMetadata {
        fn dev(&self) -> u64 { self.dev }
        fn ino(&self) -> u64 { self.ino }
        fn mode(&self) -> u32 { self.mode }
        fn nlink(&self) -> u64 { 1 }
        fn uid(&self) -> u32 { 1000 }
        fn gid(&self) -> u32 { 1000 }
        fn rdev(&self) -> u64 { 0 }
        fn size(&self) -> u64 { 0 }
        fn atime(&self) -> i64 { 1000000000 }
        fn atime_nsec(&self) -> i64 { 0 }
        fn mtime(&self) -> i64 { 1000000000 }
        fn mtime_nsec(&self) -> i64 { 0 }
        fn ctime(&self) -> i64 { 1000000000 }
        fn ctime_nsec(&self) -> i64 { 0 }
        fn blksize(&self) -> u64 { 4096 }
        fn blocks(&self) -> u64 { 0 }
    }

    fn insert_test_fs(tx: &Transaction, dev: u64) -> rusqlite::Result<()> {
        let statfs = StatFS {
            dev: Dev(dev),
            magic: FSMagic::Ext4,
            block_size: 4096,
            blocks_used: 1000,
            blocks_free: 500,
            inodes_used: 100,
            inodes_free: 50,
            flags: 0,
            supports_reflink: false,
            supports_fieclone: false,
        };
        insert_or_update_fs(tx, &statfs)
    }

    fn mock_symlink(ino: u64, dev: u64) -> MockMetadata {
        MockMetadata { ino, dev, mode: libc::S_IFLNK | 0o777 }
    }

    fn mock_file(ino: u64, dev: u64) -> MockMetadata {
        MockMetadata { ino, dev, mode: libc::S_IFREG | 0o644 }
    }

    #[test]
    fn test_upsert_symlink_broken() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let link_meta = mock_symlink(1, 100);
        let (link_fid, _) = upsert_inode(&tx, &link_meta).unwrap();

        upsert_symlink(&tx, link_fid, None, true, "/nonexistent/target").unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM symlink_info WHERE own_ino = ?1 AND own_dev = ?2",
            (link_fid.ino(), link_fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_upsert_symlink_with_target() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let link_meta = mock_symlink(1, 100);
        let file_meta = mock_file(2, 100);
        let (link_fid, _) = upsert_inode(&tx, &link_meta).unwrap();
        let (file_fid, _) = upsert_inode(&tx, &file_meta).unwrap();

        upsert_symlink(&tx, link_fid, Some(file_fid), false, "/some/target").unwrap();

        let (is_broken, target_ino): (bool, Option<i64>) = tx.query_row(
            "SELECT is_broken, target_ino FROM symlink_info WHERE own_ino = ?1 AND own_dev = ?2",
            (link_fid.ino(), link_fid.dev()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert!(!is_broken);
        assert_eq!(target_ino, Some(2));
    }

    #[test]
    fn test_upsert_symlink_updates_on_conflict() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let link_meta = mock_symlink(1, 100);
        let file_meta = mock_file(2, 100);
        let (link_fid, _) = upsert_inode(&tx, &link_meta).unwrap();
        let (file_fid, _) = upsert_inode(&tx, &file_meta).unwrap();

        upsert_symlink(&tx, link_fid, None, true, "/old/path").unwrap();
        upsert_symlink(&tx, link_fid, Some(file_fid), false, "/new/path").unwrap();

        let (is_broken, path): (bool, String) = tx.query_row(
            "SELECT is_broken, path_data FROM symlink_info WHERE own_ino = ?1 AND own_dev = ?2",
            (link_fid.ino(), link_fid.dev()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert!(!is_broken);
        assert_eq!(path, "/new/path");

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM symlink_info",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }
}
