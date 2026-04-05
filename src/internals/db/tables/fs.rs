use std::{
	os::unix::fs::MetadataExt,
};

#[derive(Clone, Debug, PartialEq, PartialOrd, Eq, Ord, Hash)]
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

/// Dev is a primary key into the `fs` table
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct Dev(u64);
impl Dev {
	pub fn new<M: MetadataExt>(metadata: &M) -> Self {
		Self(metadata.dev())	
	}
}

/// StatFS is a semi-normalized field of the `statfs64` structure on modern linux
///
/// This version is normalized to work with the db table
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct StatFS {
    pub dev: Dev,
    pub magic: FSMagic,
	pub block_size: u64,
	pub blocks_used: u64,
	pub blocks_free: u64,
	pub inodes_used: u64,
	pub inodes_free: u64,
	pub flags: u64,
	pub supports_reflink: bool,
	pub supports_fieclone: bool,
}
impl StatFS {
	/// Construct an internal statsfs structure.
	pub fn new<M: MetadataExt>(metadata: &M, stats: &libc::statfs64, reflink: bool, fieclone: bool) -> Self {
		Self {
			dev: Dev::new(metadata),
			magic: FSMagic::from(stats.f_type),
			block_size: stats.f_bsize as u64,
			blocks_free: stats.f_bfree as u64,
			blocks_used: stats.f_blocks as u64,
			inodes_used: stats.f_files as u64,
			inodes_free: stats.f_ffree as u64,
			flags: stats.f_flags as u64,
			supports_reflink: reflink,
			supports_fieclone: fieclone,
		}
	}
}

/// Will update an FS
pub fn insert_or_update_fs(t: &mut Transaction, statfs: &StatFS) -> Result<()> {
	const QUERY: &'static str = r#"insert into 
}

