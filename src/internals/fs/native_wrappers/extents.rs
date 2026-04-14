use std::{
    fs::File,
    io::{self},
    ops::Range,
    os::unix::io::AsRawFd,
    ptr::from_mut,
};
use serde::{Serialize,Deserialize};

const FS_IOC_FIEMAP: u64 = 0xC020660B;

const FIEMAP_FLAG_SYNC: u32 = 1;
const FIEMAP_FLAG_XATTR: u32 = 2;
const FIEMAP_FLAG_CACHE: u32 = 4;
const FIEMAP_FLAGS_COMPAT: u32 = 3;
pub const FIEMAP_EXTENT_LAST: u32 = 1;
pub const FIEMAP_EXTENT_UNKNOWN: u32 = 2;
pub const FIEMAP_EXTENT_DELALLOC: u32 = 4;
pub const FIEMAP_EXTENT_ENCODED: u32 = 8;
pub const FIEMAP_EXTENT_DATA_ENCRYPTED: u32 = 128;
pub const FIEMAP_EXTENT_NOT_ALIGNED: u32 = 256;
pub const FIEMAP_EXTENT_DATA_INLINE: u32 = 512;
pub const FIEMAP_EXTENT_DATA_TAIL: u32 = 1024;
pub const FIEMAP_EXTENT_UNWRITTEN: u32 = 2048;
pub const FIEMAP_EXTENT_MERGED: u32 = 4096;
pub const FIEMAP_EXTENT_SHARED: u32 = 8192;
const KNOWN_FLAGS: &'static [(u32,&'static str)] = &[
    (FIEMAP_EXTENT_LAST,stringify!(FIEMAP_EXTENT_LAST)),
    (FIEMAP_EXTENT_UNKNOWN,stringify!(FIEMAP_EXTENT_UNKNOWN)),
    (FIEMAP_EXTENT_DELALLOC,stringify!(FIEMAP_EXTENT_DELALLOC)),
    (FIEMAP_EXTENT_ENCODED,stringify!(FIEMAP_EXTENT_ENCODED)),
    (FIEMAP_EXTENT_DATA_ENCRYPTED,stringify!(FIEMAP_EXTENT_DATA_ENCRYPTED)),
    (FIEMAP_EXTENT_NOT_ALIGNED,stringify!(FIEMAP_EXTENT_NOT_ALIGNED)),
    (FIEMAP_EXTENT_DATA_INLINE,stringify!(FIEMAP_EXTENT_DATA_INLINE)),
    (FIEMAP_EXTENT_DATA_TAIL,stringify!(FIEMAP_EXTENT_DATA_TAIL)),
    (FIEMAP_EXTENT_UNWRITTEN,stringify!(FIEMAP_EXTENT_UNWRITTEN)),
    (FIEMAP_EXTENT_MERGED,stringify!(FIEMAP_EXTENT_MERGED)),
    (FIEMAP_EXTENT_SHARED,stringify!(FIEMAP_EXTENT_SHARED)),
];


#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct ExtentFlags(u32);
impl Default for ExtentFlags {
    fn default() -> Self {
        Self(0u32)
    }
}
impl From<u32> for ExtentFlags {
    fn from(value: u32) -> Self {
        Self(value)
    }
}
impl std::ops::BitOrAssign<u32> for ExtentFlags {
    fn bitor_assign(&mut self, rhs: u32) {
        self.0 |= rhs;
    }
}
impl std::ops::BitAndAssign<u32> for ExtentFlags {
    fn bitand_assign(&mut self, rhs: u32) {
        self.0 &= rhs;
    }
}
impl AsRef<ExtentFlags> for ExtentFlags { fn as_ref(&self) -> &Self { self } }
impl ExtentFlagsTrait for ExtentFlags { }

pub trait ExtentFlagsTrait: AsRef<ExtentFlags> {
    /// This is generally the last extent in the file. A mapping attempt past
    /// this extent may return nothing. Some implementations set this flag to
    /// indicate this extent is the last one in the range queried by the user
    /// (via fiemap->fm_length).
    fn last(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_LAST ) != 0
    }

    /// The location of this extent is currently unknown. This may indicate
    /// the data is stored on an inaccessible volume or that no storage has
    /// been allocated for the file yet.
    fn unknown(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_UNKNOWN ) != 0
    }

    /// Delayed allocation - while there is data for this extent, its
    /// physical location has not been allocated yet.
    ///
    /// This will also set FIEMAP_EXTENT_UNKNOWN.
    fn delay_allocation(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_DELALLOC ) != 0
    }

    /// This extent does not consist of plain filesystem blocks but is
    /// encoded (e.g. encrypted or compressed).  Reading the data in this
    /// extent via I/O to the block device will have undefined results.
    fn encoded(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_ENCODED) != 0
    }

    /// The data in this extent has been encrypted by the file system.
    ///
    /// This will also set FIEMAP_EXTENT_ENCODED
    fn encrypted(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_DATA_ENCRYPTED) != 0
    }

    /// Extent offsets and length are not guaranteed to be block aligned.
    fn not_aligned(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_NOT_ALIGNED) != 0
    }

    /// Data is located within a meta data block.
    ///
    /// This will also set FIEMAP_EXTENT_NOT_ALIGNED
    fn inline(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_DATA_INLINE ) != 0
    }

    /// Data is packed into a block with data from other files.
    ///
    /// This will also set FIEMAP_EXTENT_NOT_ALIGNED
    fn tail(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_DATA_TAIL) != 0
    }

    /// Unwritten extent - the extent is allocated but its data has not been
    /// initialized.  This indicates the extent's data will be all zero if read
    /// through the filesystem but the contents are undefined if read directly from
    /// the device.
    fn unwritten(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_UNWRITTEN) != 0
    }
    /// This will be set when a file does not support extents, i.e., it uses a block
    /// based addressing scheme.  Since returning an extent for each block back to
    /// userspace would be highly inefficient, the kernel will try to merge most
    /// adjacent blocks into 'extents'.
    fn merged(&self) -> bool {
        (self.as_ref().0 & FIEMAP_EXTENT_MERGED ) != 0
    }
}
impl std::fmt::Debug for ExtentFlags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(
            std::iter::repeat(self.0)
                .zip(KNOWN_FLAGS.iter())
                .filter_map(|(x,(y,n)): (u32,&(u32,&'static str))| -> Option<&'static str> {
                    ((x & *y) == *y).then(|| *n)
                })
        ).finish()
    }
}

