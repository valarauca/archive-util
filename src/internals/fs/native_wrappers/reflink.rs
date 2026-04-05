use std::{
    os::fd::AsRawFd,
    fs::{File},
    io::{self},
};

/// Creates a new reference link between two files.
///
/// The source file must be open for reading.
///
/// The destination file should (generally) be a newly created
/// or truncated file, open for writing.
///
/// In the event this function is called with a path, this interface
/// will handle opening/creating/truncating the target file.
///
/// This function does not validate that it is being called on a
/// file system that supports reflinks (e.g.: BTRFS/XFS at time of writing)
/// therefore this may fail consistently on other file systems.
/// This is an explicit design choice as other file systems may support
/// this interface in the future
pub fn reflink(src: &File, dst: &File) -> io::Result<()>  {
    let rc = unsafe { libc::ioctl(dst.as_raw_fd(), libc::FICLONE, src.as_raw_fd()) };
    if rc == -1 {
        return Err(io::Error::last_os_error());
    }
    dst.sync_all()
}
