INSERT INTO symlink_info (own_ino, own_dev, target_ino, target_dev, is_broken, path_data, last_update)
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
ON CONFLICT (own_ino, own_dev) DO UPDATE SET
  target_ino = excluded.target_ino,
  target_dev = excluded.target_dev,
  is_broken = excluded.is_broken,
  path_data = excluded.path_data,
  last_update = excluded.last_update;
