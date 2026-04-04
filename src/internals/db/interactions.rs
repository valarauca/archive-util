use sqlx::{SqlitePool, Result, FromRow};

#[derive(Debug, FromRow)]
pub struct InodeInfo {
    pub ino: i64,
    pub nlink: i64,
    pub uid: i64,
    pub gid: i64,
    pub size: i64,
    pub is_dir: i64,
    pub is_file: i64,
    pub is_symlink: i64,
    pub is_special: i64,
    pub atime: i64,
    pub ctime: i64,
    pub mtime: i64,
}

#[derive(Debug, FromRow)]
pub struct PathInfo {
    pub path: String,
    pub ino: i64,
}

#[derive(Debug, FromRow)]
pub struct ExtentInfo {
    pub start: i64,
    pub size: i64,
    pub is_compressed: i64,
    pub is_encrypted: i64,
    pub is_shared: i64,
    pub is_last: i64,
}

#[derive(Debug, FromRow)]
pub struct PathWithExtent {
    pub path: String,
    pub extent_start: i64,
    pub extent_size: i64,
    pub is_compressed: i64,
    pub is_encrypted: i64,
    pub is_shared: i64,
    pub is_last: i64,
}

/// Inserts or updates an inode and its associated path.
/// Uses upsert semantics - existing entries are updated with new values.
pub async fn insert_inode_and_path(
    pool: &SqlitePool,
    path: &str,
    ino: i64,
    nlink: i64,
    uid: i64,
    gid: i64,
    size: i64,
    is_dir: bool,
    is_file: bool,
    is_symlink: bool,
    is_special: bool,
    atime: i64,
    ctime: i64,
    mtime: i64,
) -> Result<()> {

    sqlx::query(
        "INSERT INTO inode (ino, nlink, uid, gid, size, is_dir, is_file, is_symlink, is_special, atime, ctime, mtime)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(ino) DO UPDATE SET
            nlink = excluded.nlink,
            uid = excluded.uid,
            gid = excluded.gid,
            size = excluded.size,
            is_dir = excluded.is_dir,
            is_file = excluded.is_file,
            is_symlink = excluded.is_symlink,
            is_special = excluded.is_special,
            atime = excluded.atime,
            ctime = excluded.ctime,
            mtime = excluded.mtime"
    )
    .bind(ino)
    .bind(nlink)
    .bind(uid)
    .bind(gid)
    .bind(size)
    .bind(is_dir)
    .bind(is_file)
    .bind(is_symlink)
    .bind(is_special)
    .bind(atime)
    .bind(ctime)
    .bind(mtime)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO path (path, ino) VALUES (?, ?)
         ON CONFLICT(path) DO UPDATE SET ino = excluded.ino"
    )
    .bind(path)
    .bind(ino)
    .execute(pool)
    .await?;

    Ok(())
}

/// Inserts extent with twox hash and creates junction table entries.
/// All operations are atomic within a transaction.
pub async fn insert_extent_with_twox(
    pool: &SqlitePool,
    ino: i64,
    extent_start: i64,
    extent_size: i64,
    is_compressed: bool,
    is_encrypted: bool,
    is_shared: bool,
    is_last: bool,
    twox_hash: i64,
) -> Result<()> {

    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO extent (start, size, is_compressed, is_encrypted, is_shared, is_last)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(start) DO UPDATE SET
            size = excluded.size,
            is_compressed = excluded.is_compressed,
            is_encrypted = excluded.is_encrypted,
            is_shared = excluded.is_shared,
            is_last = excluded.is_last"
    )
    .bind(extent_start)
    .bind(extent_size)
    .bind(is_compressed)
    .bind(is_encrypted)
    .bind(is_shared)
    .bind(is_last)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO twox (hash) VALUES (?)
         ON CONFLICT(hash) DO NOTHING"
    )
    .bind(twox_hash)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO extent_inode (extent_start, ino) VALUES (?, ?)
         ON CONFLICT(extent_start, ino) DO NOTHING"
    )
    .bind(extent_start)
    .bind(ino)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO extent_twox (extent_start, twox_hash) VALUES (?, ?)
         ON CONFLICT(extent_start, twox_hash) DO NOTHING"
    )
    .bind(extent_start)
    .bind(twox_hash)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO inode_twox (ino, twox_hash) VALUES (?, ?)
         ON CONFLICT(ino, twox_hash) DO NOTHING"
    )
    .bind(ino)
    .bind(twox_hash)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

