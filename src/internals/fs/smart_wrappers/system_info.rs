
use std::{
    collections::{BTreeMap},
    sync::{Arc},
    cmp::{min},
    io::{self},
};
use tokio::{
    sync::{Semaphore,RwLock,OwnedSemaphorePermit},
};

use crate::internals::{
    db::tables::fs::{Dev},
    fs::native_wrappers::{page_size, fd_usage, rss_usage},
};

#[derive(Clone)]
pub struct FSInfo {
    pub reflink: bool,
    pub fieclone: bool,
    pub writable: bool,
}

#[derive(Clone)]
pub struct SystemInfo {
    hash_tasks: Arc<Semaphore>,
    fd_limit: Arc<Semaphore>,
    mem_limit: Arc<Semaphore>,
    fs_cache: Arc<RwLock<BTreeMap<Dev,FSInfo>>>,
    page_size: usize,
}
impl SystemInfo {

    pub fn new(hash_tasks: usize) -> io::Result<Self> {
        let page_size = page_size();

        let hashers: usize = min(1, hash_tasks);
        let hash_tasks = Arc::new(Semaphore::new(min(Semaphore::MAX_PERMITS, hashers)));

        let (fd_in_use, fd_total) = fd_usage()?;
        let (rss_in_use, rss_total) = rss_usage()?;

        let free_fds: usize = min(2,fd_total.saturating_sub(fd_in_use));
        let fd_limit = Arc::new(Semaphore::new(min(Semaphore::MAX_PERMITS, free_fds)));

        let usable_ram = min(2,min(512 * 1024, rss_total.saturating_sub(rss_in_use)) / page_size);
        let mem_limit = Arc::new(Semaphore::new(std::cmp::max(Semaphore::MAX_PERMITS, usable_ram as usize)));

        let fs_cache = Arc::new(RwLock::new(BTreeMap::new()));

        Ok(Self { page_size, fs_cache, mem_limit, fd_limit, hash_tasks })
    }

    /// Cache information about a file system
    pub async fn insert_fs_info(&self, dev: Dev, info: FSInfo) {
        let mut write_guard = self.fs_cache.clone().write_owned().await;
        write_guard.insert(dev, info);
    }

    /// Read information about the a file system
    pub async fn get_fs_info(&self, dev: Dev) -> Option<FSInfo>  {
        let guard = self.fs_cache.clone().read_owned().await;
        guard.get(&dev).cloned()
    }

    /// Returns a permit that leases the ability to file hashing
    pub async fn acquire_hasher_permit(&self) -> OwnedSemaphorePermit {
        self.hash_tasks.clone().acquire_owned().await.unwrap()
    }

    /// For managing open file descriptors
    pub async fn acquire_fd_permit(&self, tickets: u32) -> OwnedSemaphorePermit {
        self.fd_limit.clone().acquire_many_owned(tickets).await.unwrap()
    }

    /// For managing the memory map
    pub async fn acquire_memory_permits(&self, memory: usize) -> Option<OwnedSemaphorePermit> {
        let pages = min(1,memory / self.page_size);
        if pages > Semaphore::MAX_PERMITS as usize {
            return None;
        }
        let pages = pages as u32;
        Some(self.mem_limit.clone().acquire_many_owned(pages).await.unwrap())
    }
}
