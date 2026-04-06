use std::{
	os::unix::fs::MetadataExt,
};

pub mod checksums;
//use self::checksums::{UpsertChecksum,ChecksumPK,ChecksumData};
pub mod fs;
//use self::fs::{FSSupportsReflink,FSSupportsFIEMap,UpsertFS};
pub mod path;
//use self::path::{UpsertPath,PathPK};
pub mod inode;
//use self::inode::{SetInodeChecksum,UpsertInode,SetInodePath,LookupInodeChecksum};
pub mod traits;

/*
/// Creates a type safe interface to interact with the underlying database
pub struct DatabaseOps<'a> {
    upsert_checksum: UpsertChecksum<'a>,
    upsert_path: UpsertPath<'a>,
    upsert_inode: UpsertInode<'a>,
    set_file_checksum: SetInodeChecksum<'a>,
    set_file_path: SetInodePath<'a>,
    upsert_fs: UpsertFS<'a>,
    fs_supports_fiemap: FSSupportsFIEMap<'a>,
    fs_supports_reflink: FSSupportsReflink<'a>,
    lookup_inode_checksum: LookupInodeChecksum<'a>
}
impl<'a> DatabaseOps<'a> {

    pub fn new(tx: &'a rusqlite::Transaction) -> rusqlite::Result<Self> {
        let upsert_checksum = UpsertChecksum::new(tx)?;
        let upsert_path = UpsertPath::new(tx)?;
        let upsert_inode = UpsertInode::new(tx)?;
        let set_file_checksum = SetInodeChecksum::new(tx)?;
        let set_file_path = SetInodePath::new(tx)?;
        let fs_supports_reflink = FSSupportsReflink::new(tx)?;
        let fs_supports_fiemap = FSSupportsFIEMap::new(tx)?;
        let upsert_fs = UpsertFS::new(tx)?;
        let lookup_inode_checksum = LookupInodeChecksum::new(tx)?;
        Ok(Self {
            upsert_checksum,
            upsert_path,
            upsert_inode,
            set_file_checksum,
            set_file_path,
            fs_supports_reflink,
            fs_supports_fiemap,
            upsert_fs,
        })
    }

    /// Inserts a file and its path.
    ///
    /// Function returns a boolean, which shows if we have/haven't encountered this path/inode
    /// before and it our index maybe dirty (e.g.: new data does not match our db data).
    ///
    /// This is a slightly semantic leak as returning dirty lets us avoid an N+1 situtation
    /// where we have to re-query what is/isn't dirty after indexing. While returning it
    /// promptly lets us being re-hashing while still walking the fs in paralle.
    pub fn upsert_file<M>(&mut self, now: i64, metadata: &M, path: &str) -> rusqlite::Result<bool>
    where
        M: MetadataExt,
    {
        let path_pk = self.upsert_path.exec(path)?;
        let (inode_pk,dirty) = self.upsert_inode.exec(metadata, now, false)?;
        self.set_file_path.exec(path_pk, inode_pk)?;
        Ok(dirty)
    }

    /// Update file checksums
    ///
    /// Update overall file checksums
    pub fn update_file_hash<M>(&mut self, now: i64, metadata: &M, checksums: &[ChecksumData]) -> rusqlite::Result<()>
    where
        M: MetadataExt,
    {
        let (inode_pk,_) = self.upsert_inode.exec(metadata, now, false)?;

        if !checksums.is_empty() {
            for checksum in checksums {
                let pk = self.upsert_checksum.exec(checksum)?;
                self.set_file_checksum.exec(pk, inode_pk)?;
            }
            // we can only mark the inode as clean if we inserted new hashes
            let _ = self.upsert_inode.exec(metadata, now, true)?;
        }
        Ok(())
    }
}
*/
