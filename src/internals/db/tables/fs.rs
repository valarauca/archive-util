use std::{
	os::unix::fs::MetadataExt,
};
use rusqlite::{
	Transaction,
	Result,
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    OptionalExtension,
};

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Eq, Ord, Hash)]
pub enum FSMagic {
    Btrfs,
    Cifs,
    Exfat,
    Ext4,
    Hfs,
    Jfs,
    Nfs,
    Ntfs,
    Overlay,
    Proc,
    Ramfs,
    Smb,
    Smb2,
    Sysfs,
    Tmpfs,
    Xfs,
    Zfs,
    Unknown(i64),
}

impl From<i64> for FSMagic {
    fn from(x: i64) -> Self {
        match x {
            0x9123_683e => Self::Btrfs,
            0xff53_4d42 => Self::Cifs,
            0x2011_bab0 => Self::Exfat,
            0xef53 => Self::Ext4,
            0x4244 => Self::Hfs,
            0x3153_464a => Self::Jfs,
            0x6969 => Self::Nfs,
            0x5346_544e => Self::Ntfs,
            0x794c_7630 => Self::Overlay,
            0x9fa0 => Self::Proc,
            0x8584_58f6 => Self::Ramfs,
            0x517b => Self::Smb,
            0xfe53_4d42 => Self::Smb2,
            0x6265_6572 => Self::Sysfs,
            0x0102_1994 => Self::Tmpfs,
            0x5846_5342 => Self::Xfs,
            0x2fc1_2fc1 => Self::Zfs,
            other => Self::Unknown(other),
        }
    }
}

impl From<FSMagic> for i64 {
    fn from(fs: FSMagic) -> Self {
        match fs {
            FSMagic::Btrfs => 0x9123_683e,
            FSMagic::Cifs => 0xff53_4d42,
            FSMagic::Exfat => 0x2011_bab0,
            FSMagic::Ext4 => 0xef53,
            FSMagic::Hfs => 0x4244,
            FSMagic::Jfs => 0x3153_464a,
            FSMagic::Nfs => 0x6969,
            FSMagic::Ntfs => 0x5346_544e,
            FSMagic::Overlay => 0x794c_7630,
            FSMagic::Proc => 0x9fa0,
            FSMagic::Ramfs => 0x8584_58f6,
            FSMagic::Smb => 0x517b,
            FSMagic::Smb2 => 0xfe53_4d42,
            FSMagic::Sysfs => 0x6265_6572,
            FSMagic::Tmpfs => 0x0102_1994,
            FSMagic::Xfs => 0x5846_5342,
            FSMagic::Zfs => 0x2fc1_2fc1,
            FSMagic::Unknown(raw) => raw,
        }
    }
}

impl ToSql for FSMagic {
	fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
		let value: i64 = (*self).into();
		Ok(ToSqlOutput::from(value))
	}
}

/// Dev is a primary key into the `fs` table
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct Dev(pub u64);
impl Dev {
	pub fn new<M: MetadataExt>(metadata: &M) -> Self {
		Self(metadata.dev())
	}
}
impl ToSql for Dev {
	fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
		Ok(ToSqlOutput::from(self.0 as i64))
	}
}
impl FromSql for Dev {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(|x| Dev( x as u64))
    }
}

/// StatFS is a semi-normalized field of the `statfs64` structure on modern linux
///
/// This version is normalized to work with the db table
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[cfg(target_pointer_width = "64")]
pub struct StatFS {
    pub dev: Dev,
    pub magic: FSMagic,
	pub block_size: isize,
	pub blocks_used: isize,
	pub blocks_free: isize,
	pub inodes_used: isize,
	pub inodes_free: isize,
	pub flags: isize,
	pub supports_reflink: bool,
	pub supports_fieclone: bool,
}
impl StatFS {
	/// Construct an internal statsfs structure.
    #[cfg(target_pointer_width = "64")]
	pub fn new<M: MetadataExt>(metadata: &M, stats: &libc::statfs64, reflink: bool, fieclone: bool) -> Self {
		Self {
			dev: Dev::new(metadata),
			magic: FSMagic::from(stats.f_type),
			block_size: stats.f_bsize as isize,
			blocks_free: stats.f_bfree as isize,
			blocks_used: stats.f_blocks as isize,
			inodes_used: stats.f_files as isize,
			inodes_free: stats.f_ffree as isize,
			flags: stats.f_flags as isize,
			supports_reflink: reflink,
			supports_fieclone: fieclone,
		}
	}
}


