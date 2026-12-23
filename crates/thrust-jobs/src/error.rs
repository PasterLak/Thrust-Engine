use std::fmt;

#[derive(Debug)]
pub enum JobsError {
    Spawn(std::io::Error),
    Cycle,
    UnknownNode(u32),
}

impl JobsError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Spawn(_) => "jobs.spawn",
            Self::Cycle => "jobs.cycle",
            Self::UnknownNode(_) => "jobs.unknown_node",
        }
    }
}

impl fmt::Display for JobsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(source) => write!(f, "a worker thread could not start: {source}"),
            Self::Cycle => write!(f, "the job graph has a cycle"),
            Self::UnknownNode(node) => write!(f, "an edge names job {node}, which does not exist"),
        }
    }
}

impl std::error::Error for JobsError {}
