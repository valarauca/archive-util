insert into extent_hashes(checksum_id,extent_start,dev)
values (?1, ?2, ?3)
on conflict (checksum_id, extent_start, dev) do update set
  checksum_id = ?1,
  extent_start = ?2,
  dev = ?3;