pub fn fs_exists<M: MetadataExt>(t: &Transaction, metadata: &M) -> Result<bool> {
    let dev = Dev::new(metadata);
    t.query_row("select exists(select 1 from fs where dev = ?1)", (dev,), |r| Ok(r.get::<_,bool>(0)?))
}

/// Check if a file system supports reflink
pub fn supports_reflink(t: &Transaction, dev: &Dev) -> Result<Option<bool>> {
    t.query_row("select supports_reflink from fs where dev = ?1",(dev,),|r| Ok(r.get::<_,bool>(0)?)).optional()
}

/// Check if a file system support fieclone (extent deduplication)
pub fn supports_fieclone(t: &Transaction, dev: &Dev) -> Result<Option<bool>> {
    t.query_row("select supports_fieclone from fs where dev = ?1",(dev,),|r| Ok(r.get::<_,bool>(0)?)).optional()
}

/// Update the FS signified by `dev`.
pub fn insert_or_update_fs(t: &Transaction, statfs: &StatFS) -> Result<()> {
	t.execute(
		"insert into fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags)
		 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
		 on conflict(dev) do update set
		   magic = excluded.magic,
		   block_size = excluded.block_size,
		   blocks_used = excluded.blocks_used,
		   blocks_free = excluded.blocks_free,
		   blocks_total = excluded.blocks_total,
		   inodes_used = excluded.inodes_used,
		   inodes_free = excluded.inodes_free,
		   supports_reflink = excluded.supports_reflink,
		   supports_fieclone = excluded.supports_fieclone,
		   flags = excluded.flags",
           (
			&statfs.dev,
			&statfs.magic,
			&statfs.block_size,
			0isize,
			&statfs.blocks_free,
			&statfs.blocks_used,
			&statfs.inodes_used,
			&statfs.inodes_free,
			&statfs.supports_reflink,
			&statfs.supports_fieclone,
			&statfs.flags,
           )
	)?;
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use rusqlite::{Connection,params};

	fn setup_db() -> Connection {
		let conn = Connection::open_in_memory().unwrap();
		conn.execute_batch(include_str!("../schema.sql")).unwrap();
		conn
	}

	#[test]
	fn test_insert_fs() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs = StatFS {
			dev: Dev(123),
			magic: FSMagic::Ext4,
			block_size: 4096,
			blocks_used: 1000,
			blocks_free: 500,
			inodes_used: 100,
			inodes_free: 50,
			flags: 0,
			supports_reflink: true,
			supports_fieclone: false,
		};

		insert_or_update_fs(&tx, &statfs).unwrap();

		let count: i64 = tx.query_row(
			"select count(*) from fs where dev = ?1",
			params![&statfs.dev],
			|row| row.get(0),
		).unwrap();

		assert_eq!(count, 1);
	}

	#[test]
	fn test_update_fs() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs1 = StatFS {
			dev: Dev(123),
			magic: FSMagic::Ext4,
			block_size: 4096,
			blocks_used: 1000,
			blocks_free: 500,
			inodes_used: 100,
			inodes_free: 50,
			flags: 0,
			supports_reflink: true,
			supports_fieclone: false,
		};

		insert_or_update_fs(&tx, &statfs1).unwrap();

		let statfs2 = StatFS {
			dev: Dev(123),
			magic: FSMagic::Ext4,
			block_size: 4096,
			blocks_used: 2000,
			blocks_free: 1500,
			inodes_used: 200,
			inodes_free: 150,
			flags: 1,
			supports_reflink: false,
			supports_fieclone: true,
		};

		insert_or_update_fs(&tx, &statfs2).unwrap();

		let count: i64 = tx.query_row(
			"select count(*) from fs where dev = ?1",
			params![&statfs2.dev],
			|row| row.get(0),
		).unwrap();

		assert_eq!(count, 1);

		let blocks_total: i64 = tx.query_row(
			"select blocks_total from fs where dev = ?1",
			params![&statfs2.dev],
			|row| row.get(0),
		).unwrap();

		assert_eq!(blocks_total, 2000);
	}

	#[test]
	fn test_different_devs() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs1 = StatFS {
			dev: Dev(123),
			magic: FSMagic::Ext4,
			block_size: 4096,
			blocks_used: 1000,
			blocks_free: 500,
			inodes_used: 100,
			inodes_free: 50,
			flags: 0,
			supports_reflink: true,
			supports_fieclone: false,
		};

		let statfs2 = StatFS {
			dev: Dev(456),
			magic: FSMagic::Xfs,
			block_size: 4096,
			blocks_used: 2000,
			blocks_free: 1000,
			inodes_used: 200,
			inodes_free: 100,
			flags: 0,
			supports_reflink: false,
			supports_fieclone: true,
		};

		insert_or_update_fs(&tx, &statfs1).unwrap();
		insert_or_update_fs(&tx, &statfs2).unwrap();

		let count: i64 = tx.query_row(
			"select count(*) from fs",
			params![],
			|row| row.get(0),
		).unwrap();

		assert_eq!(count, 2);
	}

	#[test]
	fn test_supports_reflink() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs = StatFS {
			dev: Dev(123),
			magic: FSMagic::Btrfs,
			block_size: 4096,
			blocks_used: 1000,
			blocks_free: 500,
			inodes_used: 100,
			inodes_free: 50,
			flags: 0,
			supports_reflink: true,
			supports_fieclone: false,
		};

		insert_or_update_fs(&tx, &statfs).unwrap();

		let result = supports_reflink(&tx, &statfs.dev).unwrap();
		assert_eq!(result, Some(true));
	}

	#[test]
	fn test_supports_fieclone() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs = StatFS {
			dev: Dev(123),
			magic: FSMagic::Xfs,
			block_size: 4096,
			blocks_used: 1000,
			blocks_free: 500,
			inodes_used: 100,
			inodes_free: 50,
			flags: 0,
			supports_reflink: false,
			supports_fieclone: true,
		};

		insert_or_update_fs(&tx, &statfs).unwrap();

		let result = supports_fieclone(&tx, &statfs.dev).unwrap();
		assert_eq!(result, Some(true));
	}

	#[test]
	fn test_nonexistent_fs() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let dev = Dev(999);
		let reflink = supports_reflink(&tx, &dev).unwrap();
		let fieclone = supports_fieclone(&tx, &dev).unwrap();

		assert_eq!(reflink, None);
		assert_eq!(fieclone, None);
	}

	#[test]
	fn test_fs_cascade_delete_inodes() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs = StatFS {
			dev: Dev(123),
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

		insert_or_update_fs(&tx, &statfs).unwrap();

		tx.execute(
			"INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, ?1, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
			(&statfs.dev,),
		).unwrap();

		tx.execute(
			"INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (2, ?1, 1, 1000, 1000, 2048, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
			(&statfs.dev,),
		).unwrap();

		tx.execute("DELETE FROM fs WHERE dev = ?1", (&statfs.dev,)).unwrap();

		let inode_count: i64 = tx.query_row(
			"SELECT COUNT(*) FROM inode WHERE dev = ?1",
			(&statfs.dev,),
			|row| row.get(0),
		).unwrap();
		assert_eq!(inode_count, 0);
	}

	#[test]
	fn test_multiple_fs_types() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let fs_types = vec![
			(Dev(1), FSMagic::Ext4, false, false),
			(Dev(2), FSMagic::Btrfs, true, true),
			(Dev(3), FSMagic::Xfs, false, true),
			(Dev(4), FSMagic::Zfs, true, false),
		];

		for (dev, magic, reflink, fieclone) in &fs_types {
			let statfs = StatFS {
				dev: *dev,
				magic: *magic,
				block_size: 4096,
				blocks_used: 1000,
				blocks_free: 500,
				inodes_used: 100,
				inodes_free: 50,
				flags: 0,
				supports_reflink: *reflink,
				supports_fieclone: *fieclone,
			};
			insert_or_update_fs(&tx, &statfs).unwrap();
		}

		for (dev, _, reflink, fieclone) in &fs_types {
			let got_reflink = supports_reflink(&tx, dev).unwrap();
			let got_fieclone = supports_fieclone(&tx, dev).unwrap();

			assert_eq!(got_reflink, Some(*reflink));
			assert_eq!(got_fieclone, Some(*fieclone));
		}
	}

	#[test]
	fn test_fs_magic_types() {
		assert_eq!(i64::from(FSMagic::Btrfs), 0x9123_683e);
		assert_eq!(i64::from(FSMagic::Ext4), 0xef53);
		assert_eq!(i64::from(FSMagic::Xfs), 0x5846_5342);
		assert_eq!(i64::from(FSMagic::Zfs), 0x2fc1_2fc1);

		assert_eq!(FSMagic::from(0x9123_683e), FSMagic::Btrfs);
		assert_eq!(FSMagic::from(0xef53), FSMagic::Ext4);
		assert_eq!(FSMagic::from(0x5846_5342), FSMagic::Xfs);
		assert_eq!(FSMagic::from(0x2fc1_2fc1), FSMagic::Zfs);

		let unknown = FSMagic::from(0x1234_5678);
		assert_eq!(unknown, FSMagic::Unknown(0x1234_5678));
	}

	#[test]
	fn test_inodes_on_different_filesystems() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let fs1 = StatFS {
			dev: Dev(100),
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

		let fs2 = StatFS {
			dev: Dev(200),
			magic: FSMagic::Btrfs,
			block_size: 4096,
			blocks_used: 2000,
			blocks_free: 1000,
			inodes_used: 200,
			inodes_free: 100,
			flags: 0,
			supports_reflink: true,
			supports_fieclone: true,
		};

		insert_or_update_fs(&tx, &fs1).unwrap();
		insert_or_update_fs(&tx, &fs2).unwrap();

		tx.execute(
			"INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, ?1, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
			(&fs1.dev,),
		).unwrap();

		tx.execute(
			"INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, ?1, 1, 1000, 1000, 2048, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
			(&fs2.dev,),
		).unwrap();

		let count_fs1: i64 = tx.query_row(
			"SELECT COUNT(*) FROM inode WHERE dev = ?1",
			(&fs1.dev,),
			|row| row.get(0),
		).unwrap();

		let count_fs2: i64 = tx.query_row(
			"SELECT COUNT(*) FROM inode WHERE dev = ?1",
			(&fs2.dev,),
			|row| row.get(0),
		).unwrap();

		assert_eq!(count_fs1, 1);
		assert_eq!(count_fs2, 1);

		let total_count: i64 = tx.query_row(
			"SELECT COUNT(*) FROM inode",
			(),
			|row| row.get(0),
		).unwrap();
		assert_eq!(total_count, 2);
	}

	#[test]
	fn test_fs_exists_returns_false_when_not_present() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let meta = MockMetadata {
			ino: 1,
			dev: 999,
			nlink: 1,
			uid: 1000,
			gid: 1000,
			size: 1024,
			mode: libc::S_IFREG | 0o644,
			atime: 1000000000,
			ctime: 1000000000,
			mtime: 1000000000,
		};

		let exists = fs_exists(&tx, &meta).unwrap();
		assert_eq!(exists, false);
	}

	#[test]
	fn test_fs_exists_returns_true_when_present() {
		let conn = setup_db();
		let tx = conn.unchecked_transaction().unwrap();

		let statfs = StatFS {
			dev: Dev(123),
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

		insert_or_update_fs(&tx, &statfs).unwrap();

		let meta = MockMetadata {
			ino: 1,
			dev: 123,
			nlink: 1,
			uid: 1000,
			gid: 1000,
			size: 1024,
			mode: libc::S_IFREG | 0o644,
			atime: 1000000000,
			ctime: 1000000000,
			mtime: 1000000000,
		};

		let exists = fs_exists(&tx, &meta).unwrap();
		assert_eq!(exists, true);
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
}
