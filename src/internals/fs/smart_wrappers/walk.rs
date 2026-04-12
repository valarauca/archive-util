use std::{
    fs::{Metadata},
    io::{self},
    path::{PathBuf,Path},
    future::{ready,Ready},
    pin::{Pin},
    task::{Poll,Context},
    sync::{Arc},
    os::unix::fs::{MetadataExt},
    collections::{HashSet,BTreeSet},
};

use futures_util::{
    Stream,StreamExt,TryStreamExt,
    stream::{SelectAll,once},
};
use tokio::{
    fs::{DirEntry},
    sync::{Semaphore,OwnedSemaphorePermit},
};
use tokio_stream::wrappers::{ReadDirStream};
use indicatif::{ProgressBar};

use crate::config::regex_helper::{RegexFilter};
use crate::internals::time::{TimeStamp,now};
use super::system_info::{SystemInfo};

fn make_stream<S>(
    stream: S,
) -> impl Stream<Item=io::Result<(String,Metadata,TimeStamp)>> + Send + 'static
where
    S: Stream<Item=io::Result<tokio::fs::DirEntry>> + Send + 'static,
{
    stream
        .and_then(|ent: DirEntry| async move { Ok((ent.metadata().await?, ent)) })
        .filter_map(move |arg: io::Result<(Metadata,DirEntry)>| -> Ready<Option<io::Result<(String,Metadata,TimeStamp)>>> {
            let now = now();
            let (metadata, entry): (Metadata,DirEntry) = match arg {
                Ok(x) => x,
                Err(e) => return ready(Some(Err(e))),
            };
            let path = match entry.path().into_os_string().into_string() {
                Ok(path) => path,
                Err(_) => return ready(None),
            };
            ready(Some(Ok((path, metadata, now))))
        })
}



struct PermittedDirReader {
    _permit: OwnedSemaphorePermit,
    interior: Pin<Box<dyn Stream<Item = io::Result<(String, Metadata,TimeStamp)>> + Send>>,
    depth: usize,
    progress: Option<ProgressBar>,
}
impl PermittedDirReader {
    async fn new(depth: usize,path: PathBuf,limits: SystemInfo,progress: Option<ProgressBar>) -> io::Result<Self> {
        if let Some(pb) = &progress {
            pb.inc_length(1);
        }
        let permit = limits.acquire_fd_permit(1).await;
        let read_dir = tokio::fs::read_dir(path).await?;
        let interior = make_stream(ReadDirStream::new(read_dir));
        Ok(Self {
            _permit: permit,
            interior: Box::pin(interior),
            depth,
            progress: progress,
        })
    }
}
impl Drop for PermittedDirReader {
    fn drop(&mut self) {
        if let Some(pb) = &self.progress {
            pb.inc(1);
        }
    }
}
impl Stream for PermittedDirReader {
    type Item = io::Result<(usize, String, Metadata,TimeStamp)>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        this.interior
            .as_mut()
            .poll_next(cx)
            .map(|opt| opt.map(|res| res.map(|(path, meta, ts)| (this.depth, path, meta, ts))))
    }
}


type BoxedDirStream = Pin<Box<dyn Stream<Item = io::Result<(usize, String, Metadata, TimeStamp)>> + Send + 'static>>;

fn make_reader_stream(
    depth: usize,
    path: PathBuf,
    permits: SystemInfo,
    pb: Option<ProgressBar>,
) -> BoxedDirStream {
    Box::pin(
        once(PermittedDirReader::new(depth,path,permits,pb))
        .flat_map(|result: io::Result<PermittedDirReader> | match result {
            Ok(reader) => reader.left_stream(),
            Err(e) => once(ready(Err(e))).right_stream(),
        }),
    )
}



pub struct ReadStream<D,R,E> 
where
    D: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    R: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    E: Fn(&io::Error) -> bool + Unpin + Send + Sync + 'static,
{
    permits: SystemInfo,
    current: SelectAll<BoxedDirStream>,
    should_descend: D,
    should_return: R,
    skip_err: E,
    pb: Option<ProgressBar>,
}

