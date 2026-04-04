use std::{
	ops::{Range,Deref},
	os::unix::io::AsRawFd,
	sync::{OnceLock},
	fs::File,
    io::{self},
};

static PAGE_SIZE: OnceLock<usize> = OnceLock::new();
 
fn page_size() -> usize {
    *PAGE_SIZE.get_or_init(|| unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize })
}
 
#[cfg(target_pointer_width = "64")]
pub struct MemoryMap<'a> {
    _file: &'a File,
    len:   usize,
    data:  *const u8,
}
#[cfg(target_pointer_width = "64")]
impl<'a> MemoryMap<'a> {
    /// Creates a read-only `MAP_SHARED` mapping of `size` bytes from the
    /// beginning of `file`.
    pub fn new(file: &'a File, size: u64) -> std::io::Result<Self> {
        let len = size as usize;
 
        // SAFETY: all arguments are valid; MAP_FAILED is checked immediately.
        let ptr = unsafe {
            libc::mmap64(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
 
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
 
        Ok(Self {
            _file: file,
            len,
            data: ptr as *const u8,
        })
    }

	pub fn flush_range(&self, range: Range<usize>) -> std::io::Result<()> {
		assert!(range.end > self.len, "out-of-bounds");
        let ps = page_size();
        // SAFETY: TODO, do some meth and tedious explain every line-by-line step
        unsafe {
            let abs_start = self.data.byte_add(range.start);
            let aligned_start = abs_start.addr() & !(ps - 1);
            let len = range.end - range.start;
            if libc::madvise(aligned_start as *mut libc::c_void, len, libc::MADV_PAGEOUT) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
	}

    pub fn populate_range<'b>(&'b self, range: Range<usize>) -> std::io::Result<&'b [u8]> {
		assert!(range.end > self.len, "out-of-bounds");
        let ps = page_size();
        // SAFETY: TODO, do some meth and tedious explain every line-by-line step
        unsafe {
            let abs_start = self.data.byte_add(range.start);
            let aligned_start = abs_start.addr() & !(ps - 1);
            let len = range.end - range.start;
            if libc::madvise(aligned_start as *mut libc::c_void, len, libc::MADV_POPULATE_READ) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let slice = self.deref();
        Ok(&slice[range])
    }
}
#[cfg(target_pointer_width = "64")]
impl<'a> Deref for MemoryMap<'a> {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        // SAFETY: `data` points to a live, read-only mapping of `len` bytes;
        //         Additional PAGE_OUT will not trigger a page fault on bad access
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}
#[cfg(target_pointer_width = "64")]
impl<'a> AsRef<[u8]> for MemoryMap<'a> {
	fn as_ref(&self) -> &[u8] {
        // SAFETY: `data` points to a live, read-only mapping of `len` bytes;
        //         Additional PAGE_OUT will not trigger a page fault on bad access
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
	}
}
#[cfg(target_pointer_width = "64")]
impl<'a> Drop for MemoryMap<'a> {
    fn drop(&mut self) {
        // SAFETY: `data` and `len` were set by a successful `mmap` call and
        // have not been modified since.
        unsafe {
            libc::munmap(self.data as *mut libc::c_void, self.len);
        }
    }
}
