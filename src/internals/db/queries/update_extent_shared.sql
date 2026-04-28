UPDATE extent SET is_shared = 1
WHERE start IN (
  SELECT extent_start FROM extent_relationship
  WHERE ino = ?1 AND dev = ?2
);
