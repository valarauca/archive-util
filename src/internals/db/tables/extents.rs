use std::{
	os::unix::fs::MetadataExt,
};

use smallvec::{SmallVec};
use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    params, OptionalExtension, Transaction,
};
use crate::internals::{
    digest::{ChecksumData,ChecksumHasher,ChecksumName,GetChecksum},
    time::{TimeStamp,MetadataExt},
    fs::native_wrappers::{Extent,ExtentFlagsTrait,FileInfo},
    db::tables::{
        inode::{Ino},
        dev::{Dev},
        checksum::{ChecksumPK,upsert_checksum},
    },
};

/// Physical byte offset into where an extent starts.
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ExtentStart(u64);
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
    pub fn dev(&self) -> Dev { self.dev }
    pub fn start(&self) -> ExtentStart { self.start }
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
    fid: &Fid,
    extent: &Extent,
    checksums: &[ChecksumData],
) -> rusqlite::Result<ExtentPK> {
   
    // upsert checksums
    let ids = checksums.iter()
        .map(|data| upsert_checksum(t, data))
        .collect::<SmallVec<[ChecksumPK;1]>>()?;

    let logical_length = extent.size as i64;
    let logical_start = extent.range.start as i64;
    let logical_end = extent.range.end as i64;
    let physical_start = extent.physical_start as i64;
    let is_compressed = extent.encoded() && !extent.encrypted();
    let is_aligned = !extent.not_aligned();
    let is_shared = extent.merged();
    let is_last = extent.last();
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
    
}


pub fn merge_candidates(
    t: &Transaction,
    extent: &ExtentPK,
    name: ChecksumName,
) -> rusqlite::Result<Option<SmallVec<[String;1]>>> {
}

