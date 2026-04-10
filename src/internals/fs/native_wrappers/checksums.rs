
use std::{
    io::{self},
    fs::{File},
    ops::{Range},
    collections::btree_map::{Entry,BTreeMap},
};

use crate::internals::digest::{ChecksumData,ChecksumHasher,ChecksumNames};
use super::{Extent,FileMap,MemoryMap};

use smallvec::{SmallVec};


#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct ExtentHash {
    extent: Extent,
    hash: SmallVec<[ChecksumData;1]>,
}


#[derive(Debug, Clone)]
pub struct FileHashes {
    pub size: usize,
    pub checksum: SmallVec<[ChecksumData;1]>,
    pub extents: Option<Box<[ExtentHash]>>,
}
impl FileHashes {
    /// Bare minimum FileHashes structure can store
    pub fn new_minimal(size: usize) -> Self {
        Self {
            size,
            checksum: SmallVec::new(),
            extents: None,
        }
    }
}

/// TODO: What we hash should be adjustable

/// Just a hash a file without doing extent stuff
pub fn file_hasher(f: &File, io_size: usize, fsize: usize, hashers: &[ChecksumName]) -> io::Result<FileHashes>
{
    let mmap = MemoryMap::new(&f, fsize)?;
    let mut whole_file = C::new();
	for r in make_range_iter(fsize, io_size) {
        mmap.read_pages(r, |bytes| {
            whole_file.update(bytes);
        })?;
	}
    debug_assert!(whole_file.total_hashed() == fsize);
    Ok(FileHashes {
        size: fsize,
        checksum: whole_file.finish(),
        extents: None,
    })
}

/// Calculate extent hashes
pub fn extent_checksums<C>(f: &File, map: &FileMap) -> io::Result<FileHashes>
where
    C: ChecksumHasher,
{
    let mmap = MemoryMap::new(&f, map.size)?;

    let mut whole_file_hasher = C::new();
    let mut per_extent_hasher = C::new();
    let mut extent_data = Vec::with_capacity(map.extents.len());
    let mut zero_cache = BTreeMap::new();

    for extent in map.extents.iter() {
        let len = extent.size;
        debug_assert!(len == extent.file_range.end - extent.file_range.start);

        // do some caching on padded sections
        // since they're all 0
        if extent.flags.unwritten() {
            let per_extent_hash = match zero_cache.entry(len) {
                Entry::Vacant(vac) => {
                    pad(&mut per_extent_hasher, len);
                    debug_assert!(len == per_extent_hasher.total_hashed());
                    let out = per_extent_hasher.finish();
                    per_extent_hasher.reset();
                    vac.insert(out.clone());
                    out
                },
                Entry::Occupied(occ) => {
                    occ.get().clone()
                }
            };
            extent_data.push(ExtentHash {
                extent: extent.clone(),
                hash: per_extent_hash,
            });
            pad(&mut whole_file_hasher, len);
            debug_assert!(extent.file_range.end == whole_file_hasher.total_hashed());
        } else {
            mmap.read_pages(extent.file_range.clone(), |bytes| {
                assert!(bytes.len() == len);

                // take a file wide hash
                whole_file_hasher.update(bytes);
                debug_assert!(extent.file_range.end == whole_file_hasher.total_hashed());

                // take a per extent hash
                per_extent_hasher.update(bytes);
                debug_assert!(len == per_extent_hasher.total_hashed());
                let x = per_extent_hasher.finish();
                per_extent_hasher.reset();

                extent_data.push(ExtentHash {
                    extent: extent.clone(),
                    hash: x,
                });
            })?;
        }
    }

    debug_assert!(map.size == whole_file_hasher.total_hashed());

    Ok(FileHashes {
        size: map.size,
        checksum: whole_file_hasher.finish(),
        extents: Some(extent_data.into()),
    })
}


const ZERO_PAGE: [u8;4096] = [0u8;4096];
fn pad<C: ChecksumHasher>(hasher: &mut C, len: usize) {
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

pub fn make_range_iter(file_size: usize, io_size: usize) -> impl Iterator<Item = Range<usize>> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if offset >= file_size {
            return None;
        }
        let start = offset;
        let end = (offset + io_size).min(file_size);
        offset = end;
        Some(start..end)
    })
}
