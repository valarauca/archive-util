
use smallvec::{SmallVec};
use rusqlite::types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql};

pub trait ChecksumPower {
    fn is_weak(&self) -> bool;
    fn is_strong(&self) -> bool;
}

/// Internal representation of checksum name
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[repr(i64)]
pub enum ChecksumName {
    SeaHash = 1,
    XXHash64 = 2,
    XXHash128 = 3,
    XXHash64v3 = 4,
    Blake3 = 5,
    Sha256 = 6,
    Sha512 = 7,
}
impl ChecksumName {
    pub fn make_data(&self, idx: usize, row: &rusqlite::Row<'_>) -> rusqlite::Result<ChecksumData> {
        match self {
            Self::SeaHash => row.get::<usize,[u8;8]>(idx).map(|x| ChecksumData::SeaHash(x)),
            Self::XXHash64 => row.get::<usize,[u8;8]>(idx).map(|x| ChecksumData::XXHash64(x)),
            Self::XXHash64v3 => row.get::<usize,[u8;8]>(idx).map(|x| ChecksumData::XXHash64v3(x)),
            Self::XXHash128 => row.get::<usize,[u8;16]>(idx).map(|x| ChecksumData::XXHash128(x)),
            Self::Blake3 => row.get::<usize,[u8;32]>(idx).map(|x| ChecksumData::Blake3(x)),
            Self::Sha256 => row.get::<usize,[u8;32]>(idx).map(|x| ChecksumData::Sha256(x)),
            Self::Sha512 => row.get::<usize,[u8;64]>(idx).map(|x| ChecksumData::Sha512(x)),
        }
    }
}
impl ChecksumPower for ChecksumName {
    fn is_strong(&self) -> bool {
        matches!(self, Self::Blake3|Self::Sha256|Self::Sha512)
    }

    fn is_weak(&self) -> bool {
        matches!(self, Self::SeaHash|Self::XXHash64|Self::XXHash64v3|Self::XXHash128)
    }
}
impl FromSql for ChecksumName {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        let x: i64 = value.as_i64()?;
        ChecksumName::try_from(x)
            .map_err(|_| FromSqlError::OutOfRange(x))
    }
}
impl ToSql for ChecksumName {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(*self as i64))
    }
}
impl std::convert::TryFrom<i64> for ChecksumName {
    type Error=();
    fn try_from(x: i64) -> Result<Self,Self::Error> {
        match x {
            1 => Ok(Self::SeaHash),
            2 => Ok(Self::XXHash64),
            3 => Ok(Self::XXHash128),
            4 => Ok(Self::XXHash64v3),
            5 => Ok(Self::Blake3),
            6 => Ok(Self::Sha256),
            7 => Ok(Self::Sha512),
            _ => Err(())
        }
    }
}

/// Returns an identifier for a checksum
pub trait ChecksumID {
    fn get_checksum_id(&self) -> &[ChecksumName];
}

/// Contains finalized checksum Data
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub enum ChecksumData {
    SeaHash([u8;8]),
    XXHash64([u8;8]),
    XXHash64v3([u8;8]),
    XXHash128([u8;16]),
    Blake3([u8;32]),
    Sha256([u8;32]),
    Sha512([u8;64]),
}
impl AsRef<[u8]> for ChecksumData {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::SeaHash(x) |
            Self::XXHash64(x) |
            Self::XXHash64v3(x) => x.as_ref(),
            Self::XXHash128(x) => x.as_ref(),
            Self::Blake3(x) |
            Self::Sha256(x) => x.as_ref(),
            Self::Sha512(x) => x.as_ref(),
        }
    }
}
impl ChecksumPower for ChecksumData {
    fn is_strong(&self) -> bool {
        matches!(self, Self::Blake3(_)|Self::Sha256(_)|Self::Sha512(_))
    }

    fn is_weak(&self) -> bool {
        matches!(self, Self::SeaHash(_)|Self::XXHash64(_)|Self::XXHash64v3(_)|Self::XXHash128(_))
    }
}

pub type ChecksumNameSlice = &'static [ChecksumName];

impl ChecksumID for ChecksumData {
    fn get_checksum_id(&self) -> &[ChecksumName] {
        match self {
            Self::SeaHash(_) => &[ChecksumName::SeaHash] as ChecksumNameSlice,
            Self::XXHash64(_) => &[ChecksumName::XXHash64] as ChecksumNameSlice,
            Self::XXHash64v3(_) => &[ChecksumName::XXHash64v3] as ChecksumNameSlice,
            Self::XXHash128(_) => &[ChecksumName::XXHash128] as ChecksumNameSlice,
            Self::Blake3(_) => &[ChecksumName::Blake3] as ChecksumNameSlice,
            Self::Sha256(_) => &[ChecksumName::Sha256] as ChecksumNameSlice,
            Self::Sha512(_) => &[ChecksumName::Sha512] as ChecksumNameSlice,
        }
    }
}

/*
impl std::convert::TryFrom<(i64,&[u8])> for (ChecksumName,ChecksumData) {
    type Error = ();
    fn try_from((id,bytes): (i64,&[u8])) -> Result<Self,Self::Error> {
        let x = ChecksumName::try_from(id)?;
        match x {
            ChecksumName::XXHash64 => {
            }
            ChecksumName::Blake3 => {
                let x: [u8;32] = bytes.try_into().map_err(|_| ())?;
                Ok(
            }
        }
    }
}
*/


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


