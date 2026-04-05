
use std::{
    io::{self},
};

use super::mmap::{page_size};

/// Current file descriptor usage
///
/// Returns (total_open,soft_limit)
pub fn fd_usage() -> std::io::Result<(usize,usize)> {
    let open = std::fs::read_dir("/proc/self/fd")?.count();
    let mut rlimit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    unsafe { 
        if libc::getrlimit(libc::RLIMIT_NOFILE, std::ptr::from_mut(&mut rlimit)) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((open,rlimit.rlim_cur as usize))
}


/// Get current rss usage in bytes
///
/// Returns `(resident_total, soft_limit)`
pub fn rss_usage() -> std::io::Result<(usize,usize)> {
    let s = std::fs::read_to_string("/proc/self/statm")?;
    let pages = s.split_ascii_whitespace().collect::<Vec<&str>>();
    if pages.len() < 2 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("/proc/self/statm format has changed? Saw '{}', but resident memory should be at index 1", s)));
    }
    let rss = match pages[1].trim().parse::<usize>() {
        Ok(x) => x,
        Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, format!("proc/self/statm format changed? Saw '{}', but resident memory should be a raw integer, err: '{:?}'", s, e))),
    };
    let rss_bytes = rss * page_size();

    // this of course returns in terms of bytes not pages
    let mut rlimit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    unsafe { 
        if libc::getrlimit(libc::RLIMIT_DATA, std::ptr::from_mut(&mut rlimit)) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    let limit = rlimit.rlim_cur as usize;
    Ok((rss_bytes,limit))
}


