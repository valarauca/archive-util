SELECT c.data, c.kind
FROM file_hashes AS f
JOIN checksum_data AS c ON c.id = f.checksum_id
WHERE f.dev = ?1
  AND f.ino = ?2
  AND c.kind = ?3;

