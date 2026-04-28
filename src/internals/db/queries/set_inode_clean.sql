UPDATE inode
SET hash_data_dirty = CASE
      WHEN EXISTS (
        SELECT 1 FROM extent_relationship
        WHERE extent_relationship.ino = ?1 AND extent_relationship.dev = ?2
        LIMIT 1
      ) OR EXISTS (
        SELECT 1 FROM file_hashes
        WHERE file_hashes.ino = ?1 AND file_hashes.dev = ?2
        LIMIT 1
      ) THEN 0
      ELSE 2
    END
WHERE ino = ?1 AND dev = ?2;

