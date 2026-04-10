
use blake3::{Hasher as Blake3Hasher};

use super::factory::{ChecksumData,ChecksumName,ChecksumHasher,ChecksumID};

pub struct Blake3Wrapper ( Blake3Hasher );

pub fn new_blake3() -> Blake3Wrapper {
    Blake3Wrapper(Blake3Hasher::new())
}

impl ChecksumID for Blake3Wrapper {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[ChecksumName::Blake3] as &'static [ChecksumName]
    }
}
impl ChecksumHasher for Blake3Wrapper {

    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /*
    fn finalize_and_reset(&mut self) -> ChecksumData {
        let mut hash_data = [0u8;32];
        let x = self.0.finalize();
        hash_data.clone_from(x.as_bytes());
        ChecksumData::Blake3(hash_data)
    }
    */

    fn finalize_and_reset(&mut self, output: &mut [ChecksumData]) {
        debug_assert!(output.len() == 1);
        let mut hash_data = [0u8;32];
        let x = self.0.finalize();
        hash_data.clone_from(x.as_bytes());
        output[0] = ChecksumData::Blake3(hash_data);
        self.0.reset();
    }

    #[cfg(target_pointer_width="64")]
    fn total_hashed(&self) -> usize {
        self.0.count() as usize
    }

    fn is_fresh(&self) -> bool {
        self.0.count() == 0
    }
}


