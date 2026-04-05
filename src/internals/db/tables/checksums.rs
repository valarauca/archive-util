use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    params,
    Transaction,
};
use super::BoxedErr;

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

impl FromSql for ChecksumData {
    fn column_result(_value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        Err(FromSqlError::InvalidType)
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

pub fn upsert_checksum(t: &Transaction, checksum: &ChecksumData) -> Result<ChecksumPK, BoxedErr> {
    let kind = checksum.kind();
    let data = checksum.data();

    let id: i64 = t.query_row(
        "insert into checksum_data (kind, data) values (?1, ?2) on conflict(kind, data) do update set kind = kind returning id",
        params![kind, data],
        |row| row.get(0)
    )?;

    Ok(ChecksumPK(id))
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

        let hash = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let pk1 = upsert_checksum(&tx, &hash).unwrap();
        let pk2 = upsert_checksum(&tx, &hash).unwrap();

        assert_eq!(pk1, pk2);
    }

    #[test]
    fn test_upsert_blake3() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let hash = ChecksumData::Blake3([42; 32]);
        let pk1 = upsert_checksum(&tx, &hash).unwrap();
        let pk2 = upsert_checksum(&tx, &hash).unwrap();

        assert_eq!(pk1, pk2);
    }

    #[test]
    fn test_different_hashes_different_pks() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let hash1 = ChecksumData::XXHash64([1; 8]);
        let hash2 = ChecksumData::XXHash64([2; 8]);
        let hash3 = ChecksumData::Blake3([3; 32]);

        let pk1 = upsert_checksum(&tx, &hash1).unwrap();
        let pk2 = upsert_checksum(&tx, &hash2).unwrap();
        let pk3 = upsert_checksum(&tx, &hash3).unwrap();

        assert_ne!(pk1, pk2);
        assert_ne!(pk1, pk3);
        assert_ne!(pk2, pk3);
    }
}
