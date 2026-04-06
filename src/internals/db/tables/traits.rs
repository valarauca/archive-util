
use std::mem::{MaybeUninit};

use rusqlite::ToSql;

pub trait AsParams {
    fn as_params<'a>(&'a self, _start: &mut usize, _params: &mut [MaybeUninit<(&'static str, &'a (dyn ToSql + 'a))>;32]);
}
