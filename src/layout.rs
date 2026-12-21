//! Window layout: the toolbar strip at the bottom, the play area above it, and where the
//! sandbox sits inside the play area. Sizes named `_px` are physical pixels; the toolbar
//! layout is in logical pixels, as imgui uses them.

use crate::sandbox::{SANDBOX_HEIGHT, SANDBOX_WIDTH};

pub const BUTTON_SIZE: [f32; 2] = [76.0, 92.0];
pub const GAP: f32 = 6.0;
pub const PADDING: f32 = 8.0;
pub const CONTROLS_SIZE: [f32; 2] = [200.0, 92.0];
pub const TOOL_COUNT: usize = 14;

/// Logical pixels, positions relative to the toolbar's top-left corner.
pub struct ToolbarLayout {
    pub height: f32,
    pub tools: Vec<[f32; 2]>,
    pub controls: [f32; 2],
}

/// Lay the tool buttons out left to right, wrapping onto new rows, with the controls
/// right-aligned on the last row, or on a row of their own if they do not fit.
pub fn toolbar_layout(width: f32, tool_count: usize) -> ToolbarLayout {
    let available = width - 2.0 * PADDING;
    let step = [BUTTON_SIZE[0] + GAP, BUTTON_SIZE[1] + GAP];
    let per_row = (((available + GAP) / step[0]).floor() as usize).max(1);

    let tools: Vec<[f32; 2]> = (0..tool_count)
        .map(|i| {
            let (row, column) = (i / per_row, i % per_row);
            [
                PADDING + column as f32 * step[0],
                PADDING + row as f32 * step[1],
            ]
        })
        .collect();

    let mut rows = ((tool_count + per_row - 1) / per_row).max(1);
    let in_last_row = tool_count - (rows - 1) * per_row;
    let last_row_used = in_last_row as f32 * step[0] - GAP;
    let controls_x = (width - PADDING - CONTROLS_SIZE[0]).max(PADDING);
    if tool_count > 0 && last_row_used + GAP + CONTROLS_SIZE[0] > available {
        rows += 1;
    }
    let controls_row = rows - 1;

    ToolbarLayout {
        height: 2.0 * PADDING + rows as f32 * BUTTON_SIZE[1] + (rows - 1) as f32 * GAP,
        tools,
        controls: [controls_x, PADDING + controls_row as f32 * step[1]],
    }
}

/// The toolbar's height in physical pixels for a window `window_width_px` wide.
pub fn toolbar_height_px(window_width_px: u32, scale_factor: f64, visible: bool) -> u32 {
    if !visible {
        return 0;
    }
    let width = (window_width_px as f64 / scale_factor) as f32;
    (toolbar_layout(width, TOOL_COUNT).height as f64 * scale_factor).round() as u32
}

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The size of the area above the toolbar.
pub fn play_area(window_px: (u32, u32), toolbar_height_px: u32) -> (u32, u32) {
    (
        window_px.0.max(1),
        window_px.1.saturating_sub(toolbar_height_px).max(1),
    )
}

/// Whether a window position is inside the play area, where a click starts painting.
pub fn in_play_area(pos: (f64, f64), play_area: (u32, u32)) -> bool {
    pos.0 >= 0.0 && pos.1 >= 0.0 && pos.0 < play_area.0 as f64 && pos.1 < play_area.1 as f64
}

/// Where the sandbox is drawn inside the play area: the largest integer scale that fits,
/// centred, or a fractional fit when the play area is smaller than the sandbox.
pub fn sandbox_viewport(play_area: (u32, u32)) -> Rect {
    let (w, h) = (SANDBOX_WIDTH as f32, SANDBOX_HEIGHT as f32);
    let mut scale = (play_area.0 as f32 / w).min(play_area.1 as f32 / h);
    if scale >= 1.0 {
        scale = scale.floor();
    }
    let width = ((w * scale).round() as u32).min(play_area.0);
    let height = ((h * scale).round() as u32).min(play_area.1);
    Rect {
        x: (play_area.0 - width) / 2,
        y: (play_area.1 - height) / 2,
        width,
        height,
    }
}

/// The sandbox cell under a window position, clamped to the nearest cell when outside.
pub fn window_to_cell(pos: (f64, f64), viewport: Rect) -> (usize, usize) {
    let cell = |p: f64, start: u32, size: u32, cells: usize| {
        let c = ((p - start as f64) / size as f64 * cells as f64).floor();
        c.clamp(0.0, (cells - 1) as f64) as usize
    };
    (
        cell(pos.0, viewport.x, viewport.width, SANDBOX_WIDTH),
        cell(pos.1, viewport.y, viewport.height, SANDBOX_HEIGHT),
    )
}

