
use blake3::{Hasher as Blake3Hasher};

use crate::internals::db::tables::checksums::{ChecksumData,ChecksumKind};

use super::ChecksumHasher;

pub struct Blake3Wrapper ( Blake3Hasher );

impl ChecksumHasher for Blake3Wrapper {

    type ChecksumKind = ChecksumKind;

    fn new() -> Self {
        Blake3Wrapper ( Blake3Hasher::new() )
    }

    fn kind() -> Self::ChecksumKind {
        ChecksumKind::Blake3
    }



    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    fn finish(&mut self) -> ChecksumData {
        let mut hash_data = [0u8;32];
        let x = self.0.finalize();
        hash_data.clone_from(x.as_bytes());
        ChecksumData::Blake3(hash_data)
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize {
        self.0.count() as usize
    }
}


