insert into extent_relationship(extent_start,dev,ino,logical_start,logical_end)
values (?1, ?2, ?3, ?4, ?5)
on conflict (extent_start, dev, ino) do update set
  logical_start = ?4,
  logical_end = ?5;
