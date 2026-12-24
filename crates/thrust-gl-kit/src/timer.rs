use crate::context::{Gl, missing};
use glow::HasContext;
use thrust_core::Result;

const LATENCY: usize = 5;

pub struct GpuTimer {
    queries: [glow::Query; LATENCY],
    pending: [bool; LATENCY],
    next: usize,
    running: bool,
}

impl GpuTimer {
    pub fn new(gl: &Gl) -> Result<Self> {
        let create = || unsafe { gl.raw.create_query() }.map_err(missing("timer query"));
        Ok(Self {
            queries: [create()?, create()?, create()?, create()?, create()?],
            pending: [false; LATENCY],
            next: 0,
            running: false,
        })
    }

    pub fn begin(&mut self, gl: &Gl) -> Option<f32> {
        let query = self.queries[self.next];
        let mut elapsed = None;
        if self.pending[self.next] {
            unsafe {
                if gl
                    .raw
                    .get_query_parameter_u32(query, glow::QUERY_RESULT_AVAILABLE)
                    == 0
                {
                    return None;
                }
                let nanoseconds = gl.raw.get_query_parameter_u32(query, glow::QUERY_RESULT);
                elapsed = Some(nanoseconds as f32 * 1e-6);
            }
        }
        unsafe { gl.raw.begin_query(glow::TIME_ELAPSED, query) };
        self.running = true;
        elapsed
    }

    pub fn end(&mut self, gl: &Gl) {
        if self.running {
            unsafe { gl.raw.end_query(glow::TIME_ELAPSED) };
            self.pending[self.next] = true;
            self.next = (self.next + 1) % LATENCY;
            self.running = false;
        }
    }
}
