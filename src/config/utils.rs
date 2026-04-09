use std::{
	path::{PathBuf,Component},
};

/// Iterator combinator for optionals
pub fn maybe_once_with<F, A>(lambda: F) -> MaybeOnceWith<F, A>
where
    F: FnOnce() -> Option<A>,
{
    MaybeOnceWith {
        inner: Some(lambda),
        _marker: std::marker::PhantomData,
    }
}

pub struct MaybeOnceWith<F, A>
where
    F: FnOnce() -> Option<A>,
{
    inner: Option<F>,
    _marker: std::marker::PhantomData<fn(A)>,
}

impl<F, A> Iterator for MaybeOnceWith<F, A>
where
    F: FnOnce() -> Option<A>,
{
    type Item = A;

    fn size_hint(&self) -> (usize, Option<usize>) { (0, Some(1)) }

    fn next(&mut self) -> Option<A> {
        self.inner.take().and_then(|f| f())
    }
}

pub fn into_path_buf<'a, I>(iter: I) -> PathBuf
where
    I: IntoIterator<Item = Component<'a>> + 'a,
{
    let mut buf = PathBuf::new();
    for component in iter {
        buf.push(component.as_os_str());
    }
    buf
}
