insert into file_hashes(checksum_id,dev,ino)
values (?1, ?2, ?3)
on conflict (checksum_id, dev, ino) do update set
checksum_id = ?1,
dev = ?2,
ino = ?3;

