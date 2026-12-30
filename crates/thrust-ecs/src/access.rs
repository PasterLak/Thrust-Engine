use crate::component::{ComponentId, IdSet};

#[derive(Clone, Default)]
pub struct QueryAccess {
    pub(crate) reads: IdSet,
    pub(crate) writes: IdSet,
    pub(crate) with: IdSet,
    pub(crate) without: IdSet,
    pub(crate) alias: Option<ComponentId>,
}

impl QueryAccess {
    pub(crate) fn read(&mut self, id: ComponentId) {
        if self.writes.contains(id.0) {
            self.alias = Some(id);
        }
        self.reads.insert(id.0);
        self.with.insert(id.0);
    }

    pub(crate) fn write(&mut self, id: ComponentId) {
        if self.writes.contains(id.0) || self.reads.contains(id.0) {
            self.alias = Some(id);
        }
        self.writes.insert(id.0);
        self.with.insert(id.0);
    }

    pub(crate) fn conflict(&self, other: &Self) -> Option<u32> {
        if self.with.intersects(&other.without) || other.with.intersects(&self.without) {
            return None;
        }
        self.writes
            .first_common(&other.writes)
            .or_else(|| self.writes.first_common(&other.reads))
            .or_else(|| self.reads.first_common(&other.writes))
    }
}

pub(crate) enum Conflict {
    Component(u32),
    Resource(u32),
    World,
}

#[derive(Clone, Default)]
pub struct SystemAccess {
    pub(crate) queries: Vec<QueryAccess>,
    pub(crate) resource_reads: IdSet,
    pub(crate) resource_writes: IdSet,
    pub(crate) exclusive: bool,
    pub(crate) commands: bool,
    pub(crate) streams: u64,
}

impl SystemAccess {
    pub(crate) fn conflict(&self, other: &Self) -> Option<Conflict> {
        if self.exclusive || other.exclusive {
            return Some(Conflict::World);
        }
        let resource = self
            .resource_writes
            .first_common(&other.resource_writes)
            .or_else(|| self.resource_writes.first_common(&other.resource_reads))
            .or_else(|| self.resource_reads.first_common(&other.resource_writes));
        if let Some(id) = resource {
            return Some(Conflict::Resource(id));
        }
        self.queries
            .iter()
            .flat_map(|query| other.queries.iter().map(move |other| query.conflict(other)))
            .flatten()
            .next()
            .map(Conflict::Component)
    }
}
