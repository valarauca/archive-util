SELECT ino, dev, size FROM inode WHERE hash_data_dirty IN (1, 2) AND is_file = 1;
