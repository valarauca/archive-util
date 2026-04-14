use std::{
	os::unix::fs::MetadataExt,
    collections::{HashSet},
};

use smallvec::SmallVec;
use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    params, OptionalExtension, Transaction,
};
use crate::internals::{
    digest::{ChecksumData,ChecksumHasher,ChecksumName,GetChecksum},
    time::{TimeStamp},
    fs::native_wrappers::{
        Extent,ExtentFlagsTrait,ExtentFlags,
        FIEMAP_EXTENT_ENCODED,
        FIEMAP_EXTENT_DATA_ENCRYPTED,
        FIEMAP_EXTENT_MERGED,
    },
    db::tables::{
        inode::{Ino,Fid},
        fs::{Dev},
        checksums::{ChecksumPK,upsert_checksum},
    },
};

/// Physical byte offset into where an extent starts.
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ExtentStart(u64);
impl From<&Extent> for ExtentStart {
    fn from(e: &Extent) -> Self {
        Self(e.physical_start as u64)
    }
}
impl ToSql for ExtentStart {
	fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
		Ok(ToSqlOutput::from(self.0 as i64))
	}
}
impl FromSql for ExtentStart {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(|x| ExtentStart( x as u64))
    }
}

/// Uniquely identifies an extent within the table.
///
/// Combines a file system identifier with an extent start.
/// As every file system (basically) represents 1 physical
/// storage (or a group of physical storage a.l.a. raid)
///
/// This combination is functionally unique.
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ExtentPK {
    dev: Dev,
    start: ExtentStart,
}
impl ExtentPK {
    pub fn new(dev: Dev, start: ExtentStart) -> Self {
        Self { dev, start }
    }
    pub fn dev(&self) -> Dev { self.dev }
    pub fn start(&self) -> ExtentStart { self.start }
}

/// Check if our inode is linked to other inodes
pub fn find_reflink_candidate(tx: &Transaction, fid: &Fid) -> rusqlite::Result<Option<HashSet<String>>> {
	// extremely optimized query
    // effectively asks "are all the extents for `fid` present, continious, and shared.
    // If so, are all these extents present elsewhere?
    const LOOKUP_SHARED: &'static str = r#"
WITH
target_extents AS MATERIALIZED (
    SELECT
        er.extent_start,
        er.logical_start,
        er.logical_end,
        e.is_shared
    FROM extent_relationship er
    JOIN extent e ON e.start = er.extent_start AND e.dev = er.dev
    WHERE er.ino = ?1 AND er.dev = ?2
),

validated AS (
    SELECT
        extent_start,
        logical_start,
        logical_end,
        is_shared,
        LAG(logical_end) OVER (ORDER BY logical_start) AS prev_end
    FROM target_extents
),
validation AS (
    SELECT
        COUNT(*)       AS extent_count,
        MIN(is_shared) AS all_shared,
        SUM(
            CASE WHEN prev_end IS NOT NULL AND logical_start <> prev_end
                 THEN 1 ELSE 0
            END
        ) AS gap_count
    FROM validated
),

target_info AS MATERIALIZED (
    SELECT i.size, v.extent_count, v.all_shared, v.gap_count
    FROM inode i
    CROSS JOIN validation v
    WHERE i.ino = ?1 AND i.dev = ?2
),

matches AS MATERIALIZED (
    SELECT
        er.ino,
        ti.extent_count,
        ti.all_shared,
        ti.gap_count
    FROM target_info ti
    CROSS JOIN target_extents te
    CROSS JOIN extent_relationship er
      ON er.extent_start = te.extent_start AND er.dev = ?2
    JOIN inode i
      ON i.ino = er.ino AND i.dev = ?2
    WHERE er.ino     <> ?1
      AND i.size      = ti.size
      AND ti.extent_count > 0
      AND ti.all_shared   = 1
      AND ti.gap_count    = 0
    GROUP BY er.ino, ti.extent_count, ti.all_shared, ti.gap_count
    HAVING
        COUNT(*) = ti.extent_count
        AND COUNT(*) = (
            SELECT COUNT(*) FROM extent_relationship er2
            WHERE er2.ino = er.ino AND er2.dev = ?2
        )
)
SELECT p.path
FROM matches m
JOIN path_inode_relationship pir
  ON pir.ino = m.ino AND pir.dev = ?2
JOIN path p
  ON p.path_id = pir.path_id;
"#;

    let lambda = |row: &rusqlite::Row<'_>| -> rusqlite::Result<String> {
    	row.get::<usize,String>(0)
    };

	let x = tx.prepare(LOOKUP_SHARED)?
		.query_map((fid.ino(), fid.dev(),), lambda)
        .optional()?
        .into_iter()
        .flat_map(|x| x)
        .map(|row: rusqlite::Result<String>| -> rusqlite::Result<Option<String>> { row.optional() })
        .filter_map(|row: rusqlite::Result<Option<String>>| -> Option<rusqlite::Result<String>> {
            match row {
                Ok(Some(x)) => Some(Ok(x)),
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            }
        })
		.collect::<rusqlite::Result<HashSet<String>>>()?;
    Ok((!x.is_empty()).then(|| x))
}

