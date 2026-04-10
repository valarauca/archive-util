
mod xxhash64;
use self::xxhash64::new_xxhash64;

mod blake3;
use self::blake3::new_blake3;

pub mod factory;
pub use self::factory::{ChecksumName,ChecksumID,ChecksumData,ChecksumHasher};
use self::factory::{MultiHasher};


pub fn checksum_factory_single(name: ChecksumName) -> Box<dyn ChecksumHasher> {
    match name {
        ChecksumName::XXHash64 => Box::new(new_xxhash64()),
        ChecksumName::Blake3 => Box::new(new_blake3()),
    }
}

pub fn checksum_factory_multi(name: &[ChecksumName]) -> Box<dyn ChecksumHasher> {
    if name.is_empty() {
        panic!("cannot construct a hasher with no data");
    } else if name.len() == 1 {
        checksum_factory_single(name[0])
    } else {
        Box::new(MultiHasher::new(name))
    }
}