/// Inserts extent with blake3 hash and creates junction table entries.
/// Returns the blake3_id for the inserted or existing hash.
/// All operations are atomic within a transaction.
pub async fn insert_extent_with_blake3(
    pool: &SqlitePool,
    ino: i64,
    extent_start: i64,
    extent_size: i64,
    is_compressed: bool,
    is_encrypted: bool,
    is_shared: bool,
    is_last: bool,
    blake3_hash: &[u8],
) -> Result<i64> {

    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO extent (start, size, is_compressed, is_encrypted, is_shared, is_last)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(start) DO UPDATE SET
            size = excluded.size,
            is_compressed = excluded.is_compressed,
            is_encrypted = excluded.is_encrypted,
            is_shared = excluded.is_shared,
            is_last = excluded.is_last"
    )
    .bind(extent_start)
    .bind(extent_size)
    .bind(is_compressed)
    .bind(is_encrypted)
    .bind(is_shared)
    .bind(is_last)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO blake3 (hash) VALUES (?)
         ON CONFLICT(hash) DO NOTHING"
    )
    .bind(blake3_hash)
    .execute(&mut *tx)
    .await?;

    let blake3_id: i64 = sqlx::query_scalar(
        "SELECT id FROM blake3 WHERE hash = ?"
    )
    .bind(blake3_hash)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO extent_inode (extent_start, ino) VALUES (?, ?)
         ON CONFLICT(extent_start, ino) DO NOTHING"
    )
    .bind(extent_start)
    .bind(ino)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO extent_blake3 (extent_start, blake3_id) VALUES (?, ?)
         ON CONFLICT(extent_start, blake3_id) DO NOTHING"
    )
    .bind(extent_start)
    .bind(blake3_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO inode_blake3 (ino, blake3_id) VALUES (?, ?)
         ON CONFLICT(ino, blake3_id) DO NOTHING"
    )
    .bind(ino)
    .bind(blake3_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(blake3_id)
}

/// Looks up inode information by file path.
/// Returns None if the path does not exist.
pub async fn lookup_inode_by_path(pool: &SqlitePool, path: &str) -> Result<Option<InodeInfo>> {
    let result = sqlx::query_as::<_, InodeInfo>(
        "SELECT i.ino, i.nlink, i.uid, i.gid, i.size, i.is_dir, i.is_file,
                i.is_symlink, i.is_special, i.atime, i.ctime, i.mtime
         FROM inode i
         INNER JOIN path p ON i.ino = p.ino
         WHERE p.path = ?"
    )
    .bind(path)
    .fetch_optional(pool)
    .await?;

    Ok(result)
}

/// Returns all paths whose inodes have the specified size.
pub async fn lookup_paths_by_size(pool: &SqlitePool, size: i64) -> Result<Vec<PathInfo>> {
    let results = sqlx::query_as::<_, PathInfo>(
        "SELECT p.path, p.ino
         FROM path p
         INNER JOIN inode i ON p.ino = i.ino
         WHERE i.size = ?"
    )
    .bind(size)
    .fetch_all(pool)
    .await?;

    Ok(results)
}

/// Returns all paths whose inodes have the specified twox hash.
pub async fn lookup_paths_by_twox(pool: &SqlitePool, twox_hash: i64) -> Result<Vec<PathInfo>> {
    let results = sqlx::query_as::<_, PathInfo>(
        "SELECT p.path, p.ino
         FROM path p
         INNER JOIN inode_twox it ON p.ino = it.ino
         WHERE it.twox_hash = ?"
    )
    .bind(twox_hash)
    .fetch_all(pool)
    .await?;

    Ok(results)
}

