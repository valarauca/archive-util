use std::hash::{Hasher};

use twox_hash::xxhash3_128::{Hasher as XXHash128};
use smallvec::{SmallVec};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

pub struct XXHash128Wrapper {
    hasher: XXHash128,
    len: usize,
}

pub fn new_xxhash128() -> XXHash128Wrapper {
    XXHash128Wrapper {
        hasher: XXHash128::new(),
        len: 0usize,
    }
}


impl ChecksumID for XXHash128Wrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[ChecksumName::XXHash128] as &'static [ChecksumName]
    }
}
impl ChecksumHasher for XXHash128Wrapper {

    fn update(&mut self, data: &[u8]) {
        self.hasher.write(data);
        self.len += data.len();
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let mut data = SmallVec::new();
        let x = self.hasher.finish_128();
        let bytes = x.to_be_bytes();
        data.push(ChecksumData::XXHash128(bytes));
        self.hasher = XXHash128::new();
        self.len = 0;
        data
    }

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize {
        self.len
    }

    fn is_fresh(&self) -> bool {
        self.len == 0
    }
}