/// Insert a bunch of extents into a db
pub fn bulk_upsert_extents(tx: &Transaction, fid: &Fid, extents: &[Extent]) -> rusqlite::Result<()> {
    const EXTENT_UPSERT_STATEMENT: &'static str =r#"insert into 
extent(start,dev,logical_length,is_aligned,is_compressed,is_encrypted,is_shared,is_last)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
on conflict (start,dev) do update set
  logical_length = ?3,
  is_aligned = ?4,
  is_compressed = ?5,
  is_encrypted = ?6,
  is_shared = ?7,
  is_last = ?8;
"#;

    const EXTENT_INODE_BRIDGE_STATEMENT: &'static str = r#"
insert into extent_relationship(extent_start,dev,ino,logical_start,logical_end)
values (?1, ?2, ?3, ?4, ?5)
on conflict (extent_start, dev, ino) do update set
  logical_start = ?4,
  logical_end = ?5;
"#;

    let mut extent_upsert_statement = tx.prepare(EXTENT_UPSERT_STATEMENT)?;
    let mut extent_relationship_stmt = tx.prepare(EXTENT_INODE_BRIDGE_STATEMENT)?;

    let mut pks = Vec::with_capacity(extents.len());
    for e in extents {

        let start = ExtentStart::from(e);
        let logical_start = e.file_range.start as i64;
        let logical_end = e.file_range.end as i64;

        extent_upsert_statement.execute(params![
            start,
            fid.dev(),
            e.size as i64,
            !e.not_aligned(),
            e.encoded() && !e.encrypted(),
            e.encrypted(),
            e.merged(),
            e.last(),
        ])?;

        pks.push(ExtentPK { dev: fid.dev(), start: ExtentStart::from(e) });

        extent_relationship_stmt.execute(params![
            start,
            fid.dev(),
            fid.ino(),
            logical_start,
            logical_end,
        ])?;
    }
    Ok(())
}

/// Check if an existent checksum exists for some data
pub fn get_extent_checksum(tx: &Transaction, extent_pk: &ExtentPK, kind: ChecksumName) -> rusqlite::Result<Option<ChecksumData>> {
    tx.query_row(
r#"SELECT c.data, c.kind
FROM extent_hashes AS eh
JOIN checksum_data AS c ON c.id = eh.checksum_id
WHERE eh.extent_start = ?1
  AND eh.dev = ?2
  AND c.kind = ?3"#,
        (extent_pk.start(), extent_pk.dev(), kind as i64),
        |row| {
            let name = row.get::<_,ChecksumName>(1)?;
            name.make_data(0, row)
        }
    ).optional()
}

