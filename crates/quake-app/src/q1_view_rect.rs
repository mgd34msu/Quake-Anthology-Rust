
// ---------------------------------------------------------------------------
// Q1 view rectangle
// ---------------------------------------------------------------------------
//
// Port of `q1ViewRectangle` (`app/bootstrap/q1-client-settings.ts`): the
// `viewsize` cvar (30..120) and the intermission view carve the frame.

use crate::ui_layout::Rect;

/// `q1ViewRectangle`.
pub fn q1_view_rectangle(area: Rect, viewsize: f64, intermission: bool, overlay_status: bool) -> Rect {
    let size = if intermission { 120.0 } else { viewsize.clamp(30.0, 120.0) };
    let lines = if size >= 120.0 { 0.0 } else if size >= 110.0 { 24.0 } else { 48.0 };
    let available = (area.height - if overlay_status && size >= 100.0 { 0.0 } else { lines }).max(1.0);
    let fraction = size.min(100.0) / 100.0;
    let width = area.width.min((area.width * fraction).trunc().max(96.0));
    let height = (area.height * fraction).trunc().min(available).max(1.0);
    Rect {
        x: area.x + ((area.width - width) / 2.0).trunc(),
        y: area.y + if size >= 100.0 { 0.0 } else { ((available - height) / 2.0).trunc() },
        width,
        height,
    }
}

#[cfg(test)]
mod tests_q1vr {
    use super::*;

    #[test]
    fn full_view() {
        let area = Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let rect = q1_view_rectangle(area, 120.0, false, false);
        assert_eq!(rect.width, 640.0);
        assert_eq!(rect.height, 480.0);
        assert_eq!(rect.x, 0.0);
        assert_eq!(rect.y, 0.0);
    }

    #[test]
    fn intermission_forces_full() {
        let area = Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let rect = q1_view_rectangle(area, 30.0, true, false);
        assert_eq!(rect.width, 640.0);
    }

    #[test]
    fn small_view_centers() {
        let area = Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let rect = q1_view_rectangle(area, 60.0, false, false);
        assert_eq!(rect.width, 384.0);
        assert_eq!(rect.height, 288.0);
        assert_eq!(rect.x, 128.0);
        assert_eq!(rect.y, 72.0);
    }

    #[test]
    fn clamps_below_minimum() {
        let area = Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let rect = q1_view_rectangle(area, 10.0, false, false);
        assert_eq!(rect.width, 192.0);
    }
}
