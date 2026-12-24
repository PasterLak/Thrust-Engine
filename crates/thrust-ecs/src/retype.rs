use crate::component::IdSet;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownType {
    pub name: &'static str,
    pub live: bool,
}

impl World {
    pub(crate) fn live_components(&self) -> IdSet {
        let mut live = IdSet::default();
        for archetype in self.archetypes.iter().filter(|archetype| archetype.len > 0) {
            live.union(&archetype.members);
        }
        for (id, set) in self.sparse.iter().enumerate() {
            if set.as_ref().is_some_and(|set| !set.entities().is_empty()) {
                live.insert(id as u32);
            }
        }
        live
    }

    pub fn known_types(&self) -> Vec<KnownType> {
        let live = self.live_components();
        let components = self.component_ids.values().map(|id| KnownType {
            name: self.components[id.0 as usize].name,
            live: live.contains(id.0),
        });
        let resources = self.resource_ids.values().map(|&id| KnownType {
            name: self.resource_names[id as usize],
            live: self.resources[id as usize].is_some(),
        });
        components.chain(resources).collect()
    }

    pub fn forget_unused_types(&mut self, forget: impl Fn(&str) -> bool) {
        let live = self.live_components();
        let components = &self.components;
        self.component_ids
            .retain(|_, id| live.contains(id.0) || !forget(components[id.0 as usize].name));
        let (resources, names) = (&self.resources, &self.resource_names);
        self.resource_ids
            .retain(|_, id| resources[*id as usize].is_some() || !forget(names[*id as usize]));
        self.bundle_ids.clear();
        self.bundles.clear();
        self.transitions.clear();
        self.insert_edges.clear();
        self.remove_edges.clear();
    }
}