/// Upsert's a value into the extent table (if it does not already exist)
/// updating the extent's data if it does.
///
/// Will create an entry within extent_relationship for the extent <-> inode
/// relationship if it does not already exist.
///
/// Will upsert checksum data (if the array contains data)
pub fn upsert_extent_info(
    t: &Transaction,
    fid: Fid,
    extent: &Extent,
    checksums: &[ChecksumData],
) -> rusqlite::Result<ExtentPK> {

    let logical_length = extent.size as i64;
    let logical_start = extent.file_range.start as i64;
    let logical_end = extent.file_range.end as i64;
    let physical_start = extent.physical_start as i64;
    let is_compressed = extent.encoded() && !extent.encrypted();
    let is_encrypted = extent.encrypted();
    let is_aligned = !extent.not_aligned();
    let is_shared = extent.merged();
    let is_last = extent.last();

    t.execute(
r#"insert into extent(start,dev,logical_length,is_aligned,is_compressed,is_encrypted,is_shared,is_last)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
on conflict (start,dev) do update set
  logical_length = ?3,
  is_aligned = ?4,
  is_compressed = ?5,
  is_encrypted = ?6,
  is_shared = ?7,
  is_last = ?8"#,
        params![
            physical_start,
            fid.dev(),
            logical_length,
            is_aligned,
            is_compressed,
            is_encrypted,
            is_shared,
            is_last,
        ]
    )?;

    t.execute(
r#"insert into extent_relationship(extent_start,dev,ino,logical_start,logical_end)
values (?1, ?2, ?3, ?4, ?5)
on conflict (extent_start, dev, ino) do update set
  logical_start = ?4,
  logical_end = ?5"#,
        params![
            physical_start,
            fid.dev(),
            fid.ino(),
            logical_start,
            logical_end,
        ]
    )?;

    if !checksums.is_empty() {
        let mut stmt = t.prepare(
r#"insert into extent_hashes(checksum_id,extent_start,dev)
values (?1, ?2, ?3)
on conflict (checksum_id, extent_start, dev) do update set
  checksum_id = ?1,
  extent_start = ?2,
  dev = ?3"#
        )?;

        for checksum in checksums {
            let checksum_pk = upsert_checksum(t, checksum)?;
            stmt.execute(params![checksum_pk, physical_start, fid.dev()])?;
        }
    }

    Ok(ExtentPK::new(fid.dev(), ExtentStart::from(extent)))
}


/// Returns checksum information for a specific extent.
///
/// Will return all avaliable checksums if `name` is not present
/// will only return the requested checksum if `name` is present.
///
/// If result is `Some` vector contains at least 1 element
pub fn get_extent_hashes(
    t: &Transaction,
    extent: &ExtentPK,
    name: Option<ChecksumName>,
) -> rusqlite::Result<Option<SmallVec<[ChecksumData;1]>>> {

    let query = match name {
        Some(checksum_name) => {
            let mut stmt = t.prepare(
r#"SELECT c.data, c.kind
FROM extent_hashes AS eh
JOIN checksum_data AS c ON c.id = eh.checksum_id
WHERE eh.extent_start = ?1
  AND eh.dev = ?2
  AND c.kind = ?3"#
            )?;

            let results = stmt.query_map(
                params![extent.start(), extent.dev(), checksum_name as i64],
                |row| {
                    let kind = row.get::<_,ChecksumName>(1)?;
                    kind.make_data(0, row)
                }
            )?;

            let mut checksums = SmallVec::new();
            for checksum in results {
                checksums.push(checksum?);
            }
            checksums
        },
        None => {
            let mut stmt = t.prepare(
r#"SELECT c.data, c.kind
FROM extent_hashes AS eh
JOIN checksum_data AS c ON c.id = eh.checksum_id
WHERE eh.extent_start = ?1
  AND eh.dev = ?2"#
            )?;

            let results = stmt.query_map(
                params![extent.start(), extent.dev()],
                |row| {
                    let kind = row.get::<_,ChecksumName>(1)?;
                    kind.make_data(0, row)
                }
            )?;

            let mut checksums = SmallVec::new();
            for checksum in results {
                checksums.push(checksum?);
            }
            checksums
        }
    };

    if query.is_empty() {
        Ok(None)
    } else {
        Ok(Some(query))
    }
}

