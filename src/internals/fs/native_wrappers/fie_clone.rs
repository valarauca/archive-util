use std::{
    os::fd::{AsRawFd},
    fs::{File},
    io::{self},
    ops::{Range},
};

/// Provides information as to what file and what range is being copied
#[cfg(target_pointer_width = "64")]
pub struct BlockSource<'a> {
    pub src_file: &'a File,
    pub chunk: Range<usize>,
    pub dest_offset: usize,
}

/// Performs a series of `FICLONERANGE`.
///
/// The purpose of this is block level deduplication of a file which
/// share blocked sized segments with another file.
///
/// # Caveats & Restrictions
///
/// 1. The two files a call occurs **must** belong to the same file systems.
/// 2. The `chunk` size must be equal to a file system block (with the exeption of the last file).
/// 3. The chunks may not be compressed or encrypted.
/// 4. This feature only works on BTRFS.
///
/// It is important to note that **none of this is validated** as these
/// restrictions are subject to change in future kernel versions as additional
/// work goes into this interface.
///
/// # Permissions
///
/// The destination file must be open for writing.
/// The source file(s) must be open for reading.
/// 
pub fn clone_ranges(
    dest: &File,
    sources: &[BlockSource<'_>],
) -> io::Result<()> {
    for src in sources {
        let range = libc::file_clone_range {
            src_fd: src.src_file.as_raw_fd() as i64,
            src_offset: src.chunk.start as u64,
            src_length: (src.chunk.end - src.chunk.start) as u64,
            dest_offset: src.dest_offset as u64,
        };
        let rc = unsafe { libc::ioctl(dest.as_raw_fd(), libc::FICLONERANGE, &range) };
        if rc == -1 {
            return Err(std::io::Error::last_os_error());
        }
    }
    // technically each FICLONERANGE op is atomic
    // this is issued as linux handles pending io
    // operations in a weird way
    dest.sync_all()
}

