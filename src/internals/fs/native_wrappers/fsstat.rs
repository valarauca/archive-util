use std::{
    io::{self},
    os::fd::{AsRawFd},
};
use super::traits::{PathOrFd,AsPathOrFd};

/// Return the FS type
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FSKind {
    Ext4,
    Btrfs,
    Xfs,
    Jfs,
    Tmpfs,
    Ramfs,
    Nfs,
    Zfs,
    Smb,
    Proc,
    CGroup,
    CGroup2,
    Ntfs,
    Overlayfs,
    Hfs,
    Unknown(i64),
}
impl FSKind {
    pub(crate) fn from_magic(magic: i64) -> Self {
        match magic {
            libc::BTRFS_SUPER_MAGIC => FSKind::Btrfs,
            libc::XFS_SUPER_MAGIC => FSKind::Xfs,
            libc::EXT4_SUPER_MAGIC => FSKind::Ext4,
            libc::TMPFS_MAGIC => FSKind::Tmpfs,
            libc::NFS_SUPER_MAGIC => FSKind::Nfs,
            0x9fa0 => FSKind::Proc,
            0x27e0eb => FSKind::CGroup,
            0x63677270 => FSKind::CGroup2,
            0x5346544e => FSKind::Ntfs,
            0x794c7630 => FSKind::Overlayfs,
            0x4244 => FSKind::Hfs,
            // magic number: IBM JFS
            // see: https://man7.org/linux/man-pages/man2/statfs.2.html
            0x3153464a => FSKind::Jfs,
            // magic number: RAMFS
            // see: https://man7.org/linux/man-pages/man2/statfs.2.html
            0x858458f6 => FSKind::Ramfs,
            // magic number: CIFS
            // SMB/CIFS are the same thing so treat them identically
            0xff534d42 | 0x517b | 0xfe534d42 => FSKind::Smb,
            // zfs magic number (normally out of tree)
            0x2FC12FC1 => FSKind::Zfs,
            x => FSKind::Unknown(x),
        }
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Hash)]
pub struct StatFS {
    pub kind: FSKind,
    pub block_size: usize,
    pub total_blocks: usize,
    pub free_blocks: usize,
    pub avaliable_blocks: usize,
    pub inode_num: usize,
    pub free_inodes: usize,
}

/// Forwards calls to `statfs64` or `fstatfs64` depending on argument type (Path or File)
///
/// Returns as "somehwat" friendlier version of StatFS
pub fn get_fs_stats<'a,H>(handle: H) -> io::Result<StatFS>
where
    H: AsPathOrFd<'a>,
{
    let what = handle.as_repr();
    let data = what.visit(|handle: &PathOrFd| -> io::Result<libc::statfs64> {

        // SAFETY: just a big bag of integers so zeros are safe & valid
        // see type defination https://docs.rs/libc/latest/libc/struct.statfs64.html
        let mut data: libc::statfs64 = unsafe { std::mem::zeroed::<libc::statfs64>() };

        let rc = match handle {
            PathOrFd::Path(cstr) => {
                let cstr = cstr.as_ref();
                // SAFETY: ffi calls are inheriantly unsafe
                unsafe { libc::statfs64(cstr.as_ptr(), std::ptr::from_mut(&mut data)) }
            },
            PathOrFd::Fd(file) => {
                // SAFETY: ffi calls are inheriantly unsafe
                unsafe { libc::fstatfs64(file.as_raw_fd(), std::ptr::from_mut(&mut data)) }
            }
        };
        if rc == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(data)
    })?;
    Ok(StatFS {
        kind: FSKind::from_magic(data.f_type),
        block_size: data.f_bsize as usize,
        total_blocks: data.f_blocks as usize,
        free_blocks: data.f_bfree as usize,
        avaliable_blocks: data.f_bavail as usize,
        inode_num: data.f_files as usize,
        free_inodes: data.f_ffree as usize,
    })
}
