use rusqlite::{
    types::{ToSqlOutput, FromSql, FromSqlError, ValueRef, ToSql},
    Transaction,
};


#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug,Hash)]
pub struct PathPK(i64);
impl FromSql for PathPK {
    fn column_result(value: ValueRef<'_>) -> Result<Self, FromSqlError> {
        value.as_i64().map(PathPK)
    }
}
impl ToSql for PathPK {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>, rusqlite::Error> {
        Ok(ToSqlOutput::from(self.0))
    }
}

/// Upsert a path into the database
pub fn upsert_path(tx: &Transaction, path: &str) -> rusqlite::Result<PathPK> {
    tx.query_row(
        include_str!("../queries/upsert_path.sql"),
        (path,),
        |row| row.get::<_,PathPK>(0)
    )
}

/// Remove a specific path from the database by its path string
pub fn delete_path(tx: &Transaction, path: &str) -> rusqlite::Result<bool> {
    match tx.execute(include_str!("../queries/delete_path.sql"), (path,)) {
        Ok(0) => Ok(false),
        Ok(_) => Ok(true),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Remove paths which do not map to an inode
pub fn clean_paths(t: &Transaction) -> rusqlite::Result<usize> {
    t.execute("delete from path where path_id not in (select path_id from path_inode_relationship )", ())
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
    fn test_upsert_path_basic() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let pk1 = upsert_path(&tx, "/home/test/file.txt").unwrap();
        let pk2 = upsert_path(&tx, "/home/test/file.txt").unwrap();

        assert_eq!(pk1, pk2);
    }

    #[test]
    fn test_upsert_different_paths() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let pk1 = upsert_path(&tx, "/home/test/file1.txt").unwrap();
        let pk2 = upsert_path(&tx, "/home/test/file2.txt").unwrap();

        assert_ne!(pk1, pk2);
    }

    #[test]
    fn test_clean_paths_removes_orphans() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        upsert_path(&tx, "/home/test/orphan1.txt").unwrap();
        upsert_path(&tx, "/home/test/orphan2.txt").unwrap();

        let initial_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(initial_count, 2);

        let removed = clean_paths(&tx).unwrap();
        assert_eq!(removed, 2);

        let final_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(final_count, 0);
    }

    #[test]
    fn test_clean_paths_preserves_linked() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        tx.execute(
            "INSERT INTO fs (dev, magic, block_size, blocks_used, blocks_free, blocks_total, inodes_used, inodes_free, supports_reflink, supports_fieclone, flags) VALUES (100, 0xef53, 4096, 1000, 500, 1500, 100, 50, 0, 0, 0)",
            (),
        ).unwrap();

        tx.execute(
            "INSERT INTO inode (ino, dev, nlink, uid, gid, size, is_dir, is_file, is_symlink, atime, ctime, mtime, hash_data_dirty) VALUES (1, 100, 1, 1000, 1000, 1024, 0, 1, 0, 1000000000, 1000000000, 1000000000, 0)",
            (),
        ).unwrap();

        let linked_pk = upsert_path(&tx, "/home/test/linked.txt").unwrap();
        upsert_path(&tx, "/home/test/orphan.txt").unwrap();

        tx.execute(
            "INSERT INTO path_inode_relationship (path_id, ino, dev) VALUES (?1, 1, 100)",
            (linked_pk,),
        ).unwrap();

        let removed = clean_paths(&tx).unwrap();
        assert_eq!(removed, 1);

        let linked_exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path WHERE path = '/home/test/linked.txt'",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(linked_exists, 1);

        let orphan_exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path WHERE path = '/home/test/orphan.txt'",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(orphan_exists, 0);
    }

    #[test]
    fn test_path_uniqueness() {
        let conn = setup_db();
        let tx = conn.unchecked_transaction().unwrap();

        let pk1 = upsert_path(&tx, "/unique/path.txt").unwrap();
        let pk2 = upsert_path(&tx, "/unique/path.txt").unwrap();
        let pk3 = upsert_path(&tx, "/unique/path.txt").unwrap();

        assert_eq!(pk1, pk2);
        assert_eq!(pk2, pk3);

        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM path WHERE path = '/unique/path.txt'",
            (),
            |row| row.get(0),
        ).unwrap();
        assert_eq!(count, 1);
    }
}
