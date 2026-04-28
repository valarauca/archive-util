SELECT i.ino, i.dev, p.path
FROM file_hashes fh1
JOIN file_hashes fh2 ON fh1.checksum_id = fh2.checksum_id
JOIN inode i ON i.ino = fh2.ino AND i.dev = fh2.dev
JOIN path_inode_relationship pir ON pir.ino = i.ino AND pir.dev = i.dev
JOIN path p ON p.path_id = pir.path_id
WHERE fh1.ino = ?1
  AND fh1.dev = ?2
  AND (fh2.ino != ?1 OR fh2.dev != ?2)
  AND i.hash_data_dirty = 0;
