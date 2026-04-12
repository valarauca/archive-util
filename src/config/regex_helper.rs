
use std::{
    path::Path,
    ffi::OsStr,
};
use clap::{
    error::{ErrorKind},
};

use regex::Regex;

#[derive(Clone,Copy,PartialEq,PartialOrd,Eq,Ord,Debug)]
pub enum Component {
    FileName,
    Parent,
    Everything,
    Extension,
}
impl Component {

    fn relevant<'a>(&self, p: &'a Path) -> Option<&'a str> {
        let arg: &'a OsStr = match self {
            Self::FileName => p.file_name()?,
            Self::Parent => p.parent()?.as_os_str(),
            Self::Extension => p.extension()?,
            Self::Everything => p.as_os_str(),
        };
        arg.to_str()
    }
}

#[derive(Clone,Debug)]
pub struct RegexFilter {
    pub component: Component,
    pub regex: Regex,
    pub inverted: bool,
}
impl std::cmp::PartialEq for RegexFilter {
    fn eq(&self, other: &Self) -> bool {
        self.component == other.component
            &&
        self.regex.as_str() == other.regex.as_str()
            &&
        self.inverted == other.inverted
    }
}
impl Eq for RegexFilter { }
impl std::cmp::PartialOrd for RegexFilter {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl std::cmp::Ord for RegexFilter {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match self.regex.as_str().cmp(other.regex.as_str()) {
            std::cmp::Ordering::Equal => { },
            x => return x,
        };
        match self.component.cmp(&other.component) {
            std::cmp::Ordering::Equal => { },
            x => return x,
        };
        self.inverted.cmp(&other.inverted)
    }
}
impl RegexFilter {
    pub fn is_match(&self, path: &Path) -> bool {
        let relevant = match self.component.relevant(path) {
            None => return false,
            Some(p) => p,
        };
        let is_a_match = self.regex.is_match(relevant);
        if self.inverted { !is_a_match } else { is_a_match }
    }
}

impl clap::builder::ValueParserFactory for RegexFilter {
    type Parser = RegexValueParser;
    fn value_parser() -> Self::Parser {
        RegexValueParser::default()
    }
}

#[derive(Clone,Copy,Debug,Default)]
pub struct RegexValueParser {
    _sized: u8,
}
impl clap::builder::TypedValueParser for RegexValueParser {
    type Value = RegexFilter;
    fn parse_ref(&self, _: &clap::Command, arg: Option<&clap::Arg>, value: &OsStr) -> Result<Self::Value,clap::Error> {
        let (inverted, case_insensative, component) = match arg.map(|a| a.get_long()).flatten() {
            Some("iext") => (false,true, Component::Extension),
            Some("ext") => (false,false, Component::Extension),
            Some("not-ext") => (true, false, Component::Extension),
            Some("not-iext") => (true, true, Component::Everything),
            Some("regex") => (false, false, Component::Everything),
            Some("iregex") => (false, true, Component::Everything),
            Some("not-regex") => (true, false, Component::Everything),
            Some("not-iregex") => (true, true, Component::Everything),
            Some("name") => (false, false, Component::FileName),
            Some("iname") => (false, true, Component::FileName),
            Some("not-name") => (true, false, Component::FileName),
            Some("not-iname") => (true, true, Component::FileName),
            Some("parent") => (false, false, Component::Parent),
            Some("iparent") => (false, true, Component::Parent),
            Some("not-parent") => (true, false, Component::Parent),
            Some("not-iparent") => (true, true, Component::Parent),
            _ => (false,false, Component::Everything),
        };
        let text = value.to_str()
            .ok_or_else(|| clap::Error::raw(ErrorKind::InvalidValue, format!("value: '{}' is an invalid utf8 string", value.to_string_lossy())))?;
        let mut builder = regex::RegexBuilder::new(text);
        if case_insensative {
            builder.case_insensitive(true);
        }
        let regex = builder.build()
            .map_err(|e| clap::Error::raw(ErrorKind::InvalidValue, format!("value: '{}' is invalid. Not a wellformed regex. '{:?}'", text, e)))?;
        Ok(RegexFilter { regex, component, inverted })
    }
}