/// The window size that makes the play area an exact multiple of the sandbox size, when
/// the play area is within 20% of one. `None` when no change is needed.
pub fn snap_window_size(
    window_px: (u32, u32),
    scale_factor: f64,
    toolbar_visible: bool,
) -> Option<(u32, u32)> {
    let toolbar = toolbar_height_px(window_px.0, scale_factor, toolbar_visible);
    let (play_width, play_height) = play_area(window_px, toolbar);
    let width_ratio = (play_width.max(SANDBOX_WIDTH as u32)) as f64 / SANDBOX_WIDTH as f64;
    let height_ratio = (play_height.max(SANDBOX_HEIGHT as u32)) as f64 / SANDBOX_HEIGHT as f64;
    let close = |r: f64| r.fract() < 0.2 || r.fract() > 0.8;
    if !(close(width_ratio) && close(height_ratio)) {
        return None;
    }
    let width = width_ratio.round() as u32 * SANDBOX_WIDTH as u32;
    let height = height_ratio.round() as u32 * SANDBOX_HEIGHT as u32
        + toolbar_height_px(width, scale_factor, toolbar_visible);
    if (width, height) == window_px {
        None
    } else {
        Some((width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_row_at_default_width() {
        let l = toolbar_layout(1440.0, 14);
        assert_eq!(l.height, 108.0);
        assert_eq!(l.tools[0], [8.0, 8.0]);
        assert_eq!(l.tools[13], [1074.0, 8.0]);
        assert_eq!(l.controls, [1232.0, 8.0]);
    }

    #[test]
    fn wraps_to_two_rows_at_960() {
        let l = toolbar_layout(960.0, 14);
        assert_eq!(l.height, 206.0);
        assert_eq!(l.tools[10], [828.0, 8.0]);
        assert_eq!(l.tools[11], [8.0, 106.0]);
        assert_eq!(l.controls, [752.0, 106.0]);
    }

    #[test]
    fn controls_get_own_row_at_480() {
        let l = toolbar_layout(480.0, 14);
        assert_eq!(l.height, 402.0);
        assert_eq!(l.tools[13], [254.0, 204.0]);
        assert_eq!(l.controls, [272.0, 302.0]);
    }

    #[test]
    fn toolbar_height_px_hidpi() {
        assert_eq!(toolbar_height_px(2160, 1.5, true), 162);
        assert_eq!(toolbar_height_px(1800, 1.25, true), 135);
        assert_eq!(toolbar_height_px(1440, 1.0, false), 0);
    }

    #[test]
    fn play_area_subtracts_toolbar() {
        assert_eq!(play_area((1440, 918), 108), (1440, 810));
    }

    #[test]
    fn viewport_integer_scale_centred() {
        assert_eq!(
            sandbox_viewport((1440, 810)),
            Rect {
                x: 0,
                y: 0,
                width: 1440,
                height: 810
            }
        );
        assert_eq!(
            sandbox_viewport((1000, 700)),
            Rect {
                x: 0,
                y: 68,
                width: 1000,
                height: 563
            }
        );
    }

    #[test]
    fn viewport_fits_below_1x() {
        assert_eq!(
            sandbox_viewport((400, 200)),
            Rect {
                x: 22,
                y: 0,
                width: 356,
                height: 200
            }
        );
    }

    #[test]
    fn window_to_cell_maps_through_viewport() {
        let v = Rect {
            x: 20,
            y: 80,
            width: 960,
            height: 540,
        };
        assert_eq!(window_to_cell((25.0, 85.0), v), (7, 7));
        assert_eq!(window_to_cell((979.0, 619.0), v), (1438, 808));
    }

    #[test]
    fn window_to_cell_clamps() {
        let v = Rect {
            x: 20,
            y: 80,
            width: 960,
            height: 540,
        };
        assert_eq!(window_to_cell((0.0, 0.0), v), (0, 0));
        assert_eq!(window_to_cell((-50.0, 5000.0), v), (0, 809));
        assert_eq!(window_to_cell((5000.0, 700.0), v), (1439, 809));
    }

    #[test]
    fn press_counts_only_inside_play_area() {
        assert!(in_play_area((10.0, 809.5), (1440, 810)));
        assert!(!in_play_area((10.0, 810.0), (1440, 810)));
        assert!(!in_play_area((-1.0, 5.0), (1440, 810)));
        assert!(!in_play_area((1440.0, 5.0), (1440, 810)));
    }

    #[test]
    fn snaps_play_area_and_adds_toolbar() {
        assert_eq!(snap_window_size((1445, 925), 1.0, true), Some((1440, 918)));
        assert_eq!(snap_window_size((1440, 918), 1.0, true), None);
        assert_eq!(snap_window_size((1800, 918), 1.0, true), None);
        assert_eq!(snap_window_size((1445, 815), 1.0, false), Some((1440, 810)));
    }
}
