//! What the pointer is over and does, one window at a time.

use std::collections::HashMap;

use super::{Rect, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interaction {
    pub hovered: bool,
    pub pressed: bool,
    pub clicked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Default,
    Pointer,
}

struct HitNode {
    id: WidgetId,
    rect: Rect,
}

/// One window's interaction. There is one [`Ui`] for all the windows, so they share the
/// glyph atlas, the images and the pipelines; each window keeps this and swaps it in.
pub struct InputState {
    pointer_x: f32,
    pointer_y: f32,
    mouse_down: bool,
    mouse_pressed: bool,
    mouse_released: bool,
    wheel_y: f32,
    hover: Option<WidgetId>,
    pressed: Option<WidgetId>,
    nodes: Vec<HitNode>,
    scrolls: HashMap<WidgetId, f32>,
    cursor: CursorKind,
    tooltip: Option<String>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            pointer_x: -1.0e6,
            pointer_y: -1.0e6,
            mouse_down: false,
            mouse_pressed: false,
            mouse_released: false,
            wheel_y: 0.0,
            hover: None,
            pressed: None,
            nodes: Vec::new(),
            scrolls: HashMap::new(),
            cursor: CursorKind::Default,
            tooltip: None,
        }
    }
}

impl InputState {
    /// A new frame: its widgets say again where they are and what the pointer is there.
    pub(super) fn begin(&mut self) {
        self.nodes.clear();
        self.cursor = CursorKind::Default;
        self.tooltip = None;
    }

    /// The topmost widget at a point.
    fn at(&self, x: f32, y: f32) -> Option<WidgetId> {
        self.nodes
            .iter()
            .rev()
            .find(|node| node.rect.contains(x, y))
            .map(|node| node.id)
    }
}

impl Ui {
    /// Put a window's interaction in, and get the previous one back.
    pub fn swap_input(&mut self, other: &mut InputState) {
        std::mem::swap(&mut self.input, other);
    }

    pub fn current_hover(&self) -> Option<WidgetId> {
        self.input.hover
    }

    /// What the pointer would be over at this point, by the last frame's widgets.
    pub fn hover_at(&self, x: f32, y: f32) -> Option<WidgetId> {
        self.input.at(x, y)
    }

    pub fn end(&mut self) {
        let input = &mut self.input;
        input.hover = input.at(input.pointer_x, input.pointer_y);
        if input.mouse_pressed {
            input.pressed = input.hover;
        }
        if !input.mouse_down {
            input.pressed = None;
        }
        input.mouse_pressed = false;
        input.mouse_released = false;
        input.wheel_y = 0.0;
    }

    pub fn set_pointer(&mut self, x: f32, y: f32) {
        self.input.pointer_x = x;
        self.input.pointer_y = y;
    }

    pub fn set_buttons(&mut self, down: bool, pressed: bool, released: bool) {
        self.input.mouse_down = down;
        self.input.mouse_pressed = pressed;
        self.input.mouse_released = released;
    }

    pub fn add_wheel(&mut self, dy: f32) {
        if dy.is_finite() {
            self.input.wheel_y += dy;
        }
    }

    /// The press of this frame, whatever is under it.
    pub fn mouse_just_pressed(&self) -> bool {
        self.input.mouse_pressed
    }

    pub fn mouse_just_released(&self) -> bool {
        self.input.mouse_released
    }

    pub fn pointer(&self) -> (f32, f32) {
        (self.input.pointer_x, self.input.pointer_y)
    }

    pub fn cursor(&self) -> CursorKind {
        self.input.cursor
    }

    pub fn set_cursor(&mut self, cursor: CursorKind) {
        self.input.cursor = cursor;
    }

    pub fn set_tooltip(&mut self, text: &str) {
        self.input.tooltip = Some(text.to_string());
    }

    pub fn tooltip(&self) -> Option<&str> {
        self.input.tooltip.as_deref()
    }

    pub fn hit(&mut self, id: WidgetId, rect: Rect) -> Interaction {
        let rect = self.clips.cut(rect);
        self.input.nodes.push(HitNode { id, rect });
        Interaction {
            hovered: self.input.hover == Some(id),
            pressed: self.input.pressed == Some(id) && self.input.mouse_down,
            clicked: self.input.pressed == Some(id)
                && self.input.mouse_released
                && rect.contains(self.input.pointer_x, self.input.pointer_y),
        }
    }

    /// A scrolled area's offset. The wheel counts anywhere in `area`, on the rows inside
    /// it as well.
    pub fn scroll_offset(&mut self, id: WidgetId, area: Rect, max_offset: f32) -> f32 {
        let max_offset = if max_offset.is_finite() {
            max_offset.max(0.0)
        } else {
            0.0
        };
        let hovered = area.contains(self.input.pointer_x, self.input.pointer_y);
        let wheel = self.input.wheel_y;
        let slot = self.input.scrolls.entry(id).or_insert(0.0);
        if hovered {
            *slot += wheel;
        }
        *slot = slot.clamp(0.0, max_offset);
        *slot
    }
}
