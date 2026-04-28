insert into inode(ino,dev,nlink,uid,gid,size,is_dir,is_file,is_symlink,atime,ctime,mtime,hash_data_dirty)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 2)
on conflict (ino,dev) do update set
  nlink = ?3,
  uid = ?4,
  gid = ?5,
  size = ?6,
  is_dir = ?7,
  is_file = ?8,
  is_symlink = ?9,
  atime = ?10,
  ctime = ?11,
  mtime = ?12,
  hash_data_dirty = CASE
    WHEN hash_data_dirty = 1 OR hash_data_dirty = 2 THEN
      hash_data_dirty
    ELSE
      CASE
        WHEN size = ?6 AND mtime = ?12 AND ctime = ?11 AND is_file = ?8 AND is_dir = ?7 THEN
          hash_data_dirty
        ELSE
          CASE
            WHEN EXISTS (
              SELECT 1 FROM extent_relationship
              WHERE extent_relationship.ino = ?1 AND extent_relationship.dev = ?2
              LIMIT 1
            ) OR EXISTS (
              SELECT 1 FROM file_hashes
              WHERE file_hashes.ino = ?1 AND file_hashes.dev = ?2
              LIMIT 1
            ) THEN 1
            ELSE 2
          END
      END
  END
returning hash_data_dirty;