/// The high-level struct you requested for deduplication indexing
///
/// One important thing to note is that a files extents may not necessarily be continious.
/// If the file is sparse this may create voids.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[cfg(target_pointer_width = "64")]
pub struct Extent {
    pub file_range: Range<usize>,
    pub physical_start: usize,
    pub size: usize,
    pub flags: ExtentFlags,
}
impl AsRef<ExtentFlags> for Extent {
    fn as_ref(&self) -> &ExtentFlags { &self.flags }
}
impl ExtentFlagsTrait for Extent { }


#[repr(C)]
#[derive(Clone, Copy)]
struct FIEMapExtent {
    fe_logical: u64,
    fe_physical: u64,
    fe_length: u64,
    fe_reserved64: [u64; 2],
    fe_flags: ExtentFlags,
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

#[derive(Clone,Debug,Serialize,Deserialize)]
#[cfg(target_pointer_width = "64")]
pub struct FileMap {
    pub size: usize,
    pub extents: Box<[Extent]>,
}
impl FileMap {
    /// Sparse file has a non-zero number of sparse entries
    pub fn is_sparse(&self) -> bool {
        self.extents.iter().any(|e| e.flags.unwritten())
    }
    /// All extents are shared
    pub fn all_shared(&self) -> bool {
        self.extents.iter().all(|e| e.flags.merged())
    }
}



/// Reads a file's extent map
#[cfg(target_pointer_width = "64")]
pub fn read_extents(file: &File) -> io::Result<FileMap> {
    let metadata = file.metadata()?;
    let file_len = metadata.len();

    if file_len > (i64::MAX as u64) {
        return Err(io::Error::new(io::ErrorKind::Other, "file size too large, linux i64::MAX is the limit of file size"));
    }
    
    if file_len == 0 {
        return Ok(FileMap {
            extents: Vec::new().into_boxed_slice(),
            size: 0,
        });
    }

    // SAFETY: defination is just a bag of data
    let mut buffer: FIEMapBuffer = unsafe { std::mem::zeroed() };
    let mut results = Vec::new();
    walk_extents(file.as_raw_fd(), FIEMAP_FLAG_SYNC, &mut buffer, &mut results)?;

    debug_assert!(results.is_sorted_by_key(|e| e.file_range.start));

    Ok(FileMap {
        extents: results.into_boxed_slice(),
        size: file_len as usize,
    })
}

#[cfg(target_pointer_width = "64")]
fn walk_extents(
    fd: std::os::fd::RawFd,
    flags: u32,
    buffer: &mut FIEMapBuffer,
    vec: &mut Vec<Extent>,
) -> io::Result<()> {
    let mut position = 0usize;
    loop {
        let fresh = get_extents(fd, position, flags, buffer)?;
        debug_assert!(fresh == buffer.fm_mapped_extents);

        if fresh == 0 {
            // no more extents to read
            break;
        }

        for i in 0..(fresh as usize) {
            let logical_start = buffer.fm_extents[i].fe_logical as usize;
            let logical_length = buffer.fm_extents[i].fe_length as usize;
            let last_pos: usize = vec.last().map(|last| last.file_range.end).unwrap_or(0);
            assert!(last_pos == position);
            if last_pos != logical_start {
                // technically BTRFS <v2.6 could return overlapping extents
                // but that was fixed in 2011 (I say this because GNU-coreutils has a lot of code
                // dedicated to handling it.
                //
                // no system should return overlapping extents
                return Err(io::Error::new(io::ErrorKind::Other, format!("FIEMap returned an invalid file structure. Last logical extended end at '{}' the next starts at '{}' this is invalid", last_pos, logical_start)));
            }
            assert!(logical_start == position);
            vec.push(Extent {
                file_range: logical_start..(logical_start+logical_length),
                physical_start: buffer.fm_extents[i].fe_physical as usize,
                size: logical_length,
                flags: buffer.fm_extents[i].fe_flags,
            });
            position += logical_length;

            // only break the inner loop
            // the outer will return `0` extents we have finished the file
            if buffer.fm_extents[i].fe_flags.last() {
                break;
            }
        }
    }

    Ok(())
}

#[cfg(target_pointer_width = "64")]
fn get_extents(
    fd: std::os::fd::RawFd,
    start: usize,
    flags: u32,
    buffer: &mut FIEMapBuffer,
) -> io::Result<u32> {

    buffer.fm_start = start as u64;
    buffer.fm_flags = flags;
    buffer.fm_length = (usize::MAX - start) as u64;
    buffer.fm_extent_count = BUFFER_EXTENT_COUNT as u32;

    // SAFETY: arguments are all valid
    let rc = unsafe { libc::ioctl(fd, FS_IOC_FIEMAP as _, from_mut(buffer)) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(buffer.fm_mapped_extents)
}
