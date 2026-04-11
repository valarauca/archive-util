
use std::{
    io::{self},
    fs::{File,Metadata,},
    ops::{Range,DerefMut},
    collections::{BTreeMap,BTreeSet},
    os::unix::fs::MetadataExt,
};

use crate::internals::{
    digest::{ChecksumData,ChecksumHasher,ChecksumName,checksum_factory,GetChecksum},
    time::{TimeStamp},
};
use super::{Extent,FileMap,MemoryMap,ExtentFlagsTrait,ExtentFlags};

use smallvec::{SmallVec};

/// Per extent information
#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct ExtentData {
    extent: Extent,
    hash: SmallVec<[ChecksumData;1]>,
}
impl GetChecksum for ExtentData {
    fn has_hashes(&self) -> bool { self.hash.is_empty() }
    fn hashes(&self) -> usize { self.hash.len() }
    fn hash_iter<'a>(&'a self) -> impl Iterator<Item=&'a ChecksumData> + 'a { self.hash.iter() }
}
impl AsRef<ExtentFlags> for ExtentData {
    fn as_ref(&self) -> &ExtentFlags { &self.extent.flags }
}
impl ExtentFlagsTrait for ExtentData { }

/// Canonical information about a file
#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct FileInfo {
    pub checksum: SmallVec<[ChecksumData;1]>,
    pub extents: Box<[ExtentData]>,
    pub snapshot: TimeStamp,
    pub metadata: std::fs::Metadata,
}
impl GetChecksum for FileInfo {
    fn has_hashes(&self) -> bool { self.checksum.is_empty() }
    fn hashes(&self) -> usize { self.checksum.len() }
    fn hash_iter<'a>(&'a self) -> impl Iterator<Item=&'a ChecksumData> + 'a { self.checksum.iter() }
}
impl MetadataExt for FileInfo {
    fn dev(&self) -> u64 { self.metadata.dev() }
    fn ino(&self) -> u64 { self.metadata.ino() }
    fn mode(&self) -> u32 { self.metadata.mode() }
    fn nlink(&self) -> u64 { self.metadata.nlink() }
    fn uid(&self) -> u32 { self.metadata.uid() }
    fn gid(&self) -> u32 { self.metadata.gid() }
    fn rdev(&self) -> u64 { self.metadata.rdev() }
    fn size(&self) -> u64 { self.metadata.size() }
    fn atime(&self) -> i64 { self.metadata.atime() }
    fn atime_nsec(&self) -> i64 { self.metadata.atime_nsec() }
    fn mtime(&self) -> i64 { self.metadata.mtime() }
    fn mtime_nsec(&self) -> i64 { self.metadata.mtime_nsec() }
    fn ctime(&self) -> i64 { self.metadata.ctime() }
    fn ctime_nsec(&self) -> i64 { self.metadata.ctime_nsec() }
    fn blksize(&self) -> u64 { self.metadata.blksize() }
    fn blocks(&self) -> u64 { self.metadata.blocks() }
}

/// Converts the sync file info into a form that can be shared with the database.
///
/// Does a log of the leg work processing a file. If requested this can perform hashing.
pub fn prepare_file_info(
    file: File,
    metadata: Metadata,
    extents: Box<[Extent]>,
    snapshot: TimeStamp,
    hashes: &[ChecksumName],
    extent_hashes: bool
) -> io::Result<FileInfo> {

    let size = metadata.len() as usize;
    let mmap = MemoryMap::new(&file, size)?;
    let mut whole_file_hasher = checksum_factory(hashes);
    let mut per_extent_hasher = ExtentHashing::new(extent_hashes, hashes, &extents);
    let mut position = 0usize;

    for extent in extents.into_iter() {
        let extent_size = extent.size;
        let range = extent.file_range.clone();
        debug_assert!(extent_size == range.end - range.start);
        debug_assert!(position == range.start);
        if !extent.flags.unwritten() {
            per_extent_hasher.sparse(extent);
            pad(whole_file_hasher.deref_mut(), extent_size);
        } else {
            mmap.read_pages(range.clone(), |bytes| {
                debug_assert!(bytes.len() == extent_size);
                per_extent_hasher.normal(bytes, extent);
                whole_file_hasher.update(bytes);
            })?;
        }

        position += extent_size;
        debug_assert!(position == range.end);
    }
    debug_assert!(whole_file_hasher.total_hashed() == size);
    debug_assert!(whole_file_hasher.total_hashed() == position);

    let checksum = whole_file_hasher.finalize_and_reset();
    let extents = per_extent_hasher.finalize();
    let metadata = metadata.clone();
    Ok(FileInfo { extents, checksum, metadata, snapshot })
}

