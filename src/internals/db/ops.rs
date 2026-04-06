use std::{
	os::unix::fs::MetadataExt,
};
use rusqlite::{
    Transaction,
};
use super::tables::{
    inode::{upsert_inode,Fid},
    checksums::{ChecksumData,ChecksumPK},
    path::{PathPK,upsert_path},
};


/*
struct UpdateInodeChecksum<'a> {
    inner: Statement<'a>,
}
impl UpdateInodeChecksum<'a> {

    fn exec(&self, file: Fid, checksum: &ChecksumData)
}

fn update_digest<'a>(t: &'a Transaction) -> rusqlite::Result<Statement<'_>> {
    t.prepare(r#"
update inode set hash_data_dirty = 0, last_update = ?1
"#
}

pub fn set_file_hash<M: MetadataExt>(
    t: &Transaction, 
    metadata: &M
    checksums: &[Checksum],
    now: i64,
) -> rusqlite::Result<()> {
    t.execute("update inodes
    let fid = upsert_inode(t, metadata, now)?;
    let pk = upsert_path(t, path)?;
    t.execute("insert into path_inode_relationship(path_id,ino,dev) values (?1, ?2, ?3) on conflict(path_id,ino,dev) do nothing", (pk,fd.ino(),fd.dev(),))?;
    
}
*/
