use std::{
    fs::{Metadata},
	os::unix::fs::MetadataExt,
    io::{self},
    path::{PathBuf},
    future::{ready,Ready},
    pin::{Pin},
    task::{Poll,Context},
    sync::{Arc},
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

fn make_stream<S>(
    stream: S,
    same_fs: Option<u64>,
    skip_access_error: bool,
) -> impl Stream<Item=io::Result<(String,Metadata)>> + Send + 'static
where
    S: Stream<Item=io::Result<tokio::fs::DirEntry>> + Send + 'static,
{
    stream
        .and_then(|ent: DirEntry| async move { Ok((ent.metadata().await?, ent)) })
        .filter(move |arg| -> Ready<bool> {
            let m = match arg {
                Err(e) => return ready(!(skip_access_error && e.kind() == io::ErrorKind::PermissionDenied)),
                Ok((m,_)) => m,
            };
            ready(same_fs.map(|fs| m.dev() == fs).unwrap_or(true))
        })
        .filter_map(move |arg: io::Result<(Metadata,DirEntry)>| -> Ready<Option<io::Result<(String,Metadata)>>> {
            let (metadata, entry): (Metadata,DirEntry) = match arg {
                Ok(x) => x,
                Err(e) => return ready(Some(Err(e))),
            };
            let path = match entry.path().into_os_string().into_string() {
                Ok(path) => path,
                Err(_) => return ready(None),
            };
            ready(Some(Ok((path, metadata))))
        })
}



struct PermittedDirReader {
    _permit: OwnedSemaphorePermit,
    interior: Pin<Box<dyn Stream<Item = io::Result<(String, Metadata)>> + Send>>,
    depth: usize,
}
impl PermittedDirReader {
    pub async fn new(
        depth: usize,
        path: PathBuf,
        limits: Arc<Semaphore>,
        same_fs: Option<u64>,
        skip_access_error: bool,
    ) -> io::Result<Self> {
        let permit = limits.acquire_owned().await.unwrap();
        let read_dir = tokio::fs::read_dir(path).await?;
        let interior = make_stream(ReadDirStream::new(read_dir), same_fs, skip_access_error);
        Ok(Self {
            _permit: permit,
            interior: Box::pin(interior),
            depth,
        })
    }
}

impl Stream for PermittedDirReader {
    type Item = io::Result<(usize, String, Metadata)>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        this.interior
            .as_mut()
            .poll_next(cx)
            .map(|opt| opt.map(|res| res.map(|(path, meta)| (this.depth, path, meta))))
    }
}


type BoxedDirStream = Pin<Box<dyn Stream<Item = io::Result<(usize, String, Metadata)>> + Send + 'static>>;

fn make_reader_stream(
    depth: usize,
    path: PathBuf,
    permits: Arc<Semaphore>,
    same_fs: Option<u64>,
    skip_access_error: bool,
) -> BoxedDirStream {
    Box::pin(
        once(PermittedDirReader::new(
            depth,
            path,
            permits,
            same_fs,
            skip_access_error,
        ))
        .flat_map(|result: io::Result<PermittedDirReader> | match result {
            Ok(reader) => reader.left_stream(),
            Err(e) => once(ready(Err(e))).right_stream(),
        }),
    )
}

pub struct ReadStream {
    permits: Arc<Semaphore>,
    current: SelectAll<BoxedDirStream>,
    max_depth: usize,
    skip_access_error: bool,
    same_fs: Option<u64>,
}

impl ReadStream {
    fn new(
        permits: Arc<Semaphore>,
        start: PathBuf,
        same_fs: Option<u64>,
        skip_access_error: bool,
        max_depth: usize,
    ) -> Self {
        let mut current = SelectAll::new();
        current.push(make_reader_stream(
            0,
            start,
            permits.clone(),
            same_fs,
            skip_access_error,
        ));
        Self {
            permits,
            current,
            max_depth,
            skip_access_error,
            same_fs,
        }
    }
}

impl Stream for ReadStream {
    type Item = io::Result<(String, Metadata)>;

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
            let (depth, path, metadata) = match res {
                Err(e) => {
                    if this.skip_access_error && e.kind() == io::ErrorKind::PermissionDenied {
                        continue;
                    }
                    return Poll::Ready(Some(Err(e)));
                },
                Ok(x) => x,
            };
            if metadata.is_dir() && depth + 1 < this.max_depth {
                this.current.push(make_reader_stream(
                    depth + 1,
                    PathBuf::from(&path),
                    this.permits.clone(),
                    this.same_fs,
                    this.skip_access_error,
                ));
            }
            return Poll::Ready(Some(Ok((path, metadata))));
        }
    }
}


pub fn walk_fs(
    concurrent_readers: Arc<Semaphore>,
    start: PathBuf,
    same_fs: Option<u64>,
    skip_access_error: bool,
    max_depth: Option<usize>,
) -> Pin<Box<dyn Stream<Item = io::Result<(String, Metadata)>> + Send + 'static>> {
    let max_depth = max_depth.unwrap_or(usize::MAX);
    Box::pin(ReadStream::new(
        concurrent_readers,
        start,
        same_fs,
        skip_access_error,
        max_depth,
    ))
}
