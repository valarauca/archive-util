use std::{
    io::{self},
    os::{
        fd::{AsRawFd},
        unix::fs::{MetadataExt},
    },
    ffi::{CString},
    fs::File,
};

use crate::internals::db::tables::fs::{FSMagic,StatFS};

/// Constructs a meaningful statfs value from internal metadata
pub fn get_fs_info_path<M: MetadataExt>(path: &str, metadata: &M) -> io::Result<StatFS> {
    let path = CString::new(path).unwrap();
    // SAFETY: just a big bag of integers so zeros are safe & valid
    // see type defination https://docs.rs/libc/latest/libc/struct.statfs64.html
    let mut data: libc::statfs64 = unsafe { std::mem::zeroed::<libc::statfs64>() };
    unsafe {
        if libc::statfs64(path.as_ptr(), std::ptr::from_mut(&mut data)) == -1 {
            return Err(io::Error::last_os_error());
        }
    }

    Ok(StatFS::new(metadata, &data))
}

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
    Ok(StatFS::new(&m, &data))
}
