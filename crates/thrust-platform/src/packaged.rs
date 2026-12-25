use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PackagedFile {
    pub path: PathBuf,
    pub part: Range<u64>,
}
