
use std::hash::{Hasher};

use twox_hash::xxhash64::{Hasher as TwoXHasher};

use crate::internals::db::tables::checksums::{ChecksumData,ChecksumKind};

use super::ChecksumHasher;

/// MAGIC NUMBER: picked for the memes
const XXHASH64_FIXED_SEED: u64 = 0xABAD1DEA;

/// Trivial wrapper around library
pub struct XXHash64Wrapper( TwoXHasher );

impl ChecksumHasher for XXHash64Wrapper {
    type ChecksumKind = ChecksumKind;

    fn new() -> Self {
        XXHash64Wrapper ( TwoXHasher::with_seed(XXHASH64_FIXED_SEED) )
    }

    fn kind() -> Self::ChecksumKind {
        ChecksumKind::XXHash64
    }

    fn update(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn finish(&mut self) -> ChecksumData {
        let x = self.0.finish();
        let bytes = x.to_ne_bytes();
        ChecksumData::XXHash64(bytes)
    }

    fn reset(&mut self) {
        self.0 = TwoXHasher::with_seed(XXHASH64_FIXED_SEED);
    }

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize {
        self.0.total_len() as usize
    }
}
