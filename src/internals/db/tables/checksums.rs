use std::{
    borrow::Cow,
    convert::TryFrom,
};
use sqlx::{
    sqlite::{Sqlite,SqliteArgumentValue,SqliteValueRef},
    encode::{Encode,IsNull},
    decode::Decode,
};
use super::BoxedErr;

/// Stores checksum data
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub enum ChecksumData {
    XXHash64([u8;8]),
    Blake3([u8;32]),
}
impl<'q> Encode<'q,Sqlite> for &'q ChecksumData {
    fn encode_by_ref(&self, buf: &mut Vec<SqliteArgumentValue<'q>>) -> Result<IsNull,BoxedErr> {
        let (id, slice): (i64,&'q [u8]) = match self {
            ChecksumData::XXHash64(inner) => {
                (1i64, inner.as_ref())
            }
            ChecksumData::Blake3(inner) => {
                (2i64, inner.as_ref())
            }
        };
        buf.push(SqliteArgumentValue::Int64(id));
        buf.push(SqliteArgumentValue::Blob(Cow::from(slice)));
        Ok(IsNull::No)
    }
}

type IntoChecksum<'a> = (i64,Cow<'a,[u8]>);

impl TryFrom<IntoChecksum<'_>> for ChecksumData {
    type Error = BoxedErr;
    fn try_from(c: IntoChecksum<'_>) -> Result<Self,Self::Error> {
        match (c.0,c.1.as_ref().len()) {
            (1,8) => Ok(ChecksumData::XXHash64(c.1.as_ref().try_into().map_err(|e| Box::new(e))?)),
            (1,x) => Err(BoxedErr::from(format!("hash length is incorrect, 1=XXHASH64, so hash should be 8 bytes,but obvserved: '{:?}'", x))),
            (2,32) => Ok(ChecksumData::Blake3(c.1.as_ref().try_into().map_err(|e| Box::new(e))?)),
            (2,x) => Err(BoxedErr::from(format!("hash length is incorrect, 2=BLAKE3, so hash should be 32 bytes,but obvserved: '{:?}'", x))),
            (x,_) => Err(BoxedErr::from(format!("unknown hash of type: '{}'", x))),
        }
    }
}


#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ChecksumPK(i64);
impl<'q> Encode<'q,Sqlite> for ChecksumPK {
    fn encode_by_ref(&self, buf: &mut Vec<SqliteArgumentValue<'q>>) -> Result<IsNull,BoxedErr> {
        buf.push(SqliteArgumentValue::Int64(self.0));
        Ok(IsNull::No)
    }
}
impl<'r> Decode<'r,Sqlite> for ChecksumPK {
    fn decode(value: SqliteValueRef<'r>) -> Result<Self,BoxedErr> {
        Ok(ChecksumPK(<i64 as Decode<'r,Sqlite>>::decode(value)?))
    }
}

pub async fn upsert_checksum(t: &mut sqlx::SqliteTransaction<'_>, checksum: &ChecksumData) -> Result<ChecksumPK,BoxedErr> {
    let ck = sqlx::query_as!(checksum, "insert into checksum_data (?1, ?2) on conflict do update set kind ?1 returning id")
        .fetch_one(t)
        .await?;
    Ok(ck)
}
