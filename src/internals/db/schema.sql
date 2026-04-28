PRAGMA foreign_keys = ON;


create table IF NOT EXISTS fs (
  dev integer not null primary key,
  magic integer not null,
  block_size integer not null,
  supports_reflink integer not null check (supports_reflink in (0,1)),
  supports_copy_file_range integer not null check (supports_copy_file_range in (0,1)),
  supports_fiemap integer not null check (supports_fiemap in (0,1)),
  supports_fieclone integer not null check (supports_fieclone in (0,1)),
  is_read_only integer not null default 0 check (is_read_only in (0,1)),
  is_mounted integer not null default 1 check (is_mounted in (0,1)),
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
    hash_data_dirty integer check (hash_data_dirty in (0,1,2)),
    PRIMARY KEY (ino,dev)
);
CREATE INDEX IF NOT EXISTS inode_number_lookup ON inode(ino);
CREATE INDEX IF NOT EXISTS ino_size_lookup ON inode(size);
CREATE INDEX IF NOT EXISTS ino_dev on inode(dev);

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
CREATE INDEX IF NOT EXISTS path_lookup_by_ino_dev on path_inode_relationship(ino,dev);


-- Tracks information about the physical extents
-- this information is exposed by the linux ioctl(FIEMAP)
-- this permits us to use physical starting locations on storage medium as a representation of uniquness
CREATE TABLE IF NOT EXISTS extent (
  start integer not null,
  dev integer not null references fs(dev) on delete cascade,
  logical_length integer not null,
  is_aligned integer not null check (is_aligned in (0,1)),
  is_compressed integer not null check (is_compressed in (0,1)),
  is_encrypted integer not null check (is_encrypted in (0,1)),
  is_shared integer not null check (is_shared in (0,1)),
  is_last integer not null check (is_last in (0,1)),
  primary key (start,dev)
);
create index if not exists extent_start_lookup on extent(start);
create index if not exists extent_size_lookup on extent(logical_length);

--- Holds the M:N relationship. As a single file may have multiple extents, and any one extent maybe shared, the relationship is somwhat complex
CREATE TABLE IF NOT EXISTS extent_relationship (
  extent_start integer not null,
  dev integer not null references fs(dev) on delete cascade,
  ino integer not null,
  
  -- relationship with other extents in the same file
  sequence_id integer not null, -- index of 'this' extent in relation to the file
  total_extents integer not null, -- total extents 'this' file has.

  -- holds a half open range, purely for convience
  logical_start integer not null,
  logical_end integer not null check(logical_start < logical_end and logical_end <> 0),

  -- constrain on uniqueness data
  foreign key (ino,dev) references inode(ino,dev) on delete cascade,
  foreign key (extent_start,dev) references extent(start,dev) on delete cascade,
  primary key (extent_start, dev, ino)
);
-- find extents by file
create index if not exists extent_relationship_inode_dev on extent_relationship(ino,dev);
-- find extents for duplication
create index if not exists extent_hashes_loop_by_start_dev on extent_relationship(extent_start,dev);
-- order extents when finding duplicates
CREATE INDEX IF NOT EXISTS extent_relationship_seq ON extent_relationship(dev, sequence_id);


create table if not exists checksum_data (
  id integer not null primary key autoincrement,
  kind integer not null,
  data blob not null,
  unique(kind,data)
);
create index if not exists hash_lookup_kind on checksum_data(kind);

-- relationship between checksums and extents
create table if not exists extent_hashes (
   checksum_id integer not null references checksum_data(id) on delete cascade,
   extent_start integer not null,
   dev integer not null references fs(dev) on delete cascade,
   foreign key (extent_start,dev) references extent(start,dev) on delete cascade,
   unique(checksum_id, extent_start, dev)
);
create index if not exists extent_hashes_loop_by_extent on extent_hashes(extent_start,dev);

create table if not exists file_hashes (
    checksum_id integer not null references checksum_data(id) on delete cascade,
    dev integer not null references fs(dev) on delete cascade,
    ino integer not null,
    foreign key (ino,dev) references inode(ino,dev) on delete cascade,
    unique(checksum_id, dev, ino)
);
create index if not exists file_hashes_lookup_by_inode_dev on file_hashes(ino,dev);
 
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

