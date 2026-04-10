
use smallvec::{SmallVec};

/// Internal representation of checksum name
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[repr(i64)]
pub enum ChecksumName {
    XXHash64 = 1,
    Blake3 = 2,
}

/// Returns an identifier for a checksum
pub trait ChecksumID {
    fn get_checksum_id(&self) -> &[ChecksumName];
}

/// Contains finalized checksum Data
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub enum ChecksumData {
    XXHash64([u8;8]),
    Blake3([u8;32]),
}
impl AsRef<[u8]> for ChecksumData {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::XXHash64(x) => x.as_ref(),
            Self::Blake3(x) => x.as_ref(),
        }
    }
}
impl ChecksumID for ChecksumData {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        match self {
            Self::XXHash64(_) => &[ChecksumName::XXHash64]as &'static [ChecksumName],
            Self::Blake3(_) => &[ChecksumName::Blake3] as &'static [ChecksumName],
        }
    }
}

/// The actual checksum process
pub trait ChecksumHasher: ChecksumID {

    fn update(&mut self, _data: &[u8]);

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]>;

    /// Returns the total bytes fed into the hasher
    fn total_hashed(&self) -> usize;

    /// Returns if this hasher is fresh or not
    fn is_fresh(&self) -> bool;
}


pub struct NoHasher {
    ingested: usize,
}
impl NoHasher {
    pub fn new(names: &[ChecksumName]) -> Self {
        assert!(names.is_empty());
        Self {
            ingested: 0,
        }
    }
}
impl ChecksumID for NoHasher {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        &[]
    }
}
impl ChecksumHasher for NoHasher {

    fn update(&mut self, data: &[u8]) {
        self.ingested += data.len();
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        self.ingested = 0;
        SmallVec::new()
    }

    /// Returns the total bytes fed into the hasher
    fn total_hashed(&self) -> usize {
        self.ingested
    }

    /// Returns if this hasher is fresh or not
    fn is_fresh(&self) -> bool {
        self.ingested == 0
    }
}

/// Multihasher permits calculating multiple checksums at once
pub struct MultiHasher {
    is_fresh: bool,
    ingested: usize,
    ids: Vec<ChecksumName>,
    hashes: Vec<Box<dyn ChecksumHasher>>,
}
impl MultiHasher {
    pub fn new(names: &[ChecksumName]) -> Self {
        use super::{checksum_factory_single};
        let ids = names.iter().cloned().collect();
        let hashes = names.iter().map(|name| checksum_factory_single(*name)).collect();
        Self {
            is_fresh: true,
            ingested: 0,
            ids,
            hashes,
        }
    }
}
impl ChecksumID for MultiHasher {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        debug_assert!(
            self.hashes.iter()
                .map(|h| h.get_checksum_id())
                .zip(self.ids.iter())
                .all(|(h,id): (&[ChecksumName], &ChecksumName)| h.len() == 1 && id == &h[0]));

        self.ids.as_slice()
    }
}
impl ChecksumHasher for MultiHasher {

    fn is_fresh(&self) -> bool {
        self.is_fresh
    }

    fn total_hashed(&self) -> usize {
        self.ingested
    }

    fn update(&mut self, data: &[u8]) {

        let before = self.ingested;
        let after = before + data.len();

        for hash in self.hashes.iter_mut() {

            debug_assert!(hash.total_hashed() == before);

            hash.update(data);

            debug_assert!(!hash.is_fresh());
            debug_assert!(hash.total_hashed() == after);

        }

        self.ingested = after;
    }

    fn finalize_and_reset(&mut self) -> SmallVec<[ChecksumData;1]> {
        let mut output = SmallVec::with_capacity(self.hashes.len());

        let _before = self.ingested;

        for hash in self.hashes.iter_mut() {

            debug_assert!(hash.total_hashed() == _before);

            output.extend(hash.finalize_and_reset());

            debug_assert!(hash.is_fresh());
            debug_assert!(hash.total_hashed() == 0);
        }
        
        self.is_fresh = true;
        self.ingested = 0;

        debug_assert!(output.len() == self.hashes.len());

        output
    }
}


