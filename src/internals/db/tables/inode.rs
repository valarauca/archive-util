use std::{
	os::unix::fs::MetadataExt,
};
use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    params, OptionalExtension, Transaction, Statement,
};
use super::{fs::{Dev}, checksums::{ChecksumPK,ChecksumData}, path::{PathPK}};
use crate::internals::{
	time::{PackedTime},
	digest::{ChecksumHasher},
};

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct Ino(u64);
impl Ino {
    /// Create a new Ino 
	pub fn new<M: MetadataExt>(metadata: &M) -> Self {
		Self(metadata.dev())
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

/// Prepared statement to upsert an inode
pub struct UpsertInode<'a>(Statement<'a>);
impl<'a> UpsertInode<'a> {
    pub fn new(tx: &'a Transaction) -> rusqlite::Result<UpsertInode<'a>> {
        let statement = tx.prepare(
r#"insert into inode(ino,dev,nlink, uid,gid,size,is_dir,is_file,is_symlink,atime,ctime,mtime,last_updated,hash_data_dirty)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0)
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
WHEN ?14 is 0
    THEN CASE WHEN size <> ?6 or ?12 > mtime or is_dir <> ?7 or is_file <> 8 or ctime <> ?11 THEN 1 ELSE 0
    ELSE 1
returning hash_data_dirty"#)?;
        Ok(UpsertInode(statement))
    }

    /// `clean` should be false at all times unless we're setting hash data
    pub fn exec<M: MetadataExt>(&mut self, metadata: &M, now: i64, clean: bool) -> rusqlite::Result<(Fid,bool)> {
        self.0.clear_bindings();

        let atime = metadata.packed_atime().unwrap();
        let mtime = metadata.packed_mtime().unwrap();
        let ctime = metadata.packed_ctime().unwrap();

        let mode = metadata.mode() & libc::S_IFMT;
        let is_dir = mode & libc::S_IFDIR != 0;
        let is_symlink = mode & libc::S_IFLNK != 0;
        let is_file = (mode & libc::S_IFREG) != 0;
        let params = params![metadata.ino() as i64, metadata.dev() as i64, metadata.nlink() as i64, metadata.uid() as i64, metadata.gid() as i64, metadata.size() as i64, is_dir, is_file, is_symlink, atime as i64, mtime as i64, ctime as i64, now as i64, clean as i64];
        let dirty = self.0.query_one(params, |r| r.get::<_,bool>(0))?;
        Ok((Fid::new(metadata),dirty))
    }
}

/// Prepared statement to link an inode and its checksum
pub struct SetInodeChecksum<'a>(Statement<'a>);
impl<'a> SetInodeChecksum<'a> {

    pub fn new(tx: &'a Transaction) -> rusqlite::Result<Self> {
        Ok(Self(tx.prepare(r#"
insert into file_hashes(checksum_id,dev,ino)
values (?1, ?2, ?3)
on conflict (checksum_id, dev, ino) do update set
checksum_id = ?1,
dev = ?2,
ino = ?3"#)?))
    }

    pub fn exec(&mut self, ppk: ChecksumPK, fid: Fid) -> rusqlite::Result<()> {
        self.0.clear_bindings();
        self.0.execute( (ppk, fid.dev(), fid.ino(), ) )?;
        Ok(())
    }
}

/// Prepared statement to link an Inode and its path
pub struct SetInodePath<'a>(Statement<'a>);
impl<'a> SetInodePath<'a> {

    pub fn new(tx: &'a Transaction) -> rusqlite::Result<Self> {
        Ok(Self(tx.prepare(r#"
insert into path_inode_relationship(path_id, dev, ino)
values (?1, ?2, ?3)
on conflict (path_id, dev, ino) do update set
path_id = ?1,
dev = ?2,
ino = ?3"#)?))
    }

    pub fn exec(&mut self, cpk: PathPK, fid: Fid) -> rusqlite::Result<()> {
        self.0.clear_bindings();
        self.0.execute( (cpk, fid.dev(), fid.ino(), ) )?;
        Ok(())
    }
}

pub struct LookupInodeChecksum<'a>(Statement<'a>);
impl<'a> LookupInodeChecksum<'a> {
    pub fn new(tx: &'a Transaction) -> rusqlite::Result<Self> {
        Ok(Self(tx.prepare(r#"
SELECT c.data, c.kind
FROM file_hashes AS f
JOIN inode AS i
  ON i.dev = f.dev
 AND i.ino = f.ino
JOIN checksum_data AS c
  ON c.id = f.checksum_id
WHERE f.dev = ?1
  AND f.ino = ?2
  AND c.kind = ?3
  AND i.hash_data_dirty = 0"#)?))
    }

	pub fn exec<C: ChecksumHasher>(&mut self, fid: Fid) -> rusqlite::Result<Option<ChecksumData>> {
        self.0.clear_bindings();
        self.0.query_one( (fid.dev(), fid.ino(), C::kind(),), |row| -> rusqlite::Result<ChecksumData> {
            ChecksumData::try_from(row)
        }).optional()
	}
}
