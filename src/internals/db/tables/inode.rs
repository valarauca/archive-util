use std::{
	os::unix::fs::MetadataExt,
};
use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    params, OptionalExtension, Transaction,
};
use crate::internals::{
	time::{PackedTime,TimeStamp},
	digest::{ChecksumData,ChecksumName},
    db::tables::{
        Dev, ChecksumPK, HashDataStatus, upsert_checksum, PathPK,
    },
};

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct Ino(u64);
impl Ino {
    /// Create a new Ino
	pub fn new<M: MetadataExt>(metadata: &M) -> Self {
		Self(metadata.ino())
	}
    pub fn into_fid(&self, dev: Dev) -> Fid {
        let ino = *self;
        Fid { ino, dev }
    }
}
impl ToSql for Ino {
	fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
		Ok(ToSqlOutput::from(self.0 as i64))
	}
}
impl FromSql for Ino {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(|x| Ino(x as u64))
    }
}

/// File Identifier
///
/// Encapsulates a pair of inode & dev id. Which should uniquely
/// identify a file system item on linux.
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct Fid {
    ino: Ino,
    dev: Dev,
}
impl Fid {
	pub fn new<M: MetadataExt>(metadata: &M) -> Self {
		Self {
            ino: Ino(metadata.ino()),
            dev: Dev::new(metadata),
        }
	}
    pub fn ino(&self) -> Ino { self.ino }
    pub fn dev(&self) -> Dev { self.dev }
}

/// Upsert an inode into the database and return its hash data status
///
/// This function intelligently determines the hash data status:
/// - If existing status is Dirty or NotPresent, preserve it
/// - If existing status is Clean, check if metadata changed
///   - If unchanged, keep Clean
///   - If changed, verify hashes exist and mark appropriately
/// - New inserts default to NotPresent (2)
pub fn upsert_inode<M: MetadataExt>(tx: &Transaction, metadata: &M, now: TimeStamp) -> rusqlite::Result<(Fid, HashDataStatus)> {
    let atime = metadata.packed_atime().unwrap();
    let mtime = metadata.packed_mtime().unwrap();
    let ctime = metadata.packed_ctime().unwrap();

    let mode = metadata.mode() & libc::S_IFMT;
    let is_dir = mode & libc::S_IFDIR != 0;
    let is_symlink = mode & libc::S_IFLNK != 0;
    let is_file = (mode & libc::S_IFREG) != 0;

    let status = tx.query_row(
r#"insert into inode(ino,dev,nlink,uid,gid,size,is_dir,is_file,is_symlink,atime,ctime,mtime,last_updated,hash_data_dirty)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 2)
on conflict (ino,dev) do update set
  nlink = ?3,
  uid = ?4,
  gid = ?5,
  size = ?6,
  is_dir = ?7,
  is_file = ?8,
  is_symlink = ?9,
  atime = ?10,
  ctime = ?11,
  mtime = ?12,
  last_updated = ?13,
  hash_data_dirty = CASE
    WHEN hash_data_dirty = 1 OR hash_data_dirty = 2 THEN
      hash_data_dirty
    ELSE
      CASE
        WHEN size = ?6 AND mtime = ?12 AND ctime = ?11 AND is_file = ?8 AND is_dir = ?7 THEN
          hash_data_dirty
        ELSE
          CASE
            WHEN EXISTS (
              SELECT 1 FROM extent_relationship
              WHERE extent_relationship.ino = ?1 AND extent_relationship.dev = ?2
              LIMIT 1
            ) OR EXISTS (
              SELECT 1 FROM file_hashes
              WHERE file_hashes.ino = ?1 AND file_hashes.dev = ?2
              LIMIT 1
            ) THEN 1
            ELSE 2
          END
      END
  END
returning hash_data_dirty"#,
        params![
            metadata.ino() as i64,
            metadata.dev() as i64,
            metadata.nlink() as i64,
            metadata.uid() as i64,
            metadata.gid() as i64,
            metadata.size() as i64,
            is_dir,
            is_file,
            is_symlink,
            atime,
            mtime,
            ctime,
            now,
        ],
        |r| r.get::<_,HashDataStatus>(0)
    )?;
    Ok((Fid::new(metadata), status))
}

