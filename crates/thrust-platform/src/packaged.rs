use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PackagedFile {
    pub path: PathBuf,
    pub part: Range<u64>,
}

#[cfg(not(target_os = "android"))]
pub fn packaged_file(name: &str) -> Option<PackagedFile> {
    let program = std::env::current_exe().ok()?;
    let beside = program.parent()?;
    let folder = if cfg!(target_os = "ios") {
        beside.to_owned()
    } else {
        beside.join("assets")
    };
    within(&folder.join(name))
}

#[cfg(not(target_os = "android"))]
fn within(path: &std::path::Path) -> Option<PackagedFile> {
    let found = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    Some(PackagedFile {
        path: path.to_owned(),
        part: 0..found.len(),
    })
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn only_files_are_found_and_they_are_whole() {
        let program = std::env::current_exe().unwrap();
        let length = std::fs::metadata(&program).unwrap().len();
        let found = within(&program).unwrap();
        assert_eq!((found.path.as_path(), found.part), (program.as_path(), 0..length));
        assert_eq!(within(program.parent().unwrap()), None);
        assert_eq!(packaged_file("no such file"), None);
    }
}
