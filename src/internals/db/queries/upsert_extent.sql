insert into extent(start,dev,logical_length,is_aligned,is_compressed,is_encrypted,is_shared,is_last)
values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
on conflict (start,dev) do update set
  logical_length = ?3,
  is_aligned = ?4,
  is_compressed = ?5,
  is_encrypted = ?6,
  is_shared = ?7,
  is_last = ?8;
