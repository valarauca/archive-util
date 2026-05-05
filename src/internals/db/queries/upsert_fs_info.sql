insert into fs (
    dev,
    magic,
    block_size,
    supports_copy_file_range,
    supports_fiemap,
    supports_fieclone,
    is_read_only,
    is_mounted,
    flags
)
 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
 on conflict(dev) do update set
   is_read_only = ?7,
   is_mounted = ?8,
   flags = ?9;

