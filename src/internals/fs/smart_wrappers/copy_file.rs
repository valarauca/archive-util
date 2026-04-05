
use std::{
    io::{self},
    os::unix::fs::MetadataExt,
    fs::{Metadata},
    path::Path,
};

use tokio::{
    fs::{OpenOptions, File as TokioFd},
};

use futures_util::future::{try_join, TryFutureExt};

use crate::internals::{
    db::tables::fs::Dev,
    fs::{
        native_wrappers::{reflink,copy_file as in_kernel_copy_file},
        smart_wrappers::{SystemInfo},
    },
};

/// Creates a copy of a file
///
/// Respects file system descriptor limit via the `limits` API.
///
/// Will default to reflinking files if `src` and `dst` are on
/// the same file system which `limits` has been configured as
/// reflink-able.
///
/// Will attempt to do most file system interactions in parallel
/// (e.g.: doing both stat checks at once, opening files at the same time, etc.)
/// to permit better parallism behind the scenes.
///
pub async fn create_copy_file(
    src: &Path,
    dst: &Path,
    limits: &SystemInfo,
) -> io::Result<()> {
    let fd_permit = limits.acquire_fd_permit(2).await;

    let (src_exist, dst_exist): (bool,bool) = try_join(tokio::fs::try_exists(dst), tokio::fs::try_exists(dst)).await?;
    let src_metadata = if !src_exist {
        return Err(io::Error::new(io::ErrorKind::NotFound, "cannot copy file, source does not exist"));
    } else {
        tokio::fs::symlink_metadata(src)
    };
    let dst_metadata = if dst_exist {
        tokio::fs::symlink_metadata(src)
    } else {
        match dst.parent() {
            None => return Err(io::Error::new(io::ErrorKind::NotFound, "destination path has no parent")),
            Some(dst_parent) => tokio::fs::symlink_metadata(dst_parent)
        }
    };
    let (src_metadata, dst_metadata): (Metadata,Metadata) = try_join(src_metadata, dst_metadata).await?;

    // check if the files can be reflinked
    let reflink_able = {
        src_metadata.dev() == dst_metadata.dev() 
            && 
        limits.get_fs_info(Dev::new(&src_metadata)).await.map(|info| info.reflink).unwrap_or(false)
    };
    let src_size = src_metadata.size() as usize;

    let mut src_opts = OpenOptions::new();
    src_opts.read(true);
    let mut dst_opts = OpenOptions::new();
    dst_opts.read(true).write(true).create(true).truncate(true).create_new(true);
    let src_fut = src_opts.open(src).and_then(|f: TokioFd| async move { Ok(f.into_std().await) });
    let dst_fut = dst_opts.open(dst).and_then(|f: TokioFd| async move { Ok(f.into_std().await) });
    let (src_fd, dst_fd) = try_join(src_fut, dst_fut).await?;

    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        if reflink_able {
            reflink(&src_fd, &dst_fd)
        } else {
            in_kernel_copy_file(&src_fd, &dst_fd, src_size)
        }
    }).await.unwrap()?;

    drop(fd_permit);

    Ok(())
}


