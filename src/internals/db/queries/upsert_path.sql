insert into path(path) values (?1) on conflict(path) do update set path = path returning path_id;
