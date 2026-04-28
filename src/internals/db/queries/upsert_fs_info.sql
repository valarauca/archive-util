insert into fs (
    dev,
    magic,
    block_size,
    supports_reflink,
    supports_copy_file_range,
    supports_fieclone,
    is_read_only,
    is_mounted,
    flags
)
 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
 on conflict(dev) do update set
   magic = ?2,
   block_size = ?3,
   supports_reflink = ?4,
   supports_copy_file_range = ?5,
   supports_fiemap = ?6,
   supports_fieclone = ?7,
   is_read_only = ?8,
   is_mounted = ?9,
   flags = ?10;

