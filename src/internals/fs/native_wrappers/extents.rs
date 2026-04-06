use std::{
    fs::File,
    io::{self},
    ops::Range,
    os::unix::io::AsRawFd,
};

const FS_IOC_FIEMAP: u64 = 0xC020660B;
const FIEMAP_EXTENT_LAST: u32 = 0x0001;
const FIEMAP_EXTENT_ENCODED: u32 = 0x0008; // Usually implies compression
const FIEMAP_EXTENT_DATA_ENCRYPTED: u32 = 0x0080;
const FIEMAP_EXTENT_SHARED: u32 = 0x2000; // Shared blocks (reflink/dedupe)

/// The high-level struct you requested for deduplication indexing
///
/// One important thing to note is that a files extents may not necessarily be continious.
/// If the file is sparse this may create voids.
#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct Extent {
    pub file_range: Range<usize>,
    pub physical_start: usize,
    pub size: usize,
    pub compressed: bool,
    pub encrypted: bool,
    pub shared: bool,
    pub last: bool,
}


#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FIEMapExtent {
    fe_logical: u64,
    fe_physical: u64,
    fe_length: u64,
    fe_reserved64: [u64; 2],
    fe_flags: u32,
    fe_reserved: [u32; 3],
}

/// A stack-allocated buffer for the ioctl. 
const BUFFER_EXTENT_COUNT: usize = 128;

#[repr(C)]
struct FIEMapBuffer {
    fm_start: u64,
    fm_length: u64,
    fm_flags: u32,
    fm_mapped_extents: u32,
    fm_extent_count: u32,
    fm_reserved: u32,
    fm_extents: [FIEMapExtent; BUFFER_EXTENT_COUNT],
}

#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct FileMap {
    pub extents: Box<[Extent]>,
    pub sparse: Box<[Range<usize>]>,
    pub size: usize,
}
impl FileMap {
    /// Sparse file has a non-zero number of sparse entries
    pub fn is_sparse(&self) -> bool {
        !self.sparse.is_empty()
    }

    /// Returns an iterator over extents.
    ///
    /// The return value is `(is_sparse, Range)`
    pub fn iter<'a>(&'a self) -> impl Iterator<Item=ExtentInfo<'a>> + 'a {
        let mut a = self.extents.iter().map(|e| ExtentInfo::Data(e)).peekable();
        let mut b = self.sparse.iter().map(|e| ExtentInfo::Sparse(e)).peekable();
        std::iter::from_fn(move || {
            match (a.peek(),b.peek()) {
                (Some(ext),Some(sparse)) => {
                    if ext.get_start() <= sparse.get_start() {
                        a.next()
                    } else {
                        b.next()
                    }
                }
                (Some(_),None) => a.next(),
                (None,Some(_)) => b.next(),
                (None,None) => None
            }
        })
    }
}

pub enum ExtentInfo<'a> {
    Sparse(&'a Range<usize>),
    Data(&'a Extent),
}
impl<'a> ExtentInfo<'a> {
    fn get_start(&self) -> usize {
        match self {
            Self::Sparse(r) => r.start,
            Self::Data(e) => e.file_range.start,
        }
    }
}



/// Reads a file's extent map
pub fn read_extents(file: &File) -> io::Result<FileMap> {
    let metadata = file.metadata()?;
    let file_len = metadata.len();
    
    if file_len == 0 {
        return Ok(FileMap {
            extents: Vec::new().into_boxed_slice(),
            sparse: Vec::new().into_boxed_slice(),
            size: 0,
        });
    }

    let mut results = Vec::new();
    let mut sparse = Vec::new();

    let mut last_logical_end = 0u64;
    // SAFETY: defination is just a bag of data
    let mut buffer: FIEMapBuffer = unsafe { std::mem::zeroed() };

    // Outer loop for pagination: FIEMAP might not return all extents in one call
    'outer: loop {

        if last_logical_end >= file_len {
            break;
        }

        // Start from where we left off
        buffer.fm_start = last_logical_end;
        // Search until the end of the file
        buffer.fm_length = file_len - last_logical_end;
        buffer.fm_extent_count = BUFFER_EXTENT_COUNT as u32;

        let ret = unsafe {
            libc::ioctl(file.as_raw_fd(), FS_IOC_FIEMAP as _, &mut buffer)
        };

        if ret == -1 {
            return Err(io::Error::last_os_error());
        }

        if buffer.fm_mapped_extents == 0 {
            break;
        }

        for i in 0..buffer.fm_mapped_extents as usize {
            let fe = &buffer.fm_extents[i];
            results.push(Extent {
                file_range: fe.fe_logical as usize..(fe.fe_logical + fe.fe_length) as usize,
                physical_start: fe.fe_physical as usize,
                size: fe.fe_length as usize,
                compressed: (fe.fe_flags & FIEMAP_EXTENT_ENCODED) != 0,
                encrypted: (fe.fe_flags & FIEMAP_EXTENT_DATA_ENCRYPTED) != 0,
                shared: (fe.fe_flags & FIEMAP_EXTENT_SHARED) != 0,
                last: (fe.fe_flags & FIEMAP_EXTENT_LAST) != 0,
            });
            if fe.fe_logical > last_logical_end {
                sparse.push(last_logical_end as usize..fe.fe_logical as usize);
            }
            last_logical_end = fe.fe_logical + fe.fe_length;
            if (fe.fe_flags & FIEMAP_EXTENT_LAST) != 0 {
                break 'outer;
            }
        }
    }

    // ensure a trailing sparse extent is caught
    if last_logical_end < file_len {
        sparse.push(last_logical_end as usize..file_len as usize);
    }

    debug_assert!(results.is_sorted_by_key(|e| e.file_range.start));
    debug_assert!(sparse.is_sorted_by_key(|e| e.start));

    Ok(FileMap {
        extents: results.into_boxed_slice(),
        sparse: sparse.into_boxed_slice(),
        size: file_len as usize,
    })
}

