use std::{
    path::{Path},
    io::{self},
    fs::{OpenOptions,Metadata},
    collections::{BTreeMap,BTreeSet},
    os::unix::fs::MetadataExt,
    ops::{DerefMut},
};

#[allow(unused_imports)]
use tracing::{instrument,debug,trace,warn,error};
use indicatif::ProgressBar;
use rusqlite::{Transaction};
use smallvec::SmallVec;

use crate::internals::{
    digest::{ChecksumHasher,ChecksumName,checksum_factory,ChecksumData},
    fs::{
        smart_wrappers::system_info::{SystemInfo},
        native_wrappers::{read_extents,Extent,MemoryMap,ExtentFlagsTrait},
    },
    db::tables::{
            ExtentStart,ExtentPK,get_extent_checksum,upsert_extent_info,
            Fid,get_inode_checksum,upsert_checksum,set_inode_checksum,
            Dev,update_inode_clean,set_multiple_inode_checksum,
            find_reflink_candidate, bulk_upsert_extents, upsert_inode,
            HashDataStatus,
    },
};

/// Higher level enum to communicate successes or failures
/// relevant to the application
#[derive(Copy,Clone,Debug,PartialEq,Eq,PartialOrd,Ord,Hash)]
#[repr(u32)]
pub enum FSInteract {
    Success = 1,
    NotAFile,
    ModifiedDuring,
    Deleted,
    ExtentMappingNotSupported,
}
impl FSInteract {
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success)
    }
}

/// Process file extents and checksums, persisting to database
#[cfg(target_pointer_width = "64")]
#[instrument(fields(file_path=path,algos=format!("{:#?}", names),size=stat.len()))]
pub fn file_digest(
    tx: &Transaction,
    path: &str,
    stat: &Metadata,
    names: &[ChecksumName],
    hash_extents: bool,
    extent_insert: &Option<ProgressBar>,
    file_hashing: &Option<ProgressBar>,
) -> anyhow::Result<FSInteract> {

    if stat.is_symlink() || !stat.is_file() {
        warn!("invoked on a non-file");
        return Ok(FSInteract::NotAFile);
    }

    let fid = Fid::new(stat);
    let required_file_checksums = already_present_inode_hashes(tx, fid, names)?;
    let mut file_hasher = checksum_factory(&required_file_checksums);

    // deterministically construct the extent hasher for -all- digest algos
    // as we cannot know what extents are/are-not present until we read the
    // extent map.
    let extent_algo: &[ChecksumName] = if hash_extents { names } else { &[] };
    let mut extent_hasher = checksum_factory(extent_algo);

    let file = match OpenOptions::new().read(true).write(false).create(false).open(path) {
        Ok(f) => f,
        Err(e) => {
            warn!("failed to open path, error occured '{}'", e);
            if let Some(libc::ENOENT) = e.raw_os_error() {
                return Ok(FSInteract::Deleted);
            }
            return Err(e.into());
        }
    };

    let extent_map = match read_extents(&file) {
        Ok(map) => map,
        Err(e) => {
            warn!("failed to read extent map, error occured '{}'", e);
            if let Some(libc::EOPNOTSUPP) = e.raw_os_error() {
                return Ok(FSInteract::ExtentMappingNotSupported);
            }
            return Err(e.into());
        }
    };

    if let Some(pb) = extent_insert {
        pb.inc_length(extent_map.extents.len() as u64);
    }
    if let Some(pb) = file_hashing {
        pb.inc_length(stat.len());
    }
   
    let dev = Dev::new(stat);
    let fid = Fid::new(stat);
    bulk_upsert_extents(tx, &fid, &extent_map.extents)?;

    // check if this file is a reference link of another
    // If a reflink exists, this will implicitly check if
    // it is still valid
    if extent_map.all_shared() {
        let identical_reflink = find_reflink_candidate(tx, &fid)
            .into_iter()
            .filter_map(|maybe_paths| maybe_paths)
            .flat_map(|paths| paths.into_iter())
            // eventually handle deletions, but who deletes data?!?
            .filter_map(|path| std::fs::symlink_metadata(&path).ok().map(|m| (path,m)))
            .filter_map(|(_,m)| upsert_inode(tx, &m).ok())
            .filter_map(|(id,status)| matches!(status, HashDataStatus::Clean).then(|| id))
            .collect::<BTreeSet<Fid>>();

        if !identical_reflink.is_empty() {
        }
    }

    let size = stat.len() as usize;
    let mut map = if extent_hasher.will_hash() || file_hasher.will_hash() {
        Some(MemoryMap::new(&file, size)?)
    } else {
        None
    };

    for e in extent_map.extents.iter() {

        if e.flags.unwritten() {

            if file_hasher.will_hash() {
                pad(file_hasher.deref_mut(), e.size);
            }

            if extent_hasher.will_hash() {
                pad(extent_hasher.deref_mut(), e.size);
                let extent_checksums = extent_hasher.finalize_and_reset();
                upsert_extent_info(tx, fid, e, &extent_checksums)?;
            }

        } else {

            let pk = ExtentPK::new(dev, ExtentStart::from(e));
            let mut need_to_perform_extent_hashing = true;
            if extent_hasher.will_hash() {
                // style note: double stacked if is easier to read then `&&`
                //             especially when this involves hitting db
                if already_present_extent_hashes(tx, &pk, names)? {
                    need_to_perform_extent_hashing = false;
                }
            }

            if file_hasher.will_hash() || (need_to_perform_extent_hashing && extent_hasher.will_hash()) {
                let mut extent_checksums = SmallVec::new();

                assert!(map.is_some(), "within this case, map must exist");
                let memory_map = map.as_mut().unwrap();
                memory_map.read_pages(e.file_range.clone(), |bytes| {

                    if file_hasher.will_hash() {
                        file_hasher.update(bytes);
                    }

                    if need_to_perform_extent_hashing && extent_hasher.will_hash() {
                        extent_hasher.update(bytes);
                        extent_checksums = extent_hasher.finalize_and_reset();
                    }
                })?;

                if !extent_checksums.is_empty() {
                    upsert_extent_info(tx, fid, e, &extent_checksums)?;
                }
            }
        }

        if let Some(pb) = extent_insert {
            // + extent hashed checksum inserted
            pb.inc(1);
        }

        if let Some(pb) = file_hashing {
            // + extent size hashed
            pb.inc(e.size as u64);
        }
    }

    if file_hasher.will_hash() {
        let file_checksum_data = file_hasher.finalize_and_reset();
        set_multiple_inode_checksum(tx, fid, &file_checksum_data)?;
    }

    Ok(FSInteract::Success)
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

fn already_present_inode_hashes(
    tx: &Transaction,
    inode: Fid,
    names: &[ChecksumName]
) -> anyhow::Result<SmallVec<[ChecksumName;1]>> {
    let mut valid_names_to_hash = SmallVec::new();
    for name in names.iter() {
        if get_inode_checksum(tx, inode, *name)?.is_none() {
            valid_names_to_hash.push(*name);
        }
    }
    Ok(valid_names_to_hash)
}

fn already_present_extent_hashes(
    tx: &Transaction,
    pk: &ExtentPK,
    names: &[ChecksumName],
) -> anyhow::Result<bool> {
    let mut all = true;
    for name in names.iter() {
        all &= get_extent_checksum(tx, pk, *name)?.is_some();
        if !all {
            return Ok(false);
        }
    }
    Ok(all)
}