impl<D,R,E> ReadStream<D,R,E>
where
    D: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    R: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    E: Fn(&io::Error) -> bool + Unpin + Send + Sync + 'static,
{
    fn new(permits: SystemInfo,start: PathBuf,should_descend: D,should_return: R, skip_err: E, pb: Option<ProgressBar>) -> Self {
        let mut current = SelectAll::new();
        current.push(make_reader_stream(0,start,permits.clone(), pb.clone()));
        Self {
            permits,
            current,
            should_descend,
            should_return,
            skip_err,
            pb,
        }
    }
}
impl<D,R,E> Stream for ReadStream<D,R,E>
where
    D: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    R: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    E: Fn(&io::Error) -> bool + Unpin + Send + Sync + 'static,
{
    type Item = io::Result<(String, Metadata,TimeStamp)>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            let opt = match Pin::new(&mut this.current).poll_next(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(opt) => opt,
            };
            let res = match opt {
                None => return Poll::Ready(None),
                Some(res) => res,
            };
            let (depth, path, metadata, ts) = match res {
                Err(e) => {
                    if (this.skip_err)(&e) {
                        continue;
                    }
                    return Poll::Ready(Some(Err(e)));
                },
                Ok(x) => x,
            };

            let p = Path::new(&path);
            if (this.should_descend)(&metadata, p, depth) {
                this.current.push(make_reader_stream(depth + 1, p.to_path_buf(), this.permits.clone(), this.pb.clone()));
            }
            if (this.should_return)(&metadata, p, depth) {
                return Poll::Ready(Some(Ok((path, metadata, ts))));
            }
            continue;
        }
    }
}

pub struct ReturnItem {
    pub follow_symlink: bool,
    pub same_fs: Option<u64>,
    pub skip_hidden: bool,
    pub max_depth: Option<usize>,
    pub skip_file: Option<Vec<RegexFilter>>,
}
impl ReturnItem {
    pub fn make_return_filter(self) -> Box<dyn Fn(&Metadata, &Path, usize) -> bool + Send + Sync + 'static> {
        Box::new(move |metadata: &Metadata, path: &Path, depth: usize| -> bool {
            if metadata.is_symlink() && !self.follow_symlink {
                return false;
            }
            if let Some(fs) = &self.same_fs {
                if metadata.dev() != *fs {
                    return false;
                }
            }
            if self.skip_hidden && is_hidden(path) {
                return false;
            }
            if let Some(max_depth) = &self.max_depth {
                if depth > *max_depth {
                    return false;
                }
            }
            if let Some(skip_file) = &self.skip_file {
                if skip_file.iter().any(|f| f.is_match(path)) {
                    return false;
                }
            }
            
            return true;
        })
    }
}

pub struct IgnoreErrors {
    err: BTreeSet<i32>,
}
impl IgnoreErrors {

    pub fn ignore_errors<I>(iter: I) -> Self
    where
        I: IntoIterator<Item=i32>,
    {
        Self { err: iter.into_iter().collect() }
    }

    pub fn make_error_filter(self) -> Box<dyn Fn(&io::Error) -> bool + Send + Sync + 'static> {
        Box::new(move |err: &io::Error| -> bool {
            if let Some(e) = err.raw_os_error() {
                if self.err.contains(&e) {
                    return true;
                }
            }
            false
        })
    }
}


/// Can we descend into this item?
pub struct Descend {
    pub follow_symlinks: bool,
    pub same_fs: Option<u64>,
    pub skip_hidden: bool,
    pub max_depth: Option<usize>,
    pub skip_dir: Option<Vec<RegexFilter>>,
}
impl Descend {
    pub fn make_descend(self) -> Box<dyn Fn(&Metadata, &Path, usize) -> bool + Send + Sync + 'static> {
        Box::new(move |metadata: &Metadata, path: &Path, depth: usize| -> bool {
            /*
             * Small note on style choice
             * returning `false`
             * on a failed condition is easier to read
             * then writing a big ugly and statement
             *
             */

            if !metadata.is_dir() {
                // we can't read directories
                // so no reason to return it
                return false;
            }

            if metadata.is_symlink() && !self.follow_symlinks {
                return false;
            }

            if let Some(fs) = &self.same_fs {
                if metadata.dev() != *fs {
                    return false;
                }
            }

            if self.skip_hidden && is_hidden(path) {
                return false;
            }

            if let Some(max_depth) = &self.max_depth {
                if depth > *max_depth {
                    return false;
                }
            }

            if let Some(skip_dir) = &self.skip_dir {
                if skip_dir.iter().any(|f| f.is_match(path)) {
                    return false;
                }
            }

            true
        })
    }
}

fn is_hidden(p: &Path) -> bool {
    p.file_name()
        .and_then(|p| p.to_str())
        .map(|p| p.starts_with('.'))
        .unwrap_or(false)
}

pub fn walk_fs(
    current_readers: SystemInfo,
    start: PathBuf,
    return_filter: ReturnItem,
    crawl_filter: Descend,
    errors: IgnoreErrors,
    pb: Option<ProgressBar>,
) -> Pin<Box<dyn Stream<Item = io::Result<(String, Metadata,TimeStamp)>> + Send + 'static>> {
    let descend_item = crawl_filter.make_descend();
    let return_item = return_filter.make_return_filter();
    let err = errors.make_error_filter();
    Box::pin(ReadStream::new(current_readers, start, descend_item, return_item, err, pb))
}
