
use rusqlite::{
    Transaction,
    Row,
    Result,
};

/// Stores checksum data
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub enum ChecksumData {
    XXHash64([u8;8]),
    Blake3([u8;32]),
}
impl ChecksumData {
    
    /// Get interior checksum kind
    pub fn get_kind(&self) -> ChecksumKind {
        match self {
            Self::XXHash64(_) => ChecksumKind::XXHash64,
            Self::Blake3(_) => ChecksumKind::Blake3,
        }
    }
}
impl AsRef<[u8]> for ChecksumData {
    fn as_ref(&self) -> &[u8] {
        match self {
            &Self::XXHash64(ref arg) => arg,
            &Self::Blake3(ref arg) => arg,
        }
    }
}

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[repr(u32)]
pub enum ChecksumKind {
    XXHash64 = 1,
    Blake3 = 2,
}
impl std::convert::TryFrom<u32> for ChecksumKind {
    type Error = ();
    fn try_from(x: u32) -> Result<Self,Self::Error> {
        match x {
            1 => Ok(Self::XXHash64),
            2 => Ok(Self::Blake3),
            _ => Err(()),
        }
    }
}

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ChecksumPK(i64);

pub fn upsert_checksum(t: &mut Transaction, checksum: &ChecksumData) -> Result<ChecksumPK> {
    const QUERY: &'static str = r#"insert into checksum_data (?1, ?2) on conflict do update set kind=?1 returning id;"#;
    let kind = checksum.get_kind() as u32;
    let slice = checksum.as_ref();
    t.query_row(QUERY, (&kind,&slice), |r: &Row| -> rusqlite::Result<ChecksumPK> {
        Ok(ChecksumPK(r.get(0)?))
    })
}
