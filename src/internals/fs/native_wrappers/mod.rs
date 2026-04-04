
pub mod traits;
mod fsstat;
mod reflink;
mod extents;
mod fie_clone;
mod mmap;

pub use self::fsstat::{FSKind,StatFS,get_fs_stats};
pub use self::reflink::{reflink};
pub use self::extents::{Extent,read_extents,FileMap,ExtentInfo};
pub use fie_clone::{clone_ranges};
pub use mmap::{MemoryMap};
