//! The tiles of one kind: which have been asked for, which are on the GPU, and which go
//! first when they take too much of it.

use std::collections::HashMap;

use super::TileId;

/// A tile that failed is asked for again after this long, if it is still wanted.
const RETRY_MS: f64 = 10_000.0;

enum Slot<T> {
    Loading,
    Empty,
    Failed(f64),
    Ready {
        tile: T,
        bytes: u64,
        /// The frame that last drew it.
        used: u64,
    },
}

pub struct Store<T> {
    slots: HashMap<TileId, Slot<T>>,
    /// What the ready tiles hold on the GPU.
    bytes: u64,
    budget: u64,
}

impl<T> Store<T> {
    pub fn new(budget: u64) -> Self {
        Self {
            slots: HashMap::new(),
            bytes: 0,
            budget,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn get(&self, id: TileId) -> Option<&T> {
        match self.slots.get(&id) {
            Some(Slot::Ready { tile, .. }) => Some(tile),
            _ => None,
        }
    }

    /// Whether `id` is to be asked for now: never yet, or its last failure is a while ago.
    pub fn missing(&self, id: TileId, now_ms: f64) -> bool {
        match self.slots.get(&id) {
            None => true,
            Some(Slot::Failed(at)) => now_ms - at > RETRY_MS,
            _ => false,
        }
    }

    /// `id` has been asked for.
    pub fn loading(&mut self, id: TileId) {
        self.slots.insert(id, Slot::Loading);
    }

    /// `id` is on the GPU, and takes `bytes` there.
    pub fn ready(&mut self, id: TileId, tile: T, bytes: u64, tick: u64) {
        self.bytes += bytes;
        let used = tick;
        self.slots.insert(id, Slot::Ready { tile, bytes, used });
    }

    /// `id` has nothing in it.
    pub fn empty(&mut self, id: TileId) {
        self.slots.insert(id, Slot::Empty);
    }

    pub fn failed(&mut self, id: TileId, now_ms: f64) {
        self.slots.insert(id, Slot::Failed(now_ms));
    }

    /// Whether `id` has answered: loaded, empty or failed.
    pub fn answered(&self, id: TileId) -> bool {
        !matches!(self.slots.get(&id), None | Some(Slot::Loading))
    }

    /// What to draw for `wanted`: each tile if ready, else its nearest ready ancestor,
    /// else its ready children. Marks them used.
    pub fn choose(&mut self, wanted: &[TileId], tick: u64) -> Vec<TileId> {
        let ready = |id: &TileId| matches!(self.slots.get(id), Some(Slot::Ready { .. }));
        let mut draw: Vec<TileId> = Vec::with_capacity(wanted.len());
        for &id in wanted {
            if ready(&id) {
                draw.push(id);
                continue;
            }
            if matches!(self.slots.get(&id), Some(Slot::Empty)) {
                continue;
            }
            let ancestor = std::iter::successors(id.parent(), |up| up.parent())
                .take(6)
                .find(ready);
            if ancestor.is_some() {
                draw.extend(ancestor);
            } else if id.z < 22 {
                draw.extend(id.children().into_iter().filter(ready));
            }
        }
        // Two tiles can share an ancestor.
        draw.sort();
        draw.dedup();
        for id in &draw {
            if let Some(Slot::Ready { used, .. }) = self.slots.get_mut(id) {
                *used = tick;
            }
        }
        draw
    }

    /// Drop the tiles unused the longest until the rest fit the budget. What this frame
    /// uses stays whatever it takes.
    pub fn evict(&mut self, tick: u64) {
        if self.bytes <= self.budget {
            return;
        }
        let mut unused: Vec<(u64, TileId, u64)> = self
            .slots
            .iter()
            .filter_map(|(id, slot)| match slot {
                Slot::Ready { bytes, used, .. } if *used != tick => Some((*used, *id, *bytes)),
                _ => None,
            })
            .collect();
        unused.sort();
        for (_, id, bytes) in unused {
            if self.bytes <= self.budget {
                break;
            }
            self.slots.remove(&id);
            self.bytes = self.bytes.saturating_sub(bytes);
        }
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loading_tile_is_stood_in_for_by_its_parent_then_its_children() {
        let id = TileId {
            z: 7,
            x: 107,
            y: 55,
        };
        let mut store: Store<()> = Store::new(0);
        store.loading(id);
        assert!(store.choose(&[id], 1).is_empty());
        let parent = id.parent().unwrap();
        store.ready(parent, (), 0, 0);
        assert_eq!(store.choose(&[id], 1), vec![parent]);
        // One parent for two of its children is drawn once.
        assert_eq!(store.choose(&parent.children(), 1), vec![parent]);
        store.slots.remove(&parent);
        let kids = id.children();
        store.ready(kids[1], (), 0, 0);
        assert_eq!(store.choose(&[id], 1), vec![kids[1]]);
        store.ready(id, (), 0, 0);
        assert_eq!(store.choose(&[id], 1), vec![id]);
    }

    #[test]
    fn a_stand_in_is_at_most_six_levels_up() {
        let id = TileId { z: 9, x: 0, y: 0 };
        let up = |z| TileId { z, x: 0, y: 0 };
        let mut store: Store<()> = Store::new(0);
        store.ready(up(2), (), 0, 0);
        assert!(store.choose(&[id], 1).is_empty());
        store.ready(up(3), (), 0, 0);
        assert_eq!(store.choose(&[id], 1), vec![up(3)]);
        // Nothing stands in for a tile known to be empty.
        store.empty(id);
        assert!(store.choose(&[id], 1).is_empty());
    }

    #[test]
    fn eviction_keeps_what_this_frame_uses() {
        let mut store: Store<()> = Store::new(15);
        let a = TileId { z: 1, x: 0, y: 0 };
        let b = TileId { z: 1, x: 1, y: 0 };
        let c = TileId { z: 1, x: 0, y: 1 };
        store.ready(a, (), 10, 1);
        store.ready(b, (), 10, 2);
        store.ready(c, (), 10, 3);
        store.evict(3);
        assert_eq!(store.bytes(), 10);
        assert!(store.get(c).is_some());
        assert!(store.get(a).is_none() && store.get(b).is_none());
    }

    #[test]
    fn a_failed_tile_is_asked_for_again_after_a_while() {
        let id = TileId { z: 1, x: 0, y: 0 };
        let mut store: Store<()> = Store::new(0);
        assert!(store.missing(id, 0.0) && !store.answered(id));
        store.loading(id);
        assert!(!store.missing(id, 0.0) && !store.answered(id));
        store.failed(id, 0.0);
        assert!(!store.missing(id, RETRY_MS) && store.answered(id));
        assert!(store.missing(id, RETRY_MS + 1.0));
    }
}
