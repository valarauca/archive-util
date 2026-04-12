use std::hash::{Hasher};

use twox_hash::xxhash3_64::{Hasher as XXHash64};
use smallvec::{SmallVec};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

pub struct XXHash64v3Wrapper {
    hasher: XXHash64,
    len: usize,
}

pub fn new_xxhash64v3() -> XXHash64v3Wrapper {
    XXHash64v3Wrapper {
        hasher: XXHash64::new(),
        len: 0usize,
    }
}


impl ChecksumID for XXHash64v3Wrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[ChecksumName::XXHash64v3] as &'static [ChecksumName]
    }
}
impl ChecksumHasher for XXHash64v3Wrapper {

    fn update(&mut self, data: &[u8]) {
        self.hasher.write(data);
        self.len += data.len();
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let mut data = SmallVec::new();
        let x = self.hasher.finish();
        let bytes = x.to_be_bytes();
        data.push(ChecksumData::XXHash64v3(bytes));
        self.hasher = XXHash64::new();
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


