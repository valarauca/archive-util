
use std::hash::{Hasher};

use seahash::{SeaHasher};
use smallvec::{SmallVec};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

pub struct SeahasherWrapper {
    len: usize,
    hasher: SeaHasher,
}

pub fn new_seahasher() -> SeahasherWrapper {
    SeahasherWrapper {
        len: 0,
        hasher: SeaHasher::new(),
    }
}


impl ChecksumID for SeahasherWrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[ChecksumName::SeaHash] as &'static [ChecksumName]
    }
}
impl ChecksumHasher for SeahasherWrapper {

    fn update(&mut self, data: &[u8]) {
        self.len += data.len();
        self.hasher.write(data);
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let mut data = SmallVec::new();
        let x = self.hasher.finish();
        let bytes = x.to_be_bytes();
        data.push(ChecksumData::SeaHash(bytes));
        self.hasher = SeaHasher::new();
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
