use std::ops::Deref;

use sha2::Sha256;
use digest::{FixedOutputReset,Update};

use smallvec::{SmallVec};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

pub struct Sha256Wrapper {
    len: usize,
    hasher: Sha256,
}

pub fn new_sha256() -> Sha256Wrapper {
    Sha256Wrapper {
        len: 0,
        hasher: Sha256::default(),
    }
}

impl ChecksumID for Sha256Wrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[ChecksumName::Sha256] as &'static [ChecksumName]
    }
}
impl ChecksumHasher for Sha256Wrapper {

    fn update(&mut self, data: &[u8]) {
        self.len += data.len();
        self.hasher.update(data);
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let hash_data = self.hasher.finalize_fixed_reset();
        self.len = 0;
        let bytes: [u8;32] = hash_data.deref().try_into().unwrap();
        let mut data = SmallVec::new();
        data.push(ChecksumData::Sha256(bytes));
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

