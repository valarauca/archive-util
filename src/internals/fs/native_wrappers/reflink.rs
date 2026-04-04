use std::{
    os::fd::AsRawFd,
    fs::{File,OpenOptions},
    io::{self},
};

use super::traits::{PathOrFd,AsPathOrFd};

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
pub fn reflink<'a,H>(source: &File, dest: H) -> io::Result<()> 
where
    H: AsPathOrFd<'a>,
{
    let repr = dest.as_repr();
    repr.visit(|arg: &PathOrFd| -> io::Result<()> {
        match arg {
            PathOrFd::Fd(dest) => {
                let rc = unsafe { libc::ioctl(dest.as_raw_fd(), libc::FICLONE, source.as_raw_fd()) };
                if rc == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            PathOrFd::Path(dest) => {
                let text = dest.to_str().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("input path is not a valid utf8 string, '{:?}'", e)))?;
                let dest: File = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(text)?;
                let rc = unsafe { libc::ioctl(dest.as_raw_fd(), libc::FICLONE, source.as_raw_fd()) };
                if rc == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
        };
        Ok(())
    })
}