/// Update an inode's hash data status after checksums have been computed
///
/// This function checks if hash data exists and sets the status accordingly:
/// - If hashes exist in file_hashes or extent_relationship, marks Clean (0)
/// - If no hashes exist, marks NotPresent (2)
pub fn update_inode_clean(tx: &Transaction, fid: Fid, now: TimeStamp) -> rusqlite::Result<()> {
    tx.execute(
r#"UPDATE inode
SET last_updated = ?3,
    hash_data_dirty = CASE
      WHEN EXISTS (
        SELECT 1 FROM extent_relationship
        WHERE extent_relationship.ino = ?1 AND extent_relationship.dev = ?2
        LIMIT 1
      ) OR EXISTS (
        SELECT 1 FROM file_hashes
        WHERE file_hashes.ino = ?1 AND file_hashes.dev = ?2
        LIMIT 1
      ) THEN 0
      ELSE 2
    END
WHERE ino = ?1 AND dev = ?2"#,
        params![fid.ino(), fid.dev(), now]
    )?;
    Ok(())
}

/// Checkes if `mtime` as an argument is newer then the copy that is stored.
///
pub fn is_inode_stale(tx: &Transaction, fid: Fid, mtime: TimeStamp) -> rusqlite::Result<Option<bool>> {
    tx.query_row(
r#"SELECT mtime FROM inode WHERE ino = ?1 AND dev = ?2"#,
        (fid.ino(), fid.dev()),
        |row| {
            let stored_mtime = row.get::<_,TimeStamp>(0)?;
            Ok(stored_mtime < mtime)
        }
    ).optional()
}

pub fn set_multiple_inode_checksum(tx: &Transaction, fid: Fid, checksums: &[ChecksumData]) -> rusqlite::Result<()> {
    if checksums.is_empty() {
        return Ok(());
    }
    for checksum in checksums {
        let pk = upsert_checksum(tx, checksum)?;
        set_inode_checksum(tx, pk, fid)?;
    }
    Ok(())
}

/// Return inode checksum if it exists
pub fn get_inode_checksum(tx: &Transaction, fid: Fid,kind: ChecksumName) -> rusqlite::Result<Option<ChecksumData>> {
    tx.query_row(
r#"SELECT c.data, c.kind
FROM file_hashes AS f
JOIN checksum_data AS c ON c.id = f.checksum_id
WHERE f.dev = ?1
  AND f.ino = ?2
  AND c.kind = ?3"#,
        (fid.dev(), fid.ino(), kind as i64),
        |row| {
            let name = row.get::<_,ChecksumName>(1)?;
            name.make_data(0, row)
        }
    ).optional()
}

/// Link an inode and its checksum
pub fn set_inode_checksum(tx: &Transaction, ppk: ChecksumPK, fid: Fid) -> rusqlite::Result<()> {
    tx.execute(
r#"insert into file_hashes(checksum_id,dev,ino)
values (?1, ?2, ?3)
on conflict (checksum_id, dev, ino) do update set
checksum_id = ?1,
dev = ?2,
ino = ?3"#,
        (ppk, fid.dev(), fid.ino())
    )?;
    Ok(())
}

/// Link an Inode and its path
pub fn set_inode_path(tx: &Transaction, cpk: PathPK, fid: Fid) -> rusqlite::Result<()> {
    tx.execute(
r#"insert into path_inode_relationship(path_id, dev, ino)
values (?1, ?2, ?3)
on conflict (path_id, dev, ino) do update set
path_id = ?1,
dev = ?2,
ino = ?3"#,
        (cpk, fid.dev(), fid.ino())
    )?;
    Ok(())
}

