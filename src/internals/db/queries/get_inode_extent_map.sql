SELECT er.extent_start, er.logical_start, er.logical_end, er.sequence_id, e.logical_length, e.is_shared
FROM extent_relationship er
JOIN extent e ON e.start = er.extent_start AND e.dev = er.dev
WHERE er.ino = ?1 AND er.dev = ?2
ORDER BY er.sequence_id ASC;
