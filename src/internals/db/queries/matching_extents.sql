SELECT p.path
FROM extent_relationship er_target
JOIN extent_relationship er_match
  ON  er_match.extent_start = er_target.extent_start
  AND er_match.dev           = er_target.dev
  AND er_match.sequence_id   = er_target.sequence_id
  AND er_match.ino          <> er_target.ino
JOIN extent e
  ON  e.start = er_match.extent_start
  AND e.dev   = er_match.dev
  AND e.is_shared = 1
JOIN inode i_match
  ON  i_match.ino = er_match.ino
  AND i_match.dev = er_match.dev
  AND i_match.hash_data_dirty = 0
JOIN path_inode_relationship pir
  ON  pir.ino = er_match.ino
  AND pir.dev = er_match.dev
JOIN path p ON p.path_id = pir.path_id
WHERE er_target.ino = ?1
  AND er_target.dev = ?2
GROUP BY er_match.ino, er_match.dev
HAVING COUNT(*) = (
    SELECT total_extents FROM extent_relationship
    WHERE ino = ?1 AND dev = ?2
    LIMIT 1
);
