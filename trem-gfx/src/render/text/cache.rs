//! The layouts made lately, so a frame shapes only the text that changed.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use super::{FontFamily, TextLayout, TextStyle};

const MAX: usize = 512;

/// What is done with text wider than its place. The widths are bits, to be compared and
/// hashed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    OneLine,
    Wrap(u32),
    Truncate(u32),
}

/// Everything in a [`TextStyle`] that changes the layout: how it is aligned does not.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Shape {
    family: FontFamily,
    weight: u16,
    size: u32,
    spacing: u32,
    line_height: u32,
    tabular: bool,
    fit: Fit,
}

pub struct LayoutKey<'a> {
    text: &'a str,
    shape: Shape,
    hash: u64,
}

impl<'a> LayoutKey<'a> {
    /// `weight` and `line_height` are the ones shaped with, not the style's own.
    pub fn new(text: &'a str, style: &TextStyle, weight: u16, line_height: f32, fit: Fit) -> Self {
        let shape = Shape {
            family: style.family,
            weight,
            size: style.size.to_bits(),
            spacing: style.letter_spacing.to_bits(),
            line_height: line_height.to_bits(),
            tabular: style.tabular,
            fit,
        };
        let mut hasher = DefaultHasher::new();
        (text, shape).hash(&mut hasher);
        Self {
            text,
            shape,
            hash: hasher.finish(),
        }
    }
}

struct Slot {
    text: String,
    shape: Shape,
    layout: Arc<TextLayout>,
    /// When it was last asked for.
    tick: u64,
}

/// By the key's hash, so that looking one up copies no text. Two keys with one hash take
/// turns in its slot.
#[derive(Default)]
pub struct LayoutCache {
    slots: HashMap<u64, Slot>,
    tick: u64,
}

impl LayoutCache {
    pub fn get(&mut self, key: &LayoutKey) -> Option<Arc<TextLayout>> {
        self.tick = self.tick.wrapping_add(1);
        let slot = self.slots.get_mut(&key.hash)?;
        if slot.shape != key.shape || slot.text != key.text {
            return None;
        }
        slot.tick = self.tick;
        Some(Arc::clone(&slot.layout))
    }

    pub fn insert(&mut self, key: &LayoutKey, layout: TextLayout) -> Arc<TextLayout> {
        let layout = Arc::new(layout);
        let slot = Slot {
            text: key.text.to_string(),
            shape: key.shape,
            layout: Arc::clone(&layout),
            tick: self.tick,
        };
        self.slots.insert(key.hash, slot);
        if self.slots.len() > MAX {
            let oldest = self.slots.iter().min_by_key(|(_, slot)| slot.tick);
            if let Some(hash) = oldest.map(|(hash, _)| *hash) {
                self.slots.remove(&hash);
            }
        }
        layout
    }
}
