
use std::{
    io::{self},
    fs::{File},
    ops::{Range},
};

use crate::internals::{
    digest::{ChecksumHasher},
    db::tables::checksums::{ChecksumData},
};
use super::{Extent,read_extents,FileMap,ExtentInfo,MemoryMap};


#[derive(Debug, Clone)]
#[cfg(target_pointer_width = "64")]
pub struct ExtentHash {
    extent: Extent,
    hash: ChecksumData,
}


#[derive(Debug, Clone)]
pub struct FileHashes {
    pub size: usize,
    pub checksum: ChecksumData,
    pub extents: Option<Box<[ExtentHash]>>,
    pub is_sparse: Option<bool>,
}
impl FileHashes {
    /// Bare minimum FileHashes structure can store
    pub fn new_minimal(size: usize, checksum: ChecksumData) -> Self {
        Self {
            size,
            checksum,
            extents: None,
            is_sparse: None,
        }
    }
}

/// Just a hash a file without doing extent stuff
pub fn file_hasher<C>(f: &File, io_size: usize, fsize: usize) -> io::Result<FileHashes>
where
    C: ChecksumHasher,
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
        is_sparse: None,
    })
}

/// Calculate extent hashes
pub fn extent_checksums<C>(f: &File, map: &FileMap) -> io::Result<FileHashes>
where
    C: ChecksumHasher,
{
    let mmap = MemoryMap::new(&f, map.size)?;

    let mut whole_file = C::new();
    let mut per_extent = C::new();
    let mut is_sparse = false;
    let mut extent_data = Vec::with_capacity(map.extents.len());

    for extent in map.iter() {
        match extent {
            ExtentInfo::Sparse(r) => {
                pad(&mut whole_file, r.end - r.start);
                is_sparse = true;
            },
            ExtentInfo::Data(d) => {
                mmap.read_pages(d.file_range.clone(), |bytes| {

                    // take a per extent hash
                    per_extent.update(bytes);
                    extent_data.push(ExtentHash {
                        extent: d.clone(),
                        hash: per_extent.finish(),
                    });
                    debug_assert!(d.size == per_extent.total_hashed());
                    per_extent.reset();

                    // take a file wide hash
                    whole_file.update(bytes);
                })?;
            },
        };
    }
    debug_assert!(map.size == whole_file.total_hashed());
    

    Ok(FileHashes {
        size: map.size,
        checksum: whole_file.finish(),
        extents: Some(extent_data.into()),
        is_sparse: Some(is_sparse),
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
