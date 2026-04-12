
mod seahash;
use self::seahash::new_seahasher;
mod xxhash64;
use self::xxhash64::new_xxhash64;
mod xxhash128;
use self::xxhash128::new_xxhash128;
mod xxhash64v3;
use self::xxhash64v3::new_xxhash64v3;
mod sha256;
use self::sha256::new_sha256;
mod sha512;
use self::sha512::new_sha512;
mod blake3;
use self::blake3::new_blake3;

pub mod factory;
pub use self::factory::{ChecksumName,ChecksumID,ChecksumData,ChecksumHasher,ChecksumPower};
use self::factory::{MultiHasher,NoHasher};


fn checksum_factory_single(name: ChecksumName) -> Box<dyn ChecksumHasher> {
    match name {
        ChecksumName::SeaHash => Box::new(new_seahasher()),
        ChecksumName::XXHash64 => Box::new(new_xxhash64()),
        ChecksumName::XXHash64v3 => Box::new(new_xxhash64v3()),
        ChecksumName::XXHash128 => Box::new(new_xxhash128()),
        ChecksumName::Blake3 => Box::new(new_blake3()),
        ChecksumName::Sha256 => Box::new(new_sha256()),
        ChecksumName::Sha512 => Box::new(new_sha512()),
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
