//! Pure cursor/scroll/rect math for the TUI — extracted so the resize-hardening
//! invariants are unit-testable without a terminal. See `super` (tui.rs).

use ratatui::layout::Rect;

/// Clamp a row cursor into `[0, len)`; empty lists park at 0 (render guards).
pub fn clamp_cursor(cur: usize, len: usize) -> usize {
    if len == 0 { 0 } else { cur.min(len - 1) }
}

/// Scroll offset keeping `cursor` visible in a window of `h` rows out of `len`,
/// clamped so the window never runs past the end (even for out-of-range
/// cursors).
pub fn scroll_offset(cursor: usize, top: usize, len: usize, h: usize) -> usize {
    if len == 0 || h == 0 {
        return 0;
    }
    let mut top = top.min(len.saturating_sub(1));
    if cursor < top {
        top = cursor;
    } else if cursor >= top + h {
        top = cursor + 1 - h;
    }
    top.min(len.saturating_sub(h))
}

/// Intersect two rects, or None when disjoint — guards every hand-built render
/// rect against a shrunken terminal (ratatui clips widgets, manual Rect math
/// in older code did not).
pub fn clip_rect(r: Rect, within: Rect) -> Option<Rect> {
    let x = r.x.max(within.x);
    let y = r.y.max(within.y);
    let x2 = (r.x + r.width).min(within.x + within.width);
    let y2 = (r.y + r.height).min(within.y + within.height);
    if x2 > x && y2 > y {
        Some(Rect { x, y, width: x2 - x, height: y2 - y })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_cursor_basics() {
        assert_eq!(clamp_cursor(5, 0), 0); // empty list parks at 0; render guards
        assert_eq!(clamp_cursor(3, 4), 3);
        assert_eq!(clamp_cursor(9, 4), 3); // shrink => clamp to last
        assert_eq!(clamp_cursor(0, 1), 0);
    }

    #[test]
    fn scroll_offset_keeps_cursor_visible() {
        // window of 3 over 10 rows
        assert_eq!(scroll_offset(0, 0, 10, 3), 0);
        assert_eq!(scroll_offset(2, 0, 10, 3), 0); // still visible at top
        assert_eq!(scroll_offset(3, 0, 10, 3), 1); // scrolled just enough
        assert_eq!(scroll_offset(9, 0, 10, 3), 7); // bottom row visible
        assert_eq!(scroll_offset(0, 5, 10, 3), 0); // cursor above window => scroll up
        assert_eq!(scroll_offset(2, 50, 10, 3), 2); // stale top beyond the end gets clamped away
        assert_eq!(scroll_offset(99, 0, 10, 3), 7); // out-of-range cursor (pre-clamp) stays sane
        assert_eq!(scroll_offset(3, 0, 0, 3), 0); // empty list
        assert_eq!(scroll_offset(3, 0, 10, 0), 0); // zero-height window
    }

    #[test]
    fn clip_rect_intersects() {
        let big = Rect::new(0, 0, 80, 24);
        assert_eq!(clip_rect(Rect::new(5, 5, 10, 4), big), Some(Rect::new(5, 5, 10, 4)));
        // partially outside => clipped, not dropped
        assert_eq!(clip_rect(Rect::new(78, 22, 10, 10), big), Some(Rect::new(78, 22, 2, 2)));
        // fully outside (tiny terminal shrank away from a stale rect) => None
        assert_eq!(clip_rect(Rect::new(100, 100, 5, 5), big), None);
        assert_eq!(clip_rect(Rect::new(0, 0, 0, 3), big), None); // zero area
    }
}