/*
 * Triggered
 * 
 * Complex M:N relationships require complex update schemanics
 * Namely when invalidating data we have to invalidate related data.
 *
 */

-- When an inode goes from clean -> dirty flush any hashes
CREATE TRIGGER IF NOT EXISTS inode_mark_dirty
AFTER UPDATE ON inode
WHEN 
    NEW.hash_data_dirty = 1 AND OLD.hash_data_dirty <> 1
BEGIN
    DELETE FROM file_hashes where ino = NEW.ino and dev = NEW.dev;
    DELETE FROM extent_relationship where ino = NEW.ino and dev = NEW.dev;
END;

-- if a file hash is deleted which orphans a hash value, purge it
CREATE TRIGGER IF NOT EXISTS cleanup_checksum_on_file_hash_delete
AFTER DELETE ON file_hashes
BEGIN
    DELETE FROM checksum_data
    WHERE id = OLD.checksum_id
    AND NOT EXISTS ( SELECT 1 FROM file_hashes where checksum_id = OLD.checksum_id )
    AND NOT EXISTS ( SELECT 1 FROM extent_hashes where checksum_id = OLD.checksum_id );
END;

-- if removing a extent_hash orphans a hash value, purge it
CREATE TRIGGER IF NOT EXISTS cleanup_checksum_on_extent_hash_delete
AFTER DELETE ON extent_hashes
BEGIN
    DELETE FROM checksum_data
    WHERE id = OLD.checksum_id
    AND NOT EXISTS (SELECT 1 FROM file_hashes WHERE checksum_id = OLD.checksum_id)
    AND NOT EXISTS (SELECT 1 FROM extent_hashes WHERE checksum_id = OLD.checksum_id);
END;

-- if we oprhan an extent, purge it
CREATE TRIGGER IF NOT EXISTS cleanup_extent_on_relationship_delete
AFTER DELETE ON extent_relationship
BEGIN
    DELETE FROM extent
    WHERE start = OLD.extent_start AND dev = OLD.dev
    AND NOT EXISTS (
        SELECT 1 FROM extent_relationship
        WHERE extent_start = OLD.extent_start AND dev = OLD.dev
    );
END;

-- if we orphan a hash we purge it.
CREATE TRIGGER IF NOT EXISTS cleanup_extent_hashes_on_extent_delete
AFTER DELETE ON extent
BEGIN
    DELETE FROM extent_hashes
    WHERE extent_start = OLD.start AND dev = OLD.dev;
END;

--- avoid paths leaking
CREATE TRIGGER IF NOT EXISTS cleanup_path_on_relationship_delete
AFTER DELETE ON path_inode_relationship
BEGIN
    DELETE FROM path
    WHERE path_id = OLD.path_id
    AND NOT EXISTS (
        SELECT 1 FROM path_inode_relationship
        WHERE path_id = OLD.path_id
    );
END;

-- clean sub trees when a directory inode is removed
CREATE TRIGGER IF NOT EXISTS cleanup_path_subtree_on_delete
AFTER DELETE ON path
WHEN EXISTS (
    SELECT 1 FROM path_inode_relationship pir
    JOIN inode i ON i.ino = pir.ino AND i.dev = pir.dev
    WHERE pir.path_id = OLD.path_id AND i.is_dir = 1
)
BEGIN
    DELETE FROM path WHERE path LIKE OLD.path || '/%';
END;

-- Unique weird condition where a directory becomes a file
CREATE TRIGGER IF NOT EXISTS cleanup_children_on_dir_to_file
AFTER UPDATE ON inode
WHEN OLD.is_dir = 1 AND NEW.is_dir = 0
BEGIN
    DELETE FROM path
    WHERE path_id IN (
        SELECT pir.path_id FROM path_inode_relationship pir
        JOIN path p ON p.path_id = pir.path_id
        WHERE pir.ino = NEW.ino AND pir.dev = NEW.dev
    ) AND path LIKE (
        SELECT p.path FROM path p
        JOIN path_inode_relationship pir ON pir.path_id = p.path_id
        WHERE pir.ino = NEW.ino AND pir.dev = NEW.dev
        LIMIT 1
    ) || '/%';
END;
