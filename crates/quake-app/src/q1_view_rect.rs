// ---------------------------------------------------------------------------
// Q1 view rectangle
// ---------------------------------------------------------------------------
//
// Port of `q1ViewRectangle` (`app/bootstrap/q1-client-settings.ts`): the
// `viewsize` cvar (30..120) and the intermission view carve the frame.

use crate::ui_layout::Rect;

/// `q1ViewRectangle`.
pub fn q1_view_rectangle(
    area: Rect,
    viewsize: f64,
    intermission: bool,
    overlay_status: bool,
) -> Rect {
    let size = if intermission {
        120.0
    } else {
        viewsize.clamp(30.0, 120.0)
    };
    let lines = if size >= 120.0 {
        0.0
    } else if size >= 110.0 {
        24.0
    } else {
        48.0
    };
    let available = (area.height
        - if overlay_status && size >= 100.0 {
            0.0
        } else {
            lines
        })
    .max(1.0);
    let fraction = size.min(100.0) / 100.0;
    let width = area.width.min((area.width * fraction).trunc().max(96.0));
    let height = (area.height * fraction).trunc().min(available).max(1.0);
    Rect {
        x: area.x + ((area.width - width) / 2.0).trunc(),
        y: area.y
            + if size >= 100.0 {
                0.0
            } else {
                ((available - height) / 2.0).trunc()
            },
        width,
        height,
    }
}
