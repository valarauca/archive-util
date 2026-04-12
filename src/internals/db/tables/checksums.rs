use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    Transaction,
};

use crate::{
    internals::digest::factory::{ChecksumName,ChecksumData,ChecksumID},
};

/// Information about the status of the hash data.
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
#[repr(i64)]
pub enum HashDataStatus {
    Clean = 0,
    Dirty = 1,
    NotPresent = 2,
}
impl FromSql for HashDataStatus {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        match value.as_i64()? {
            0 => Ok(Self::Clean),
            1 => Ok(Self::Dirty),
            2 => Ok(Self::NotPresent),
            x => Err(FromSqlError::OutOfRange(x)),
        }
    }
}
impl ToSql for HashDataStatus {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(*self as i64))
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

/// Upsert a checksum into the database
pub fn upsert_checksum(t: &Transaction, checksum: &ChecksumData) -> rusqlite::Result<ChecksumPK> {
    let kind = checksum.get_checksum_id()[0] as i64;
    let data = checksum.as_ref();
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
        let pk1 = upsert_checksum(&tx, &hash1).unwrap();
        let hash2 = ChecksumData::XXHash64([2; 8]);
        let pk2 = upsert_checksum(&tx, &hash2).unwrap();
        let hash3 = ChecksumData::Blake3([3; 32]);
        let pk3 = upsert_checksum(&tx, &hash3).unwrap();

        assert_ne!(pk1, pk2);
        assert_ne!(pk1, pk3);
        assert_ne!(pk2, pk3);
    }

    #[test]
    fn test_checksum_data_round_trip_seahash() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::SeaHash([0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_xxhash64() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::XXHash64([0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_xxhash128() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::XXHash128([0xaa; 16]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_xxhash64v3() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::XXHash64v3([0xff, 0xee, 0xdd, 0xcc, 0xbb, 0xaa, 0x99, 0x88]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_blake3() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::Blake3([0x42; 32]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_sha256() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::Sha256([0x5a; 32]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_data_round_trip_sha512() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let original = ChecksumData::Sha512([0x7b; 64]);
        let pk = upsert_checksum(&tx, &original).unwrap();

        let retrieved = tx.query_row(
            "SELECT data, kind FROM checksum_data WHERE id = ?1",
            (pk,),
            |row| -> rusqlite::Result<ChecksumData> {
                let name = row.get::<_,ChecksumName>(1)?;
                name.make_data(0, row)
            }
        ).unwrap();

        assert_eq!(retrieved, original);
    }

    #[test]
    fn test_checksum_linked_to_file() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        tx.execute(
            "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
            (),
        ).unwrap();

        tx.execute(
            "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
            (),
        ).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let pk = upsert_checksum(&tx, &checksum).unwrap();

        tx.execute(
            "INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 1)",
            (pk,),
        ).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE checksum_id = ?1",
            (pk,),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_multiple_files_same_checksum() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        tx.execute(
            "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
            (),
        ).unwrap();

        tx.execute(
            "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
            (),
        ).unwrap();

        tx.execute(
            "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (2, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
            (),
        ).unwrap();

        let checksum = ChecksumData::XXHash64([1, 2, 3, 4, 5, 6, 7, 8]);
        let pk = upsert_checksum(&tx, &checksum).unwrap();

        tx.execute(
            "INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 1)",
            (pk,),
        ).unwrap();

        tx.execute(
            "INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 2)",
            (pk,),
        ).unwrap();

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE checksum_id = ?1",
            (pk,),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn test_checksum_cascade_delete() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        tx.execute(
            "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
            (),
        ).unwrap();

        tx.execute(
            "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (1, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
            (),
        ).unwrap();

        let checksum = ChecksumData::Blake3([42; 32]);
        let pk = upsert_checksum(&tx, &checksum).unwrap();

        tx.execute(
            "INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 1)",
            (pk,),
        ).unwrap();

        tx.execute("DELETE FROM checksum_data WHERE id = ?1", (pk,)).unwrap();

        let hash_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE checksum_id = ?1",
            (pk,),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(hash_count, 0);
    }

    #[test]
    fn test_find_duplicate_files_by_checksum() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        tx.execute(
            "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
            (),
        ).unwrap();

        for ino in 1..=5 {
            tx.execute(
                "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, last_updated, hash_data_dirty) VALUES (?1, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 2000000000, 0)",
                (ino,),
            ).unwrap();
        }

        let dup_checksum = ChecksumData::XXHash64([0xaa; 8]);
        let unique_checksum = ChecksumData::Blake3([0xbb; 32]);

        let dup_pk = upsert_checksum(&tx, &dup_checksum).unwrap();
        let unique_pk = upsert_checksum(&tx, &unique_checksum).unwrap();

        tx.execute("INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 1)", (dup_pk,)).unwrap();
        tx.execute("INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 2)", (dup_pk,)).unwrap();
        tx.execute("INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 3)", (dup_pk,)).unwrap();
        tx.execute("INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 4)", (unique_pk,)).unwrap();
        tx.execute("INSERT INTO file_hashes (checksum_id, dev, ino) VALUES (?1, 100, 5)", (unique_pk,)).unwrap();

        let dup_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM file_hashes WHERE checksum_id = ?1",
            (dup_pk,),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(dup_count, 3);

        let checksums_with_dups: i64 = tx.query_row(
            "SELECT COUNT(*) FROM (SELECT checksum_id FROM file_hashes GROUP BY checksum_id HAVING COUNT(*) > 2)",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(checksums_with_dups, 1);
    }
}
