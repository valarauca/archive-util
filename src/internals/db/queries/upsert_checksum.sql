insert into checksum_data (kind, data) values (?1, ?2) on conflict(kind, data) do update set kind = kind returning id;
