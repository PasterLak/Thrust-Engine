use std::ffi::c_void;
use thrust_core::{Error, Result};

#[derive(Debug)]
pub struct GuestGl {
    #[cfg_attr(not(windows), allow(dead_code))]
    handles: [*const c_void; 2],
}

#[cfg(windows)]
impl GuestGl {
    pub fn current() -> Result<Self> {
        let handles = super::hidden::current();
        if handles.iter().any(|handle| handle.is_null()) {
            return Err(Error::new(
                "gl.context",
                "no OpenGL context is current on this thread",
            ));
        }
        Ok(Self { handles })
    }

    pub fn native(&self) -> [*const c_void; 2] {
        self.handles
    }

    pub fn make_current(&self) -> Result<()> {
        if super::hidden::current() == self.handles || super::hidden::choose(self.handles) {
            return Ok(());
        }
        Err(Error::new(
            "gl.context",
            "the context of the program cannot be made current",
        ))
    }
}

#[cfg(not(windows))]
impl GuestGl {
    pub fn current() -> Result<Self> {
        Err(Error::new(
            "gl.context",
            "the context of another program is taken only on Windows",
        ))
    }

    pub fn native(&self) -> [*const c_void; 2] {
        self.handles
    }

    pub fn make_current(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_thread_without_a_context_has_no_guest() {
        let found = std::thread::spawn(|| GuestGl::current().map(|_| ()).unwrap_err().code);
        assert_eq!(found.join().unwrap(), "gl.context");
    }
}