/// Lookup a clean inode's checksum by file ID and checksum type
pub fn lookup_inode_checksum(tx: &Transaction, fid: Fid, name: ChecksumName) -> rusqlite::Result<Option<ChecksumData>> {
    tx.query_row(
r#"SELECT c.data AS checksum_data, c.kind AS checksum_kind
FROM file_hashes AS f
JOIN inode AS i
  ON i.dev = f.dev
 AND i.ino = f.ino
JOIN checksum_data AS c
  ON c.id = f.checksum_id
WHERE f.dev = ?1
  AND f.ino = ?2
  AND c.kind = ?3
  AND i.hash_data_dirty = 0"#,
        (fid.dev(), fid.ino(), name as i64),
        |row| -> rusqlite::Result<ChecksumData> {
            let name = row.get::<_,ChecksumName>(1)?;
            name.make_data(0, row)
        }
    ).optional()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internals::{
        db::tables::{
            fs::{Dev, StatFS, FSMagic, insert_or_update_fs},
            checksums::{upsert_checksum},
            path::{upsert_path, clean_paths},
        },
        digest::{ChecksumName,ChecksumData},
        time::{now, datetime_to_packed},
    };
    use rusqlite::Connection;
    use std::fs::Metadata;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../schema.sql")).unwrap();
        conn
    }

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

    fn mock_file(ino: u64, dev: u64, size: u64) -> MockMetadata {
        MockMetadata {
            ino,
            dev,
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

    fn mock_dir(ino: u64, dev: u64) -> MockMetadata {
        MockMetadata {
            ino,
            dev,
            nlink: 2,
            uid: 1000,
            gid: 1000,
            size: 4096,
            mode: libc::S_IFDIR | 0o755,
            atime: 1000000000,
            ctime: 1000000000,
            mtime: 1000000000,
        }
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

    #[test]
    fn test_upsert_inode_basic() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, status) = upsert_inode(&tx, &meta, now).unwrap();

        assert_eq!(fid.ino().0, 1);
        assert_eq!(fid.dev().0, 100);
        assert_eq!(status, HashDataStatus::NotPresent);
    }

    #[test]
    fn test_upsert_inode_detects_changes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 1024);
        let now = now();
        let (_, status1) = upsert_inode(&tx, &meta1, now).unwrap();
        assert_eq!(status1, HashDataStatus::NotPresent);

        let meta2 = mock_file(1, 100, 2048);
        let later = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let (_, status2) = upsert_inode(&tx, &meta2, later).unwrap();
        assert_eq!(status2, HashDataStatus::NotPresent);
    }

    #[test]
    fn test_inode_with_path() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let path_pk = upsert_path(&tx, "/home/test/file.txt").unwrap();
        set_inode_path(&tx, path_pk, fid).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path_inode_relationship WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_hardlinks_multiple_paths_same_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let mut meta = mock_file(1, 100, 1024);
        meta.nlink = 2;
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let path1_pk = upsert_path(&tx, "/home/test/file1.txt").unwrap();
        let path2_pk = upsert_path(&tx, "/home/test/file2.txt").unwrap();

        set_inode_path(&tx, path1_pk, fid).unwrap();
        set_inode_path(&tx, path2_pk, fid).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path_inode_relationship WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn test_inode_with_checksum() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_lookup_checksum_with_clean_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let result = lookup_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), checksum);
    }

    #[test]
    fn test_lookup_checksum_with_dirty_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        let result = lookup_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_path_cleanup_removes_orphaned_paths() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let path1_pk = upsert_path(&tx, "/home/test/file1.txt").unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        set_inode_path(&tx, path1_pk, fid).unwrap();

        clean_paths(&tx).unwrap();

        let count1: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path WHERE path = '/home/test/file1.txt'",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count1, 1);

        let count2: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path WHERE path = '/home/test/file2.txt'",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count2, 0);
    }

    #[test]
    fn test_foreign_key_cascade_delete_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let path_pk = upsert_path(&tx, "/home/test/file.txt").unwrap();
        set_inode_path(&tx, path_pk, fid).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        tx.execute("DELETE FROM inode WHERE ino = ?1 AND dev = ?2", (fid.ino(), fid.dev())).unwrap();

        let path_rel_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path_inode_relationship WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(path_rel_count, 0);

        let hash_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(hash_count, 0);
    }

    #[test]
    fn test_multiple_checksums_per_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let blake3 = ChecksumData::Blake3([42; 32]);

        let xxhash_pk = upsert_checksum(&tx, &xxhash).unwrap();
        let blake3_pk = upsert_checksum(&tx, &blake3).unwrap();

        set_inode_checksum(&tx, xxhash_pk, fid).unwrap();
        set_inode_checksum(&tx, blake3_pk, fid).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn test_directories_and_files_different_inodes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let dir_meta = mock_dir(1, 100);
        let file_meta = mock_file(2, 100, 1024);
        let now = now();

        let (dir_fid, _) = upsert_inode(&tx, &dir_meta, now).unwrap();
        let (file_fid, _) = upsert_inode(&tx, &file_meta, now).unwrap();

        let is_dir: bool = tx.query_row(
            "SELECT is_dir FROM inode WHERE ino = ?1 AND dev = ?2",
            (dir_fid.ino(), dir_fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert!(is_dir);

        let is_file: bool = tx.query_row(
            "SELECT is_file FROM inode WHERE ino = ?1 AND dev = ?2",
            (file_fid.ino(), file_fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert!(is_file);
    }

    #[test]
    fn test_hash_status_not_present_when_no_hashes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (_, status) = upsert_inode(&tx, &meta, now).unwrap();

        assert_eq!(status, HashDataStatus::NotPresent);
    }

    #[test]
    fn test_hash_status_dirty_when_metadata_changes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta1, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let mut meta2 = meta1.clone();
        meta2.size = 2048;
        meta2.mtime = 3000000000;
        let later = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let (_, status) = upsert_inode(&tx, &meta2, later).unwrap();

        assert_eq!(status, HashDataStatus::Dirty);
    }

    #[test]
    fn test_hash_status_clean_when_no_changes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let later = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let (_, status) = upsert_inode(&tx, &meta, later).unwrap();

        assert_eq!(status, HashDataStatus::Clean);
    }

    #[test]
    fn test_update_inode_clean_marks_clean_when_hashes_exist() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let status: i64 = tx.query_row(
            "SELECT hash_data_dirty FROM inode WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(status, 0);
    }

    #[test]
    fn test_hash_status_not_present_without_hashes_even_after_changes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 1024);
        let now = now();
        let (_, status1) = upsert_inode(&tx, &meta1, now).unwrap();
        assert_eq!(status1, HashDataStatus::NotPresent);

        let mut meta2 = meta1.clone();
        meta2.size = 2048;
        let later = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let (_, status2) = upsert_inode(&tx, &meta2, later).unwrap();
        assert_eq!(status2, HashDataStatus::NotPresent);
    }

    #[test]
    fn test_update_inode_clean_marks_not_present_when_no_hashes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let status: i64 = tx.query_row(
            "SELECT hash_data_dirty FROM inode WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev()),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(status, 2);
    }

    #[test]
    fn test_hash_status_dirty_preserved_on_subsequent_upserts() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta1, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        let mut meta2 = meta1.clone();
        meta2.size = 2048;
        let later1 = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let (_, status1) = upsert_inode(&tx, &meta2, later1).unwrap();
        assert_eq!(status1, HashDataStatus::Dirty);

        let mut meta3 = meta2.clone();
        meta3.size = 4096;
        let later2 = datetime_to_packed(now.to_chrono().checked_add_signed(chrono::Duration::seconds(2000)).unwrap()).unwrap();
        let (_, status2) = upsert_inode(&tx, &meta3, later2).unwrap();
        assert_eq!(status2, HashDataStatus::Dirty);
    }

    #[test]
    fn test_hash_status_clean_to_not_present_when_hashes_deleted() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &checksum).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        update_inode_clean(&tx, fid, now).unwrap();

        tx.execute(
            "DELETE FROM file_hashes WHERE ino = ?1 AND dev = ?2",
            (fid.ino(), fid.dev())
        ).unwrap();

        let mut meta2 = meta.clone();
        meta2.size = 2048;
        let later = datetime_to_packed(now.to_chrono().checked_add_days(chrono::Days::new(5)).unwrap()).unwrap();
        let (_, status) = upsert_inode(&tx, &meta2, later).unwrap();
        assert_eq!(status, HashDataStatus::NotPresent);
    }

    #[test]
    fn test_ino_new_extracts_correct_inode_number() {
        let meta = mock_file(42, 100, 1024);
        let ino = Ino::new(&meta);
        assert_eq!(ino.0, 42);

        let meta2 = mock_file(999, 200, 2048);
        let ino2 = Ino::new(&meta2);
        assert_eq!(ino2.0, 999);
    }

    #[test]
    fn test_fid_contains_correct_ino_and_dev() {
        let meta = mock_file(42, 100, 1024);
        let fid = Fid::new(&meta);
        assert_eq!(fid.ino().0, 42);
        assert_eq!(fid.dev().0, 100);
    }

    #[test]
    fn test_is_inode_stale_returns_false_when_same_mtime() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let stored_mtime = meta.packed_mtime().unwrap();
        let result = is_inode_stale(&tx, fid, stored_mtime).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), false);
    }

    #[test]
    fn test_is_inode_stale_returns_true_when_newer_mtime() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let stored_mtime = meta.packed_mtime().unwrap();
        let newer_mtime = datetime_to_packed(stored_mtime.to_chrono().checked_add_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let result = is_inode_stale(&tx, fid, newer_mtime).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), true);
    }

    #[test]
    fn test_is_inode_stale_returns_false_when_older_mtime() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let stored_mtime = meta.packed_mtime().unwrap();
        let older_mtime = datetime_to_packed(stored_mtime.to_chrono().checked_sub_signed(chrono::Duration::seconds(1000)).unwrap()).unwrap();
        let result = is_inode_stale(&tx, fid, older_mtime).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), false);
    }

    #[test]
    fn test_is_inode_stale_returns_none_when_inode_not_found() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let fid = Fid { ino: Ino(9999), dev: Dev(100) };
        let now = now();
        let result = is_inode_stale(&tx, fid, now).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_get_inode_checksum_returns_checksum_when_exists() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let expected_xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &expected_xxhash).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        let result = get_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), expected_xxhash);
    }

    #[test]
    fn test_get_inode_checksum_returns_none_when_checksum_not_found() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let result = get_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_get_inode_checksum_returns_correct_type() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let blake3 = ChecksumData::Blake3([42; 32]);

        let xxhash_pk = upsert_checksum(&tx, &xxhash).unwrap();
        let blake3_pk = upsert_checksum(&tx, &blake3).unwrap();

        set_inode_checksum(&tx, xxhash_pk, fid).unwrap();
        set_inode_checksum(&tx, blake3_pk, fid).unwrap();

        let result_xxhash = get_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        let result_blake3 = get_inode_checksum(&tx, fid, ChecksumName::Blake3).unwrap();

        assert!(result_xxhash.is_some());
        assert!(result_blake3.is_some());
        assert_eq!(result_xxhash.unwrap(), xxhash);
        assert_eq!(result_blake3.unwrap(), blake3);
    }

    #[test]
    fn test_get_inode_checksum_works_regardless_of_dirty_status() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 1024);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta, now).unwrap();

        let expected_xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksum_pk = upsert_checksum(&tx, &expected_xxhash).unwrap();
        set_inode_checksum(&tx, checksum_pk, fid).unwrap();

        let result_dirty = get_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result_dirty.is_some());
        assert_eq!(result_dirty.unwrap(), expected_xxhash);

        update_inode_clean(&tx, fid, now).unwrap();

        let result_clean = get_inode_checksum(&tx, fid, ChecksumName::XXHash64).unwrap();
        assert!(result_clean.is_some());
        assert_eq!(result_clean.unwrap(), expected_xxhash);
    }
}
