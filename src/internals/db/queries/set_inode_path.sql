insert into path_inode_relationship(path_id, dev, ino)
values (?1, ?2, ?3)
on conflict (path_id, dev, ino) do update set
path_id = ?1,
dev = ?2,
ino = ?3;

