use std::{
    fs::{Metadata},
	os::unix::fs::MetadataExt,
    io::{self},
    path::{PathBuf,Path},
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
) -> impl Stream<Item=io::Result<(String,Metadata)>> + Send + 'static
where
    S: Stream<Item=io::Result<tokio::fs::DirEntry>> + Send + 'static,
{
    stream
        .and_then(|ent: DirEntry| async move { Ok((ent.metadata().await?, ent)) })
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
    pub async fn new(depth: usize,path: PathBuf,limits: Arc<Semaphore>) -> io::Result<Self> {
        let permit = limits.acquire_owned().await.unwrap();
        let read_dir = tokio::fs::read_dir(path).await?;
        let interior = make_stream(ReadDirStream::new(read_dir));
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
) -> BoxedDirStream {
    Box::pin(
        once(PermittedDirReader::new(depth,path,permits))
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
    permits: Arc<Semaphore>,
    current: SelectAll<BoxedDirStream>,
    should_descend: D,
    should_return: R,
    skip_err: E,
}

impl<D,R,E> ReadStream<D,R,E>
where
    D: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    R: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    E: Fn(&io::Error) -> bool + Unpin + Send + Sync + 'static,
{
    fn new(permits: Arc<Semaphore>,start: PathBuf,should_descend: D,should_return: R, skip_err: E) -> Self {
        let mut current = SelectAll::new();
        current.push(make_reader_stream(0,start,permits.clone()));
        Self {
            permits,
            current,
            should_descend,
            should_return,
            skip_err,
        }
    }
}
impl<D,R,E> Stream for ReadStream<D,R,E>
where
    D: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    R: Fn(&Metadata,&Path,usize) -> bool + Unpin + Send + Sync + 'static,
    E: Fn(&io::Error) -> bool + Unpin + Send + Sync + 'static,
{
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
                    if (this.skip_err)(&e) {
                        continue;
                    }
                    return Poll::Ready(Some(Err(e)));
                },
                Ok(x) => x,
            };

            let p = Path::new(&path);
            if (this.should_descend)(&metadata, p, depth) {
                this.current.push(make_reader_stream(depth + 1, p.to_path_buf(), this.permits.clone()));
            }
            if (this.should_return)(&metadata, p, depth) {
                return Poll::Ready(Some(Ok((path, metadata))));
            }
            continue;
        }
    }
}

/*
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
*/
