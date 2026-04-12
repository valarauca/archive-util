use std::{
    io::{self,Read,Write,Seek,SeekFrom},
    ptr::from_mut,
    fs::File,
    cmp::{max,min},
	ops::{Range},
	os::unix::{
        fs::MetadataExt,
        io::AsRawFd,
    },
};

use crate::internals::db::tables::fs::{FSMagic,StatFS};
use super::{get_fs_info,reflink,ExtentFlagsTrait,read_extents,Extent};

/// Copy one file into another.
pub fn copy(
    src: &mut File,
    dst: &mut File,
    ctx: &mut CopyFileContext,
) -> std::io::Result<()> {

    let src_m = src.metadata()?;
    let dst_m = dst.metadata()?;
    if src_m.size() >= (i64::MAX as u64) {
        return Err(io::Error::new(io::ErrorKind::Other, "file size is larger than FILE_OFFSET_T in linux kernel"));
    }

	if ctx.can_reflink() && src_m.dev() == dst_m.dev() {
        if src_m.ino() == dst_m.ino() {
            return Ok(())
        }
        let info = get_fs_info(&src)?;
        if matches!(info.magic, FSMagic::Btrfs|FSMagic::Xfs|FSMagic::Zfs) {
            let e = match reflink(src, dst) {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };
            if !matches!(e.raw_os_error(), Some(libc::EOPNOTSUPP) | Some(libc::EINVAL)) {
                return Err(e);
            }
        }
    }

    if -1 == unsafe { libc::ftruncate64(dst.as_raw_fd(), src_m.size() as i64) } {
        return Err(io::Error::last_os_error());
    }

    let map = read_extents(&src)?;
	for e in skip_sparse_extents(&map.extents) {
        let start = e.start as i64;
        let size = e.end - e.start;
        copy_file_range_with_fallback(src, start, dst, start, size, ctx)?;
	}
    Ok(())
}

/// Manages the fallback behavior of `copy_file_range
#[derive(Default)]
pub struct CopyFileContext {
    copy_file_range_not_supported: bool,
    reflink_not_supported: bool,
    default_buffer_size: usize,
    buffer: Option<Box<[u8]>>,
}
impl CopyFileContext {

    /// Marks that copy_file_range is not supported
    pub fn mark_copy_file_range_not_supported(&mut self) {
        self.copy_file_range_not_supported = true;
    }

    /// Marks that reflinking is not supported
    pub fn mark_reflink_not_supported(&mut self) {
        self.reflink_not_supported = true;
    }

    /// Checks if a copy_file_range systemcall should be performed
    pub fn can_copy_file_range(&self) -> bool {
        !self.copy_file_range_not_supported
    }

    /// Checks if reflinking should be attempted
    pub fn can_reflink(&self) -> bool {
        !self.reflink_not_supported
    }

    fn fallback<'a>(&'a mut self) -> &'a mut [u8] {
        if self.buffer.is_none() {
            // SAFETY: This is a documented safe usecase
            self.buffer = Some(unsafe {
                Box::new_zeroed_slice(max(256*1024,self.default_buffer_size))
                    .assume_init()
            });
        }
        self.buffer.as_mut().map(|x| x.as_mut()).unwrap()
    }
}

/// Copies a file range "intelligently"
///
/// This method will attempt to use `copy_file_range` systemcall (if supported & enabled) by
/// `CopyFileContext`.
pub fn copy_file_range_with_fallback(src: &mut File, src_offset: i64, dst: &mut File, dst_offset: i64, size: usize, ctx: &mut CopyFileContext) -> io::Result<usize> {
    if ctx.can_copy_file_range() {
        let e = match copy_file_range(src, src_offset, dst, dst_offset, size) {
            Ok(x) => return Ok(x),
            Err(e) => e,
        };
        if !matches!(e.raw_os_error(), Some(libc::EOPNOTSUPP)|Some(libc::EXDEV)) {
            return Err(e);
        }
        ctx.mark_copy_file_range_not_supported();
    }
    copy_file_range_normal(src, src_offset, dst, dst_offset, size, ctx.fallback())
}


/// Uses the provided buffer to copy file range.
///
/// This uses traditional Read/Write system calls copying data into a userland buffer with read and
/// writing it out.
#[cfg(target_pointer_width = "64")]
pub fn copy_file_range_normal(src: &mut File,src_offset: i64,dst: &mut File,dst_offset: i64,mut size: usize,buffer: &mut [u8]) -> io::Result<usize> {
    assert!(!buffer.is_empty());
    src.seek(SeekFrom::Start(src_offset as u64))?;
    dst.seek(SeekFrom::Start(dst_offset as u64))?;
    let initial = size;
    loop {
        if size == 0 {
            return Ok(initial);
        }
        let min = min(size, buffer.len());
        let sub_buffer: &mut [u8] = &mut buffer[..=min];
        src.read_exact(sub_buffer)?;
        dst.write_all(sub_buffer)?;
        let update = sub_buffer.len();
        size -= update;
    }
}

/// Uses Linux `copy_file_range` systemcall to avoid copying data into userland
///
/// Internally this will handle partial copies properly
#[cfg(target_pointer_width = "64")]
pub fn copy_file_range(src: &File,mut src_offset: i64,dst: &File,mut dst_offset: i64,mut size: usize,) -> io::Result<usize> {
    let mut total = 0;
    loop {
        if size == 0 {
            return Ok(total);
        }

        // purely defense because I wrote this far too late and I'm not
        // sure of the exact semantic
        let mut temp_src_offset = src_offset;
        let mut temp_dst_offset = dst_offset;

        let copied = unsafe { libc::copy_file_range(src.as_raw_fd(), from_mut(&mut temp_src_offset), dst.as_raw_fd(), from_mut(&mut temp_dst_offset), size, 0) };
        if copied == -1 {
            return Err(io::Error::last_os_error());
        }
        if copied == 0 {
            // we are pass the end of the file
            return Ok(total);
        }
        size -= copied as usize;
        src_offset += copied as i64;
        dst_offset += copied as i64;
        total += copied as usize;
    }
}


fn skip_sparse_extents<'a>(slice: &'a [Extent]) -> impl Iterator<Item=Range<usize>> + 'a {
	merge_contiguous(
		slice.iter()
			.filter(|e| e.flags.unwritten())
			.map(|e| e.file_range.clone())
	)
}

// assumes ranges are in order and non-overlapping.
// this is (more-or-less) guaranteed by the kernel
// it is guaranteed by the wrapper in this code base
fn merge_contiguous<'a,I>(iter: I) -> impl Iterator<Item=Range<usize>> + 'a
where
	I: IntoIterator<Item=Range<usize>> + 'a,
{
    let mut iter = iter.into_iter().peekable();
    std::iter::from_fn(move || -> Option<Range<usize>> {
        let mut current = iter.next()?;
        while let Some(next) = iter.peek() {
            if next.start == current.end {
                current.end = next.end;
                iter.next();
            } else {
                break;
            }
        }
        Some(current)
    })
}
