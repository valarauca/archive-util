use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    Transaction,
    Statement,
};

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[repr(i64)]
pub enum ChecksumKind {
    XXHash64 = 1,
    Blake3 = 2,
}
impl ToSql for ChecksumKind {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(*self as i64))
    }
}

/// Stores checksum data
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub enum ChecksumData {
    XXHash64([u8;8]),
    Blake3([u8;32]),
}
impl ChecksumData {
    fn kind(&self) -> i64 {
        match self {
            ChecksumData::XXHash64(_) => 1,
            ChecksumData::Blake3(_) => 2,
        }
    }

    fn data(&self) -> &[u8] {
        match self {
            ChecksumData::XXHash64(inner) => inner.as_ref(),
            ChecksumData::Blake3(inner) => inner.as_ref(),
        }
    }
}
impl std::convert::TryFrom<&rusqlite::Row<'_>> for ChecksumData {
    type Error = rusqlite::Error;
    fn try_from(r: &rusqlite::Row<'_>) -> Result<Self,Self::Error> {
        match r.get::<_,i64>("checksum_kind")? {
            1 => {
                Ok(ChecksumData::XXHash64(r.get::<_,[u8;8]>("checksum_data")?))
            }
            2 => {
                Ok(ChecksumData::Blake3(r.get::<_,[u8;32]>("checksum_data")?))
            }
            y => {
                Err(rusqlite::Error::FromSqlConversionFailure(0,rusqlite::types::Type::Integer, format!("checksum_kind = {} is nonsense", y).into()))
            }
        }
    }
}

#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct ChecksumPK(i64);
impl FromSql for ChecksumPK {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(ChecksumPK)
    }
}
impl ToSql for ChecksumPK {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(self.0))
    }
}

pub struct UpsertChecksum<'a>(Statement<'a>);
impl<'a> UpsertChecksum<'a> {
    pub fn new(tx: &'a Transaction) -> rusqlite::Result<Self> {
        Ok(Self(tx.prepare("insert into checksum_data (kind, data) values (?1, ?2) on conflict(kind, data) do update set kind = kind returning id")?))
    }
    pub fn exec(&mut self, checksum: &ChecksumData) -> rusqlite::Result<ChecksumPK> {
        self.0.clear_bindings();
        let kind = checksum.kind();
        let data = checksum.data();
        self.0.query_one((kind,data,), |row| row.get::<_,ChecksumPK>(0))
    }
}

pub fn upsert_checksum(t: &Transaction, checksum: &ChecksumData) -> rusqlite::Result<ChecksumPK> {
    let kind = checksum.kind();
    let data = checksum.data();
    t.query_row(
        "insert into checksum_data (kind, data) values (?1, ?2) on conflict(kind, data) do update set kind = kind returning id",
        (kind, data,),
        |row| row.get::<usize,ChecksumPK>(0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("../schema.sql")).unwrap();
        conn
    }

    #[test]
    fn test_upsert_xxhash64() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        let mut action = UpsertChecksum::new(&tx).unwrap();

        let hash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let pk1 = action.exec(&hash).unwrap();
        let pk2 = action.exec(&hash).unwrap();

        assert_eq!(pk1, pk2);
    }

    #[test]
    fn test_upsert_blake3() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        let mut action = UpsertChecksum::new(&tx).unwrap();

        let hash = ChecksumData::Blake3([42; 32]);
        let pk1 = action.exec(&hash).unwrap();
        let pk2 = action.exec(&hash).unwrap();

        assert_eq!(pk1, pk2);
    }

    #[test]
    fn test_different_hashes_different_pks() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();
        let mut action = UpsertChecksum::new(&tx).unwrap();

        let hash1 = ChecksumData::XXHash64([1; 8]);
        let pk1 = action.exec(&hash1).unwrap();
        let hash2 = ChecksumData::XXHash64([2; 8]);
        let pk2 = action.exec(&hash2).unwrap();
        let hash3 = ChecksumData::Blake3([3; 32]);
        let pk3 = action.exec(&hash3).unwrap();

        assert_ne!(pk1, pk2);
        assert_ne!(pk1, pk3);
        assert_ne!(pk2, pk3);
    }
}
