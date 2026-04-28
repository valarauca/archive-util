SELECT DISTINCT i1.ino AS ino1, i1.dev AS dev1, i2.ino AS ino2, i2.dev AS dev2, i1.size
FROM inode i1
JOIN inode i2 ON i1.size = i2.size AND i1.dev = i2.dev AND i1.ino < i2.ino
WHERE i1.hash_data_dirty = 0
  AND i2.hash_data_dirty = 0
  AND i1.is_file = 1
  AND i2.is_file = 1
  AND EXISTS (SELECT 1 FROM extent_relationship WHERE ino = i1.ino AND dev = i1.dev)
  AND EXISTS (SELECT 1 FROM extent_relationship WHERE ino = i2.ino AND dev = i2.dev);
