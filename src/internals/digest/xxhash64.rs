
use std::hash::{Hasher};

use twox_hash::xxhash64::{Hasher as TwoXHasher};
use smallvec::{SmallVec};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

/// MAGIC NUMBER: picked for the memes
const XXHASH64_FIXED_SEED: u64 = 0xABAD1DEA;

/// Trivial wrapper around library
pub struct XXHash64Wrapper( TwoXHasher );

pub fn new_xxhash64() -> XXHash64Wrapper {
    XXHash64Wrapper(TwoXHasher::with_seed(XXHASH64_FIXED_SEED))
}

impl ChecksumID for XXHash64Wrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] { &[ChecksumName::XXHash64] as &'static [ChecksumName] }
}
impl ChecksumHasher for XXHash64Wrapper {

    fn update(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let mut data = SmallVec::new();
        let x = self.0.finish();
        let bytes = x.to_ne_bytes();
        data.push(ChecksumData::XXHash64(bytes));
        self.0 = TwoXHasher::with_seed(XXHASH64_FIXED_SEED);
        data
    }

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize {
        self.0.total_len() as usize
    }

    fn is_fresh(&self) -> bool {
        self.0.total_len() == 0
    }
}
