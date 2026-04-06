PRAGMA foreign_keys = ON;


create table IF NOT EXISTS fs (
  dev integer not null primary key,
  magic integer not null,
  block_size integer not null,
  blocks_used integer not null,
  blocks_free integer not null,
  blocks_total integer not null,
  inodes_used integer not null,
  inodes_free integer not null,
  supports_reflink integer not null check (supports_reflink in (0,1)),
  supports_fieclone integer not null check (supports_fieclone in (0,1)),
  flags integer not null
);

-- Holds information on inodes
CREATE TABLE IF NOT EXISTS inode (
    ino INTEGER NOT NULL,
    dev integer not null references fs(dev) on delete cascade,
    nlink integer not null,
    uid integer not null,
    gid integer not null,
    size integer not null,
    is_dir integer not null check (is_dir in (0,1)),
    is_file integer not null check (is_file in (0,1)),
    is_symlink integer not null check (is_symlink IN (0,1)),
    atime integer not null,
    ctime integer not null,
    mtime integer not null,
    
    -- last time this program updated this data
    last_updated integer not null,
    hash_data_dirty integer check (hash_data_dirty in (0,1,2)),
    
    PRIMARY KEY (ino,dev)
);
CREATE INDEX IF NOT EXISTS inode_number_lookup ON inode(ino);
CREATE INDEX IF NOT EXISTS ino_size_lookup ON inode(size);

-- Purely stores path information
CREATE TABLE IF NOT EXISTS path (
  path_id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
  path TEXT NOT NULL UNIQUE
);

-- M:N relationship for path to inode, as hardlinks exist
create table if not exists path_inode_relationship (
  path_id integer not null references path(path_id) on delete cascade,
  ino integer not null,
  dev integer not null references fs(dev) on delete cascade,
  foreign key (ino,dev) references inode(ino,dev) on delete cascade,
  unique (path_id, ino, dev)
);


-- Tracks information about the physical extents
-- this information is exposed by the linux ioctl(FIEMAP)
-- this permits us to use physical starting locations on storage medium as a representation of uniquness
CREATE TABLE IF NOT EXISTS extent (
  start integer not null,
  dev integer not null references fs(dev) on delete cascade,
  logical_length integer not null,
  is_compressed integer not null check (is_compressed in (0,1)),
  is_encrypted integer not null check (is_encrypted in (0,1)),
  is_shared integer not null check (is_shared in (0,1)),
  is_last integer not null check (is_last in (0,1)),
  last_updated integer not null,
  hash_data_dirty integer not null check (hash_data_dirty in (0,1)),
  primary key (start,dev)
);
create index if not exists extent_start_lookup on extent(start);

--- Holds the M:N relationship. As a single file may have multiple extents, and any one extent maybe shared, the relationship is somwhat complex
CREATE TABLE IF NOT EXISTS extent_relationship (
  extent_start integer not null,
  dev integer not null references fs(dev) on delete cascade,
  ino integer not null,
  
  -- when was this relationship created
  -- if the informatin is in this extent is "good"
  last_updated integer not null,
  is_dirty integer not null check (is_dirty in (0,1)),

  -- holds a half open range, purely for convience
  logical_start integer not null,
  logical_end integer not null,

  -- constrain on uniqueness data
  foreign key (ino,dev) references inode(ino,dev) on delete cascade,
  foreign key (extent_start,dev) references extent(start,dev) on delete cascade,
  primary key (extent_start, dev, ino)
);
CREATE TRIGGER inode_mark_dirty
AFTER UPDATE ON inode
WHEN 
    NEW.hash_data_dirty = 1
    AND 
    OLD.hash_data_dirty != 1
BEGIN
    DELETE FROM file_hashes where ino = NEW.ino and dev = NEW.dev;
    UPDATE extent_relationship SET
      is_dirty = 1,
      last_updated = NEW.last_updated
    where ino = NEW.ino and dev = NEW.dev;
END;


create table if not exists checksum_data (
  id integer not null primary key autoincrement,
  kind integer not null,
  data blob not null,
  unique(kind,data)
);
create index if not exists hash_lookup on checksum_data(kind,data);

-- relationship between checksums and extents
create table if not exists extent_hashes (
   checksum_id integer not null references checksum_data(id) on delete cascade,
   extent_start integer not null,
   dev integer not null references fs(dev) on delete cascade,
   foreign key (extent_start,dev) references extent(start,dev) on delete cascade,
   unique(checksum_id, extent_start, dev)
);

create table if not exists file_hashes (
    checksum_id integer not null references checksum_data(id) on delete cascade,
    dev integer not null references fs(dev) on delete cascade,
    ino integer not null,
    -- when was this relationship created
    last_updated integer not null,
    foreign key (ino,dev) references inode(ino,dev) on delete cascade,
    unique(checksum_id, dev, ino)
);
 
 --- keep track of symlinks 
create table if not exists symlink_info (
    own_ino integer not null,
    own_dev integer not null references fs(dev) on delete cascade,
    target_ino integer null,
    target_dev integer null references fs(dev),
    is_broken integer not null check (is_broken in (0,1)),
    path_data text not null,
    last_update integer not null,
    foreign key (own_ino,own_dev) references inode(ino,dev) on delete cascade,
    foreign key (target_ino,target_dev) REFERENCES inode(ino,dev) on delete set NULL,
    primary key (own_ino,own_dev)
);