/// Returns all paths whose inodes have the specified blake3 hash id.
pub async fn lookup_paths_by_blake3(pool: &SqlitePool, blake3_id: i64) -> Result<Vec<PathInfo>> {
    let results = sqlx::query_as::<_, PathInfo>(
        "SELECT p.path, p.ino
         FROM path p
         INNER JOIN inode_blake3 ib ON p.ino = ib.ino
         WHERE ib.blake3_id = ?"
    )
    .bind(blake3_id)
    .fetch_all(pool)
    .await?;

    Ok(results)
}

/// Returns paths and extent information for files matching both twox hash and size.
pub async fn lookup_paths_extents_by_twox_and_size(
    pool: &SqlitePool,
    twox_hash: i64,
    size: i64,
) -> Result<Vec<PathWithExtent>> {
    let results = sqlx::query_as::<_, PathWithExtent>(
        "SELECT p.path, e.start as extent_start, e.size as extent_size,
                e.is_compressed, e.is_encrypted, e.is_shared, e.is_last
         FROM path p
         INNER JOIN inode i ON p.ino = i.ino
         INNER JOIN extent_inode ei ON i.ino = ei.ino
         INNER JOIN extent e ON ei.extent_start = e.start
         INNER JOIN extent_twox et ON e.start = et.extent_start
         WHERE et.twox_hash = ? AND i.size = ?"
    )
    .bind(twox_hash)
    .bind(size)
    .fetch_all(pool)
    .await?;

    Ok(results)
}

/// Returns paths and extent information for files matching blake3 hash, twox hash, and size.
pub async fn lookup_paths_extents_by_blake3_twox_and_size(
    pool: &SqlitePool,
    blake3_id: i64,
    twox_hash: i64,
    size: i64,
) -> Result<Vec<PathWithExtent>> {
    let results = sqlx::query_as::<_, PathWithExtent>(
        "SELECT DISTINCT p.path, e.start as extent_start, e.size as extent_size,
                e.is_compressed, e.is_encrypted, e.is_shared, e.is_last
         FROM path p
         INNER JOIN inode i ON p.ino = i.ino
         INNER JOIN extent_inode ei ON i.ino = ei.ino
         INNER JOIN extent e ON ei.extent_start = e.start
         INNER JOIN extent_blake3 eb ON e.start = eb.extent_start
         INNER JOIN extent_twox et ON e.start = et.extent_start
         WHERE eb.blake3_id = ? AND et.twox_hash = ? AND i.size = ?"
    )
    .bind(blake3_id)
    .bind(twox_hash)
    .bind(size)
    .fetch_all(pool)
    .await?;

    Ok(results)
}

