
pub mod checksums;
//pub mod fs;

pub type BoxedErr = Box<dyn std::error::Error + Send + Sync>;
