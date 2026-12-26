//! The clip a widget is drawn and hit within.

use super::Rect;
use crate::render::ClipPx;

/// Nested clips, each already cut by those around it.
#[derive(Clone, Debug, Default)]
pub struct ClipStack(Vec<Rect>);

impl ClipStack {
    pub fn push(&mut self, rect: Rect) {
        self.0.push(self.cut(rect));
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// What everything drawn now is cut to; None for the whole window.
    pub fn current(&self) -> Option<Rect> {
        self.0.last().copied()
    }

    /// The part of `rect` within the clip; [`Rect::ZERO`] when there is none.
    pub fn cut(&self, rect: Rect) -> Rect {
        match self.current() {
            None => rect,
            Some(clip) => clip.intersect(rect).unwrap_or(Rect::ZERO),
        }
    }
}

/// A clip in physical pixels.
pub fn to_px(clip: Option<Rect>, scale: f32, screen: [f32; 2]) -> ClipPx {
    let whole = ClipPx::screen(screen[0], screen[1]);
    match clip {
        None => whole,
        Some(rect) => ClipPx {
            aabb: rect.to_px(scale),
            ..whole
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_stack_intersects_and_restores() {
        let mut stack = ClipStack::default();
        assert!(stack.current().is_none());
        stack.push(Rect::new(0.0, 0.0, 100.0, 80.0));
        stack.push(Rect::new(40.0, 20.0, 100.0, 100.0));
        assert_eq!(stack.current(), Some(Rect::new(40.0, 20.0, 60.0, 60.0)));
        stack.push(Rect::new(50.0, 30.0, 20.0, 20.0));
        assert_eq!(stack.current(), Some(Rect::new(50.0, 30.0, 20.0, 20.0)));
        stack.pop();
        assert_eq!(stack.current(), Some(Rect::new(40.0, 20.0, 60.0, 60.0)));
        stack.pop();
        stack.pop();
        assert!(stack.current().is_none());
        stack.pop();
        stack.push(Rect::new(0.0, 0.0, 10.0, 10.0));
        stack.push(Rect::new(20.0, 20.0, 5.0, 5.0));
        assert_eq!(stack.current(), Some(Rect::ZERO));
        // Nothing within a clip with nothing in it.
        stack.push(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(stack.current(), Some(Rect::ZERO));
    }
}
