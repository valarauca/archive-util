use std::os::unix::fs::MetadataExt;

use super::{
    Fid,
};

pub fn upsert_symlink(
    tx: &Transaction,
    symlink_ino: Fid,
    target_ino: Option<Fid>,
)
