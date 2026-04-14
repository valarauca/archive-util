use std::{
    path::{PathBuf,Path},
    pin::{Pin},
    fs::{Metadata},
    io::{self},
    collections::{HashSet},
};

use indicatif::ProgressBar;
use futures_util::{
    Stream,StreamExt,TryStreamExt,
    stream::{SelectAll,once},
};

use crate::internals::{
    db::syncwrapper::{SQLiteDB},
    db::tables::{Fid,HashDataStatus},
    fs::smart_wrappers::{
        walk::{walk_fs,ReturnItem,IgnoreErrors,Descend},
        system_info::{SystemInfo},
    },
};


pub struct WalkArgs {
    pub return_item: ReturnItem,
    pub ignore_errors: IgnoreErrors,
    pub descend: Descend,
    pub root: PathBuf,
}
impl WalkArgs {
    pub fn into_walk(self,limits: SystemInfo, progress: Option<ProgressBar>) -> Pin<Box<dyn Stream<Item = io::Result<(String, Metadata)>> + Send + 'static>> {
        walk_fs(
            limits,
            self.root,
            self.return_item,
            self.descend,
            self.ignore_errors,
            progress,
        )
    }
}

pub fn indexing_stream<S>(
    stream: S,
    metadata_progress: Option<ProgressBar>,
    extent_reading: Option<ProgressBar>,
    info: SystemInfo,
    db: SQLiteDB,
) -> impl Stream<Item = (String,HashDataStatus,Metadata,Option<HashSet<String>>)>
where
    S: Stream<Item = (String,Metadata)>
{
    stream
        .filter_map(move |(path,metadata)| {
            let per_db = db.clone();
            let per_pb = metadata_progress.clone();
            if let Some(pb) = &metadata_progress {
                pb.inc_length(1);
            }
            async move {
                let out = match per_db.update_node_during_fs_walk(metadata.clone(), path.clone()).await {
                    Err(e) => {
                        tracing::error!("{:?}", e);
                        None
                    },
                    Ok(out) => out,
                };
                if let Some(pb) = per_pb {
                    pb.inc(1);
                }
                out.map(|(_,status)| (path,status,metadata))
            }
        })
        .filter_map(move |path,status,metadata| {
            if let Some(pb) = extent_reading.clone() {
                
            }
        })
}

/*
pub struct Actions {
    pub walk_fs_progress: Option<ProgressBar>,
    pub inspect_extents: bool,
    pub inspect_extents_progress: Option<ProgressBar>, 
}
*/

/*
pub async fn index(
    root: PathBuf,
    db: SQLiteDB,
    limits: SystemLimits,
    walk_args: &WalkArgs,
) -> io::Result<()> {

}


pub struct Actions {
    pub walk_fs_progress: Option<ProgressBar>,
    pub inspect_extents: bool,
    pub inspect_extents_progress: Option<ProgressBar>, 
}
*/