const ZERO_PAGE: [u8;4096] = [0u8;4096];
fn pad(hasher: &mut dyn ChecksumHasher, len: usize) {
    let mut wanted = len;
    loop {
        if wanted > ZERO_PAGE.len() {
            hasher.update(&ZERO_PAGE);
            wanted -= ZERO_PAGE.len();
        } else {
            hasher.update(&ZERO_PAGE[..wanted]);
            return;
        }
    }
}

/// Surprising amount of code complexity for a simple concept.
/// Type to manage the "mess" of this.
enum ExtentHashing {
    NoOp {
        extents: Vec<ExtentData>,
    },
    Do {
        hasher: Box<dyn ChecksumHasher>,
        extents: Vec<ExtentData>,
        sparse: BTreeMap<usize,SmallVec<[ChecksumData;1]>>,
    }
}
impl ExtentHashing {

    /// Create the extent hash manager
    fn new(per_extent_hashes: bool, algos: &[ChecksumName], extent_slice: &[Extent]) -> Self {
        let extents = Vec::with_capacity(extent_slice.len());
        if !per_extent_hashes {
            return Self::NoOp { extents };
        }

        let mut hasher = checksum_factory(algos);
        let sparse = extent_slice.iter()
                .filter(|e| e.flags.unwritten())
                .map(|e| e.size)
                // pre-sort this as we're constrained by FS block size
                // so the number of sizes here is relatively small
                // so online de-duplication is more-or-less fine.
                // in my personal testing O(n < 5)
                .collect::<BTreeSet<usize>>().into_iter()
                .map(|size| -> (usize,SmallVec<[ChecksumData;1]>) {
                    debug_assert!(hasher.is_fresh());
                    pad(hasher.deref_mut(), size);
                    debug_assert!(hasher.total_hashed() == size);
                    (size, hasher.finalize_and_reset())
                })
                .collect::<BTreeMap<usize,SmallVec<[ChecksumData;1]>>>();
        Self::Do { sparse, hasher, extents }
    }

    fn finalize(self) -> Box<[ExtentData]> {
        match self {
            Self::NoOp { extents } |
            Self::Do { extents, .. } => extents.into()
        }
    }

    fn sparse(&mut self, extent: Extent) {
        debug_assert!(extent.flags.unwritten());
        match self {
            &mut Self::NoOp { ref mut extents } => {
                extents.push(ExtentData {
                    hash: SmallVec::new(),
                    extent,
                });
            },
            &mut Self::Do { ref sparse, ref mut extents, .. } => {
                extents.push(ExtentData {
                    hash: sparse.get(&extent.size)
                        .cloned()
                        .expect("extent data cannot change during parent call"),
                    extent,
                });
            }
        };
    }

    fn normal(&mut self, data: &[u8], extent: Extent) {
        debug_assert!(!extent.flags.unwritten());
        match self {
            &mut Self::NoOp { ref mut extents } => {
                extents.push(ExtentData {
                    hash: SmallVec::new(),
                    extent,
                });
            },
            &mut Self::Do { ref mut extents, ref mut hasher, .. } => {
                hasher.update(data);
                extents.push(ExtentData {
                    hash: hasher.finalize_and_reset(),
                    extent,
                });
            }
        };
    }
}
