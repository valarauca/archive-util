use rusqlite::{ToSql};

pub mod xxhash64;
pub mod blake3;

pub mod factory;

use crate::internals::db::tables::checksums::{ChecksumData};

/// The contract a checksum must obey
pub trait ChecksumHasher: Sized {
    type ChecksumKind: Sized + Eq + Copy + Ord + ToSql;

    fn new() -> Self;
    fn kind() -> Self::ChecksumKind;

    fn update(&mut self, data: &[u8]);
    fn finish(&mut self) -> ChecksumData;
    fn reset(&mut self);

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize;
}
