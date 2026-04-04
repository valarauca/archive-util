
use std::{
	borrow::{Cow},
	ffi::{CStr, CString, OsString, OsStr},
	str::{FromStr},
};


/// Enum to handle the file descriptor or path argument
pub enum PathOrFd<'a> {
    Fd(&'a std::fs::File),
    Path(Cow<'a, CStr>),
}
impl<'a> PathOrFd<'a> {

    /// Use the interior data within a call.
    ///
    /// This method exists as a way for FFI to safetly use the interior data
    /// while ensuring the created path outlives the FFI call, without restoring
    /// to adding a bunch of explict `drop` statements into code.
    pub fn visit<F,O>(&self, lambda: F) -> O
    where
        F: FnOnce(&Self) -> O,
    {
        lambda(self)
    }
}

/// Interface to handle both paths & file descriptors
pub trait AsPathOrFd<'a> {
    fn as_repr(self) -> PathOrFd<'a>;
}

impl<'a> AsPathOrFd<'a> for &'a std::fs::File {
    fn as_repr(self) -> PathOrFd<'a> { PathOrFd::Fd(self) }
}
impl<'a, T: GetCStr<'a>> AsPathOrFd<'a> for T {
    fn as_repr(self) -> PathOrFd<'a> { PathOrFd::Path(self.get_cstr()) }
}

/// Generic method to convert "something" into a CStr"
///
/// Will panic if null bytes are present within the string.
pub trait GetCStr<'a> {
    fn get_cstr(self) -> Cow<'a, CStr>;
}

impl<'a> GetCStr<'a> for &'a CStr {
    fn get_cstr(self) -> Cow<'a, CStr> { Cow::Borrowed(self) }
}
impl<'a> GetCStr<'a> for &'a CString {
    fn get_cstr(self) -> Cow<'a, CStr> { Cow::Borrowed(self.as_c_str()) }
}
impl GetCStr<'static> for CString {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(self) }
}
impl<'a> GetCStr<'a> for Cow<'a, CStr> {
    fn get_cstr(self) -> Cow<'a, CStr> { self }
}
impl<'a> GetCStr<'a> for &'a Cow<'a, CStr> {
    fn get_cstr(self) -> Cow<'a, CStr> {
        match self {
            Cow::Borrowed(s) => Cow::Borrowed(s),
            Cow::Owned(s)    => Cow::Borrowed(s.as_c_str()),
        }
    }
}
impl GetCStr<'static> for &str {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::from_str(self).unwrap()) }
}
impl GetCStr<'static> for &String {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::from_str(self.as_str()).unwrap()) }
}
impl GetCStr<'static> for String {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::from_str(self.as_str()).unwrap()) }
}
impl GetCStr<'static> for Cow<'_, str> {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::from_str(self.as_ref()).unwrap()) }
}
impl GetCStr<'static> for &Cow<'_, str> {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::from_str(self.as_ref()).unwrap()) }
}
impl GetCStr<'static> for &OsStr {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::new(self.as_encoded_bytes()).unwrap()) }
}
impl GetCStr<'static> for &OsString {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::new(self.as_encoded_bytes()).unwrap()) }
}
impl GetCStr<'static> for OsString {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::new(self.as_encoded_bytes()).unwrap()) }
}
impl GetCStr<'static> for Cow<'_, OsStr> {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::new(self.as_encoded_bytes()).unwrap()) }
}
impl GetCStr<'static> for &Cow<'_, OsStr> {
    fn get_cstr(self) -> Cow<'static, CStr> { Cow::Owned(CString::new(self.as_encoded_bytes()).unwrap()) }
}
