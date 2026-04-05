use std::{
    fs::{File},
    os::fd::AsRawFd,
    io::{self},
};


/// Uses internal internal `copy_file_range` to completely
/// overwrite `dst` with the contents of `src`.
///
/// This copy is safe to cross file system boundaries and
/// avoids coping file system data into userland, eliminating
/// some bottlenecks.
pub fn copy_file(
    src: &File,
    dst: &File,
    size: usize,
) -> io::Result<()> {
    let rc = unsafe {
        libc::copy_file_range(
            src.as_raw_fd(),
            std::ptr::null_mut(),
            dst.as_raw_fd(),
            std::ptr::null_mut(),
            size,
            0
        )
    };
    if rc == -1 {
        return Err(io::Error::last_os_error());
    }
    // Probably not needed but given how weird
    // linux is about file system data probably
    // for the best
    dst.sync_all()
}
