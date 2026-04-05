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

/// Abstraction around the kernel's memory map interface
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
    pub fn new(file: &'a File, size: u64) -> io::Result<Self> {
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
            return Err(io::Error::last_os_error());
        }

        // SAFETY: ffi calls are always unsafe
        //         additionally the pointer was literally given to us by the kernel
        //         so if it isn't page aligned, that is crazy, actually insane.
        unsafe {
            if libc::madvise(ptr as *mut libc::c_void, len, libc::MADV_SEQUENTIAL) != 0 {
                // NOTE: read errno before de-allocating
                let err = io::Error::last_os_error();
                libc::munmap(ptr as *mut libc::c_void, len);
                return Err(err);
            }
        }
 
        Ok(Self {
            _file: file,
            len,
            data: ptr as *const u8,
        })
    }

    /// Read pages will tell the kernel to fault wanted pages into the desired range (if they are
    /// not already present), then following the closure tell the kernel the pages are no longer
    /// needed (to avoid locking/memory pressure).
    ///
    /// Remember when you thought memory maps were fast? Well they -almost- are until you don't
    /// want your process to reaped by the oom killer :(
    pub fn read_pages<F>(&self, range: Range<usize>, mut lambda: F) -> io::Result<()>
    where
        F: FnMut(&[u8])
    {
		assert!(range.end > self.len, "out-of-bounds");

        // SAFETY: we need to round the user's requested range to a page boundry
        //
        // Additionally note, because our pointer to the start of the map is page
        // aligned (requirement of linux's mmap interface). We know a 0 value has
        // no effect. So our rounding down to the nearest page boundary means the
        // lowest value we can "round down to" is the orginal page.
        //
        // MIRI hates this crap but given lib team is busy trying to rewrite how
        // traits work and not stablizing actually useful pointer APIs, this is
        // what we gotta do.
        let (aligned_start, len) = unsafe {
            let ps = page_size();
            let abs_start = self.data.byte_add(range.start);
            let aligned_start = abs_start.addr() & !(ps - 1);
            let len = range.end - range.start;
            (aligned_start, len)
        };

        // SAFETY: FFI calls are always unsafe
        unsafe {
            if libc::madvise(aligned_start as *mut libc::c_void, len, libc::MADV_POPULATE_READ) != 0 {
                return Err(io::Error::last_os_error());
            }
        };

        // SAFETY: we know this region is valid memory because we called mmap
        let slice = unsafe { std::slice::from_raw_parts(self.data, self.len) };

        (lambda)(&slice[range]);

        // SAFETY: FFI calls are always unsafe
        unsafe {
            if libc::madvise(aligned_start as *mut libc::c_void, len, libc::MADV_COLD) != 0 {
                return Err(io::Error::last_os_error());
            }
        }

        Ok(())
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
