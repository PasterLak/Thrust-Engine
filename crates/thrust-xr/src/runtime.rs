use crate::failed;
use openxr as xr;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

type Negotiate = xr::sys::pfn::NegotiateLoaderRuntimeInterface;

const INTERFACE: u32 = 1;

pub(crate) fn connect() -> Result<xr::Entry> {
    let manifest = thrust_platform::headset_runtime()
        .ok_or_else(|| Error::new("xr.no_runtime", "no OpenXR runtime is installed or active"))?;
    let text =
        std::fs::read_to_string(&manifest).map_err(Error::wrap("xr.no_runtime", manifest.display()))?;
    let library = library_path(&manifest, &text)?;
    let library = open(&library).map_err(Error::wrap("xr.no_runtime", library.display()))?;
    let library = Box::leak(Box::new(library));
    let negotiate = unsafe { library.get::<Negotiate>(b"xrNegotiateLoaderRuntimeInterface\0") }
        .map_err(Error::wrap("xr.no_runtime", "not an OpenXR runtime"))?;
    let offer = xr::sys::NegotiateLoaderInfo {
        struct_type: xr::sys::NegotiateLoaderInfo::TYPE,
        struct_version: xr::sys::NegotiateLoaderInfo::VERSION,
        struct_size: size_of::<xr::sys::NegotiateLoaderInfo>(),
        min_interface_version: INTERFACE,
        max_interface_version: INTERFACE,
        min_api_version: xr::Version::new(1, 0, 0),
        max_api_version: xr::Version::new(1, 0x3ff, 0xfff),
    };
    let mut answer = xr::sys::NegotiateRuntimeRequest {
        struct_type: xr::sys::NegotiateRuntimeRequest::TYPE,
        struct_version: xr::sys::NegotiateRuntimeRequest::VERSION,
        struct_size: size_of::<xr::sys::NegotiateRuntimeRequest>(),
        runtime_interface_version: 0,
        runtime_api_version: xr::Version::new(0, 0, 0),
        get_instance_proc_addr: None,
    };
    let result = unsafe { negotiate(&offer, &mut answer) };
    let functions = answer
        .get_instance_proc_addr
        .filter(|_| result.into_raw() >= 0 && answer.runtime_interface_version == INTERFACE)
        .ok_or_else(|| Error::new("xr.no_runtime", format!("the runtime refused: {result}")))?;
    unsafe { xr::Entry::from_get_instance_proc_addr(functions, &()) }.map_err(failed("connect"))
}

fn library_path(manifest: &Path, text: &str) -> Result<PathBuf> {
    let bad = || {
        Error::new(
            "xr.no_runtime",
            format!("{} names no library", manifest.display()),
        )
    };
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(|_| bad())?;
    let path = parsed["runtime"]["library_path"].as_str().ok_or_else(bad)?;
    let beside = path.contains(['/', '\\']);
    Ok(match manifest.parent() {
        Some(folder) if beside => folder.join(path),
        _ => path.into(),
    })
}

#[cfg(windows)]
fn open(path: &Path) -> std::result::Result<libloading::Library, libloading::Error> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
    unsafe { Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }.map(Into::into)
}

#[cfg(not(windows))]
fn open(path: &Path) -> std::result::Result<libloading::Library, libloading::Error> {
    unsafe { libloading::Library::new(path) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_library_lies_beside_its_manifest() {
        let find = |text| library_path(Path::new("/xr/active.json"), text);
        let relative = find(r#"{"runtime": {"library_path": "./run/a.so"}}"#).unwrap();
        assert_eq!(relative, Path::new("/xr/./run/a.so"));
        let absolute = find(r#"{"runtime": {"library_path": "/usr/lib/a.so"}}"#).unwrap();
        assert_eq!(absolute, Path::new("/usr/lib/a.so"));
        let named = find(r#"{"runtime": {"library_path": "a.so"}}"#).unwrap();
        assert_eq!(named, Path::new("a.so"));
        assert_eq!(find("{}").unwrap_err().code, "xr.no_runtime");
    }
}
