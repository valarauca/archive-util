
mod xxhash64;
use self::xxhash64::new_xxhash64;

mod blake3;
use self::blake3::new_blake3;

pub mod factory;
pub use self::factory::{ChecksumName,ChecksumID,ChecksumData,ChecksumHasher};
use self::factory::{MultiHasher,NoHasher};


fn checksum_factory_single(name: ChecksumName) -> Box<dyn ChecksumHasher> {
    match name {
        ChecksumName::XXHash64 => Box::new(new_xxhash64()),
        ChecksumName::Blake3 => Box::new(new_blake3()),
    }
}

pub fn checksum_factory(name: &[ChecksumName]) -> Box<dyn ChecksumHasher> {
    if name.is_empty() {
        Box::new(NoHasher::new(name))
    } else if name.len() == 1 {
        checksum_factory_single(name[0])
    } else {
        Box::new(MultiHasher::new(name))
    }
}

/// Implemented on types which hold checksums
pub trait GetChecksum {
    fn has_hashes(&self) -> bool;
    fn hashes(&self) -> usize;
    fn hash_iter<'a>(&'a self) -> impl Iterator<Item=&'a ChecksumData> + 'a;
    fn get_hash(&self, name: ChecksumName) -> Option<&ChecksumData> { self.hash_iter().filter(|x| x.get_checksum_id().get(0).map(|x| *x == name).unwrap_or(false)).next() }
}