/// Look up a checksum for a particular extent.
///
/// Return a list of files who have an extent that
/// has an identical checksum value and size.
///
/// Important conditions:
///
/// Multiple inodes may share a single extent, if that
/// condition occurs the oldest created time path will
/// be chosen.
pub fn merge_candidates(
    t: &Transaction,
    extent: &ExtentPK,
    name: ChecksumName,
) -> rusqlite::Result<Option<SmallVec<[String;1]>>> {

    let mut stmt = t.prepare(
r#"WITH matching_checksums AS (
    SELECT DISTINCT c.id, e.logical_length
    FROM checksum_data AS c
    JOIN extent_hashes AS eh ON eh.checksum_id = c.id
    JOIN extent AS e ON e.start = eh.extent_start AND e.dev = eh.dev
    WHERE eh.extent_start = ?1
      AND eh.dev = ?2
      AND c.kind = ?3
),
matching_extents AS (
    SELECT DISTINCT eh.extent_start
    FROM extent_hashes AS eh
    JOIN matching_checksums AS m ON eh.checksum_id = m.id
    JOIN extent AS e ON e.start = eh.extent_start AND e.dev = eh.dev
    WHERE eh.dev = ?2
      AND e.logical_length = m.logical_length
      AND eh.extent_start != ?1
),
matching_inodes AS (
    SELECT i.ino, MIN(i.ctime) as min_ctime
    FROM inode AS i
    JOIN extent_relationship AS er ON er.ino = i.ino AND er.dev = i.dev
    JOIN matching_extents AS m ON er.extent_start = m.extent_start
    WHERE er.dev = ?2
    GROUP BY i.ino
)
SELECT DISTINCT p.path
FROM matching_inodes AS mi
JOIN path_inode_relationship AS pir ON pir.ino = mi.ino AND pir.dev = ?2
JOIN path AS p ON p.path_id = pir.path_id
ORDER BY mi.min_ctime ASC"#
    )?;

    let results = stmt.query_map(
        params![extent.start(), extent.dev(), name as i64],
        |row| row.get::<_,String>(0)
    )?;

    let mut paths = SmallVec::new();
    for path in results {
        paths.push(path?);
    }

    if paths.is_empty() {
        Ok(None)
    } else {
        Ok(Some(paths))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internals::{
        db::tables::{
            fs::{Dev, StatFS, FSMagic, insert_or_update_fs},
            inode::{Fid, upsert_inode},
            path::{upsert_path},
            checksums::{upsert_checksum},
        },
        digest::{ChecksumName,ChecksumData},
        time::{now},
    };
    use rusqlite::Connection;
    use std::ops::Range;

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

    fn mock_extent(physical_start: u64, logical_range: Range<u64>, size: u64) -> Extent {
        Extent {
            physical_start: physical_start as usize,
            file_range: (logical_range.start as usize)..(logical_range.end as usize),
            size: size as usize,
            flags: ExtentFlags::default(),
        }
    }

    #[test]
    fn test_upsert_extent_basic() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(1000, 0..4096, 4096);
        let checksums = vec![ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8])];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        assert_eq!(extent_pk.start().0, 1000);
        assert_eq!(extent_pk.dev().0, 100);
    }

    #[test]
    fn test_upsert_extent_creates_extent_record() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(2000, 0..4096, 4096);

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent WHERE start = 2000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_upsert_extent_creates_relationship() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(3000, 0..4096, 4096);

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_relationship WHERE extent_start = 3000 AND dev = 100 AND ino = 1",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_upsert_extent_with_checksums() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(4000, 0..4096, 4096);
        let checksums = vec![
            ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]),
            ChecksumData::Blake3([42; 32]),
        ];

        upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_hashes WHERE extent_start = 4000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn test_upsert_extent_idempotent() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(5000, 0..4096, 4096);
        let checksums = vec![ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8])];

        let pk1 = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();
        let pk2 = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        assert_eq!(pk1, pk2);

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent WHERE start = 5000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_multiple_inodes_same_extent() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let extent = mock_extent(6000, 0..4096, 4096);

        upsert_extent_info(&tx, fid1, &extent, &[]).unwrap();
        upsert_extent_info(&tx, fid2, &extent, &[]).unwrap();

        let extent_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent WHERE start = 6000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(extent_count, 1);

        let relationship_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_relationship WHERE extent_start = 6000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(relationship_count, 2);
    }

    #[test]
    fn test_get_extent_hashes_specific() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(7000, 0..4096, 4096);
        let expected_xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksums = vec![
            expected_xxhash,
            ChecksumData::Blake3([42; 32]),
        ];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let result = get_extent_hashes(&tx, &extent_pk, Some(ChecksumName::XXHash64)).unwrap();
        assert!(result.is_some());

        let hashes = result.unwrap();
        assert_eq!(hashes.len(), 1);
        assert_eq!(hashes[0], ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]));
    }

    #[test]
    fn test_get_extent_hashes_all() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(8000, 0..4096, 4096);
        let checksums = vec![
            ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]),
            ChecksumData::Blake3([42; 32]),
        ];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let result = get_extent_hashes(&tx, &extent_pk, None).unwrap();
        assert!(result.is_some());

        let hashes = result.unwrap();
        assert_eq!(hashes.len(), 2);
    }

    #[test]
    fn test_get_extent_hashes_none() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let extent_pk = ExtentPK::new(Dev(100), ExtentStart(9999));
        let result = get_extent_hashes(&tx, &extent_pk, None).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_merge_candidates_finds_duplicates() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let path1_pk = upsert_path(&tx, "/test/file1.txt").unwrap();
        let path2_pk = upsert_path(&tx, "/test/file2.txt").unwrap();

        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path1_pk, fid1.ino(), fid1.dev()),
        ).unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path2_pk, fid2.ino(), fid2.dev()),
        ).unwrap();

        let shared_checksum = ChecksumData::XXHash64([0xaa; 8]);
        let checksums = vec![shared_checksum];

        let extent1 = mock_extent(10000, 0..4096, 4096);
        let extent2 = mock_extent(20000, 0..4096, 4096);

        let extent_pk1 = upsert_extent_info(&tx, fid1, &extent1, &checksums).unwrap();
        upsert_extent_info(&tx, fid2, &extent2, &checksums).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk1, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_some());

        let paths = candidates.unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0], "/test/file2.txt");
    }

    #[test]
    fn test_merge_candidates_empty_when_no_matches() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(11000, 0..4096, 4096);
        let checksums = vec![ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8])];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_none());
    }

    #[test]
    fn test_merge_candidates_ignores_different_sizes() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 8192);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let path_pk = upsert_path(&tx, "/test/file2.txt").unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_pk, fid2.ino(), fid2.dev()),
        ).unwrap();

        let shared_checksum = ChecksumData::XXHash64([0xbb; 8]);
        let checksums = vec![shared_checksum];

        let extent1 = mock_extent(12000, 0..4096, 4096);
        let extent2 = mock_extent(13000, 0..8192, 8192);

        let extent_pk1 = upsert_extent_info(&tx, fid1, &extent1, &checksums).unwrap();
        upsert_extent_info(&tx, fid2, &extent2, &checksums).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk1, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_none());
    }

    #[test]
    fn test_extent_cascade_delete_on_inode() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(14000, 0..4096, 4096);

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        tx.execute("DELETE FROM inode WHERE ino = 1 AND dev = 100", ()).unwrap();

        let rel_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_relationship WHERE ino = 1 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(rel_count, 0);

        let extent_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent WHERE start = 14000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(extent_count, 0);
    }

    #[test]
    fn test_extent_not_deleted_when_shared() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let extent = mock_extent(15000, 0..4096, 4096);

        upsert_extent_info(&tx, fid1, &extent, &[]).unwrap();
        upsert_extent_info(&tx, fid2, &extent, &[]).unwrap();

        tx.execute("DELETE FROM inode WHERE ino = 1 AND dev = 100", ()).unwrap();

        let extent_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent WHERE start = 15000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(extent_count, 1);

        let rel_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_relationship WHERE extent_start = 15000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(rel_count, 1);
    }

    #[test]
    fn test_extent_hashes_cascade_delete() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(16000, 0..4096, 4096);
        let checksums = vec![ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8])];

        upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        tx.execute("DELETE FROM extent WHERE start = 16000 AND dev = 100", ()).unwrap();

        let hash_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_hashes WHERE extent_start = 16000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(hash_count, 0);
    }

    #[test]
    fn test_extent_flags_encoded_compressed() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = Extent {
            physical_start: 17000,
            file_range: 0..4096,
            size: 4096,
            flags: FIEMAP_EXTENT_ENCODED.into(),
        };

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        let is_compressed: bool = tx.query_row(
            "SELECT is_compressed FROM extent WHERE start = 17000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_compressed);
    }

    #[test]
    fn test_extent_flags_encrypted() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = Extent {
            physical_start: 18000,
            file_range: 0..4096,
            size: 4096,
            flags: FIEMAP_EXTENT_DATA_ENCRYPTED.into(),
        };

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        let is_encrypted: bool = tx.query_row(
            "SELECT is_encrypted FROM extent WHERE start = 18000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_encrypted);
    }

    #[test]
    fn test_extent_flags_shared() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = Extent {
            physical_start: 19000,
            file_range: 0..4096,
            size: 4096,
            flags: FIEMAP_EXTENT_MERGED.into(),
        };

        upsert_extent_info(&tx, fid, &extent, &[]).unwrap();

        let is_shared: bool = tx.query_row(
            "SELECT is_shared FROM extent WHERE start = 19000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_shared);
    }

    #[test]
    fn test_extent_multiple_files_different_ranges() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 8192);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let extent1 = mock_extent(20000, 0..8192, 8192);
        let extent2 = mock_extent(20000, 4096..8192, 4096);

        upsert_extent_info(&tx, fid1, &extent1, &[]).unwrap();
        upsert_extent_info(&tx, fid2, &extent2, &[]).unwrap();

        let rel1: (i64, i64) = tx.query_row(
            "SELECT logical_start, logical_end FROM extent_relationship WHERE ino = 1 AND dev = 100",
            (),
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(rel1, (0, 8192));

        let rel2: (i64, i64) = tx.query_row(
            "SELECT logical_start, logical_end FROM extent_relationship WHERE ino = 2 AND dev = 100",
            (),
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(rel2, (4096, 8192));
    }

    #[test]
    fn test_upsert_extent_updates_fields() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent_initial = mock_extent(21000, 0..4096, 4096);
        upsert_extent_info(&tx, fid, &extent_initial, &[]).unwrap();

        let is_compressed_initial: bool = tx.query_row(
            "SELECT is_compressed FROM extent WHERE start = 21000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(!is_compressed_initial);

        let extent_updated = Extent {
            physical_start: 21000,
            file_range: 0..4096,
            size: 4096,
            flags: crate::internals::fs::native_wrappers::FIEMAP_EXTENT_ENCODED.into(),
        };
        upsert_extent_info(&tx, fid, &extent_updated, &[]).unwrap();

        let is_compressed_updated: bool = tx.query_row(
            "SELECT is_compressed FROM extent WHERE start = 21000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_compressed_updated);
    }

    #[test]
    fn test_extent_flags_is_aligned() {
        use crate::internals::fs::native_wrappers::FIEMAP_EXTENT_NOT_ALIGNED;

        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent_aligned = mock_extent(22000, 0..4096, 4096);
        upsert_extent_info(&tx, fid, &extent_aligned, &[]).unwrap();

        let is_aligned: bool = tx.query_row(
            "SELECT is_aligned FROM extent WHERE start = 22000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_aligned);

        let extent_not_aligned = Extent {
            physical_start: 23000,
            file_range: 0..4096,
            size: 4096,
            flags: FIEMAP_EXTENT_NOT_ALIGNED.into(),
        };
        upsert_extent_info(&tx, fid, &extent_not_aligned, &[]).unwrap();

        let is_aligned: bool = tx.query_row(
            "SELECT is_aligned FROM extent WHERE start = 23000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(!is_aligned);
    }

    #[test]
    fn test_extent_flags_is_last() {
        use crate::internals::fs::native_wrappers::FIEMAP_EXTENT_LAST;

        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent_not_last = mock_extent(24000, 0..4096, 4096);
        upsert_extent_info(&tx, fid, &extent_not_last, &[]).unwrap();

        let is_last: bool = tx.query_row(
            "SELECT is_last FROM extent WHERE start = 24000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(!is_last);

        let extent_last = Extent {
            physical_start: 25000,
            file_range: 0..4096,
            size: 4096,
            flags: FIEMAP_EXTENT_LAST.into(),
        };
        upsert_extent_info(&tx, fid, &extent_last, &[]).unwrap();

        let is_last: bool = tx.query_row(
            "SELECT is_last FROM extent WHERE start = 25000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert!(is_last);
    }

    #[test]
    fn test_upsert_extent_updates_checksums() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(26000, 0..4096, 4096);
        let initial_checksums = vec![ChecksumData::XXHash64([1; 8])];

        upsert_extent_info(&tx, fid, &extent, &initial_checksums).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_hashes WHERE extent_start = 26000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);

        let new_checksums = vec![
            ChecksumData::XXHash64([2; 8]),
            ChecksumData::Blake3([3; 32]),
        ];
        upsert_extent_info(&tx, fid, &extent, &new_checksums).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM extent_hashes WHERE extent_start = 26000 AND dev = 100",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 3);
    }

    #[test]
    fn test_get_extent_hashes_specific_type_not_found() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(27000, 0..4096, 4096);
        let checksums = vec![ChecksumData::Blake3([1; 32])];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let result = get_extent_hashes(&tx, &extent_pk, Some(ChecksumName::XXHash64)).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_merge_candidates_excludes_self() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let path_pk = upsert_path(&tx, "/test/self.txt").unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_pk, fid.ino(), fid.dev()),
        ).unwrap();

        let extent = mock_extent(28000, 0..4096, 4096);
        let checksum = vec![ChecksumData::XXHash64([0xcc; 8])];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksum).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_none());
    }

    #[test]
    fn test_merge_candidates_orders_by_ctime() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let mut meta_old = mock_file(1, 100, 4096);
        meta_old.ctime = 1000000000;
        let mut meta_new = mock_file(2, 100, 4096);
        meta_new.ctime = 2000000000;
        let mut meta_newer = mock_file(3, 100, 4096);
        meta_newer.ctime = 3000000000;

        let now = now();
        let (fid_old, _) = upsert_inode(&tx, &meta_old).unwrap();
        let (fid_new, _) = upsert_inode(&tx, &meta_new).unwrap();
        let (fid_newer, _) = upsert_inode(&tx, &meta_newer).unwrap();

        let path_old = upsert_path(&tx, "/test/old.txt").unwrap();
        let path_new = upsert_path(&tx, "/test/new.txt").unwrap();
        let path_newer = upsert_path(&tx, "/test/newer.txt").unwrap();

        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_old, fid_old.ino(), fid_old.dev()),
        ).unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_new, fid_new.ino(), fid_new.dev()),
        ).unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_newer, fid_newer.ino(), fid_newer.dev()),
        ).unwrap();

        let shared_checksum = ChecksumData::XXHash64([0xdd; 8]);
        let checksums = vec![shared_checksum];

        let extent_query = mock_extent(29000, 0..4096, 4096);
        let extent_old = mock_extent(30000, 0..4096, 4096);
        let extent_new = mock_extent(31000, 0..4096, 4096);
        let extent_newer = mock_extent(32000, 0..4096, 4096);

        let extent_pk_query = upsert_extent_info(&tx, fid_newer, &extent_query, &checksums).unwrap();
        upsert_extent_info(&tx, fid_new, &extent_new, &checksums).unwrap();
        upsert_extent_info(&tx, fid_old, &extent_old, &checksums).unwrap();
        upsert_extent_info(&tx, fid_newer, &extent_newer, &checksums).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk_query, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_some());

        let paths = candidates.unwrap();
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0], "/test/old.txt");
        assert_eq!(paths[1], "/test/new.txt");
        assert_eq!(paths[2], "/test/newer.txt");
    }

    #[test]
    fn test_merge_candidates_distinct_with_multiple_paths() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let path1a_pk = upsert_path(&tx, "/test/file1a.txt").unwrap();
        let path1b_pk = upsert_path(&tx, "/test/file1b.txt").unwrap();
        let path2_pk = upsert_path(&tx, "/test/file2.txt").unwrap();

        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path1a_pk, fid1.ino(), fid1.dev()),
        ).unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path1b_pk, fid1.ino(), fid1.dev()),
        ).unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path2_pk, fid2.ino(), fid2.dev()),
        ).unwrap();

        let shared_checksum = ChecksumData::XXHash64([0xee; 8]);
        let checksums = vec![shared_checksum];

        let extent1 = mock_extent(33000, 0..4096, 4096);
        let extent2 = mock_extent(34000, 0..4096, 4096);

        let extent_pk2 = upsert_extent_info(&tx, fid2, &extent2, &checksums).unwrap();
        upsert_extent_info(&tx, fid1, &extent1, &checksums).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk2, ChecksumName::XXHash64).unwrap();
        assert!(candidates.is_some());

        let paths = candidates.unwrap();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&"/test/file1a.txt".to_string()));
        assert!(paths.contains(&"/test/file1b.txt".to_string()));
    }

    #[test]
    fn test_merge_candidates_wrong_checksum_type() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta1 = mock_file(1, 100, 4096);
        let meta2 = mock_file(2, 100, 4096);
        let now = now();
        let (fid1, _) = upsert_inode(&tx, &meta1).unwrap();
        let (fid2, _) = upsert_inode(&tx, &meta2).unwrap();

        let path_pk = upsert_path(&tx, "/test/other.txt").unwrap();
        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, ?2, ?3)",
            (path_pk, fid2.ino(), fid2.dev()),
        ).unwrap();

        let extent1 = mock_extent(35000, 0..4096, 4096);
        let extent2 = mock_extent(36000, 0..4096, 4096);

        let checksums_blake = vec![ChecksumData::Blake3([0xff; 32])];
        let checksums_xxhash = vec![ChecksumData::XXHash64([0xff; 8])];

        let extent_pk1 = upsert_extent_info(&tx, fid1, &extent1, &checksums_blake).unwrap();
        upsert_extent_info(&tx, fid2, &extent2, &checksums_xxhash).unwrap();

        let candidates = merge_candidates(&tx, &extent_pk1, ChecksumName::Blake3).unwrap();
        assert!(candidates.is_none());
    }

    #[test]
    fn test_get_extent_checksum_exists() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(37000, 0..4096, 4096);
        let expected_xxhash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let checksums = vec![
            ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]),
            ChecksumData::Blake3([42; 32]),
        ];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let result = get_extent_checksum(&tx, &extent_pk, ChecksumName::XXHash64).unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap(), expected_xxhash);
    }

    #[test]
    fn test_get_extent_checksum_not_found() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let meta = mock_file(1, 100, 4096);
        let now = now();
        let (fid, _) = upsert_inode(&tx, &meta).unwrap();

        let extent = mock_extent(38000, 0..4096, 4096);
        let checksums = vec![ChecksumData::Blake3([42; 32])];

        let extent_pk = upsert_extent_info(&tx, fid, &extent, &checksums).unwrap();

        let result = get_extent_checksum(&tx, &extent_pk, ChecksumName::XXHash64).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_get_extent_checksum_nonexistent_extent() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        insert_test_fs(&tx, 100).unwrap();

        let extent_pk = ExtentPK::new(Dev(100), ExtentStart(99999));
        let result = get_extent_checksum(&tx, &extent_pk, ChecksumName::XXHash64).unwrap();
        assert!(result.is_none());
    }
}
