
pub mod internals;
mod config;
use self::config::{load};

fn main() {

    // load CLI & configuration
    let (_cmd,_config) = match load(None) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{:?}", e);
            std::process::exit(1);
        }
    };
}
