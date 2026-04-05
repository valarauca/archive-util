use std::{
    io::{self},
    os::fd::{AsRawFd},
    fs::File,
};

use crate::internals::db::tables::fs::{FSMagic,StatFS};

pub fn get_fs_info(file: &File) -> io::Result<StatFS> {
    // SAFETY: just a big bag of integers so zeros are safe & valid
    // see type defination https://docs.rs/libc/latest/libc/struct.statfs64.html
    let mut data: libc::statfs64 = unsafe { std::mem::zeroed::<libc::statfs64>() };

    // SAFETY: ffi calls are inheriantly unsafe
    unsafe {
        if libc::fstatfs64(file.as_raw_fd(), std::ptr::from_mut(&mut data)) == -1 {
            return Err(io::Error::last_os_error());
        }
    }

    let m = file.metadata()?;
    let mut info = StatFS::new(&m, &data, false, false);

    // TODO: if XFS manually test if it was mounted as with reflinking enabled
    let is_btrfs = matches!(info.magic, FSMagic::Btrfs);
    info.supports_reflink = is_btrfs;
    info.supports_fieclone = is_btrfs;

    Ok(info)
}