/// Deletes a path and cascades deletion if it's the only reference to its inode.
/// When an inode has no remaining paths, it and its orphaned extents are deleted.
/// Returns the number of paths deleted (0 if path doesn't exist, 1 if deleted).
pub async fn delete_path_cascade(pool: &SqlitePool, path: &str) -> Result<u64> {
    let mut tx = pool.begin().await?;

    let ino_opt: Option<i64> = sqlx::query_scalar(
        "SELECT ino FROM path WHERE path = ?"
    )
    .bind(path)
    .fetch_optional(&mut *tx)
    .await?;

    let ino = match ino_opt {
        Some(i) => i,
        None => return Ok(0),
    };

    sqlx::query("DELETE FROM path WHERE path = ?")
        .bind(path)
        .execute(&mut *tx)
        .await?;

    let path_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM path WHERE ino = ?"
    )
    .bind(ino)
    .fetch_one(&mut *tx)
    .await?;

    if path_count == 0 {
        let extent_starts: Vec<i64> = sqlx::query_scalar(
            "SELECT extent_start FROM extent_inode WHERE ino = ?"
        )
        .bind(ino)
        .fetch_all(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM inode WHERE ino = ?")
            .bind(ino)
            .execute(&mut *tx)
            .await?;

        for extent_start in extent_starts {
            let extent_inode_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM extent_inode WHERE extent_start = ?"
            )
            .bind(extent_start)
            .fetch_one(&mut *tx)
            .await?;

            if extent_inode_count == 0 {
                sqlx::query("DELETE FROM extent WHERE start = ?")
                    .bind(extent_start)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }

    tx.commit().await?;
    Ok(1)
}

/// Creates or updates a path to point to an existing inode, creating a hardlink.
/// Updates the target inode's nlink count to reflect the current number of paths.
pub async fn mark_hardlink(pool: &SqlitePool, path: &str, target_ino: i64) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO path (path, ino) VALUES (?, ?)
         ON CONFLICT(path) DO UPDATE SET ino = excluded.ino"
    )
    .bind(path)
    .bind(target_ino)
    .execute(&mut *tx)
    .await?;

    let nlink: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM path WHERE ino = ?"
    )
    .bind(target_ino)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE inode SET nlink = ? WHERE ino = ?"
    )
    .bind(nlink)
    .bind(target_ino)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_test_db() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .expect("Failed to create test database");

        sqlx::query(include_str!("scheme.sqlite"))
            .execute(&pool)
            .await
            .expect("Failed to create schema");

        pool
    }

    #[tokio::test]
    async fn test_insert_and_lookup_inode() {
        let pool = setup_test_db().await;

        insert_inode_and_path(
            &pool,
            "/test/file.txt",
            1,
            1,
            1000,
            1000,
            4096,
            false,
            true,
            false,
            false,
            1000,
            2000,
            3000,
        )
        .await
        .expect("Insert failed");

        let result = lookup_inode_by_path(&pool, "/test/file.txt")
            .await
            .expect("Lookup failed");

        assert!(result.is_some());
        let inode = result.unwrap();
        assert_eq!(inode.ino, 1);
        assert_eq!(inode.size, 4096);
        assert_eq!(inode.is_file, 1);
    }

    #[tokio::test]
    async fn test_lookup_paths_by_size() {
        let pool = setup_test_db().await;

        insert_inode_and_path(&pool, "/file1.txt", 1, 1, 1000, 1000, 1024, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();
        insert_inode_and_path(&pool, "/file2.txt", 2, 1, 1000, 1000, 1024, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();
        insert_inode_and_path(&pool, "/file3.txt", 3, 1, 1000, 1000, 2048, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();

        let results = lookup_paths_by_size(&pool, 1024)
            .await
            .expect("Lookup failed");

        assert_eq!(results.len(), 2);
    }

    #[tokio::test]
    async fn test_insert_extent_with_blake3() {
        let pool = setup_test_db().await;

        insert_inode_and_path(&pool, "/test.txt", 1, 1, 1000, 1000, 4096, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();

        let hash = b"test_blake3_hash_32_bytes_long!!";
        let blake3_id = insert_extent_with_blake3(&pool, 1, 0, 4096, false, false, false, true, hash)
            .await
            .expect("Insert failed");

        assert!(blake3_id > 0);

        let blake3_id2 = insert_extent_with_blake3(&pool, 1, 0, 4096, false, false, false, true, hash)
            .await
            .expect("Insert failed");

        assert_eq!(blake3_id, blake3_id2);
    }

    #[tokio::test]
    async fn test_delete_path_cascade() {
        let pool = setup_test_db().await;

        insert_inode_and_path(&pool, "/test.txt", 1, 1, 1000, 1000, 4096, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();

        let deleted = delete_path_cascade(&pool, "/test.txt")
            .await
            .expect("Delete failed");

        assert_eq!(deleted, 1);

        let result = lookup_inode_by_path(&pool, "/test.txt")
            .await
            .expect("Lookup failed");

        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_mark_hardlink() {
        let pool = setup_test_db().await;

        insert_inode_and_path(&pool, "/original.txt", 1, 1, 1000, 1000, 4096, false, true, false, false, 1, 2, 3)
            .await
            .unwrap();

        mark_hardlink(&pool, "/hardlink.txt", 1)
            .await
            .expect("Hardlink failed");

        let result1 = lookup_inode_by_path(&pool, "/original.txt")
            .await
            .expect("Lookup failed");
        let result2 = lookup_inode_by_path(&pool, "/hardlink.txt")
            .await
            .expect("Lookup failed");

        assert!(result1.is_some());
        assert!(result2.is_some());
        assert_eq!(result1.unwrap().ino, result2.unwrap().ino);
    }
}
