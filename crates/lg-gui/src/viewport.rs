use eframe::egui::{Pos2, Rect};

/// Minimum allowed zoom scale (pixels per millimeter).
pub const MIN_SCALE_PX_PER_MM: f64 = 0.005;
/// Maximum allowed zoom scale (pixels per millimeter).
pub const MAX_SCALE_PX_PER_MM: f64 = 250.0;

/// Pure 2D camera mapping Y-up CNC world coordinates (mm) to Y-down screen coordinates (px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportTransform {
    /// World point (in mm) anchored at the center of the viewport rectangle.
    pub center_mm: [f64; 2],
    /// Zoom factor in screen pixels per millimeter.
    pub scale_px_per_mm: f64,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            center_mm: [762.0, 1524.0],
            scale_px_per_mm: 0.25,
        }
    }
}

impl ViewportTransform {
    /// Map CNC world coordinates `(x_mm, y_mm)` (Y-up) into screen pixels (Y-down).
    #[must_use]
    pub fn world_to_screen(&self, x_mm: f64, y_mm: f64, rect: Rect) -> Pos2 {
        let cx = f64::from(rect.center().x);
        let cy = f64::from(rect.center().y);
        let sx = cx + (x_mm - self.center_mm[0]) * self.scale_px_per_mm;
        let sy = cy - (y_mm - self.center_mm[1]) * self.scale_px_per_mm;
        Pos2::new(sx as f32, sy as f32)
    }

    /// Map a screen pixel position (Y-down) back to CNC world coordinates `(x_mm, y_mm)` (Y-up).
    #[must_use]
    pub fn screen_to_world(&self, pos: Pos2, rect: Rect) -> (f64, f64) {
        let cx = f64::from(rect.center().x);
        let cy = f64::from(rect.center().y);
        let scale = self
            .scale_px_per_mm
            .clamp(MIN_SCALE_PX_PER_MM, MAX_SCALE_PX_PER_MM);
        let x_mm = self.center_mm[0] + (f64::from(pos.x) - cx) / scale;
        let y_mm = self.center_mm[1] - (f64::from(pos.y) - cy) / scale;
        (x_mm, y_mm)
    }

    /// Pan the camera by a mouse drag delta in screen pixels (`+dx` right, `+dy` down).
    pub fn pan_by_screen_delta(&mut self, dx_px: f32, dy_px: f32) {
        let scale = self
            .scale_px_per_mm
            .clamp(MIN_SCALE_PX_PER_MM, MAX_SCALE_PX_PER_MM);
        self.center_mm[0] -= f64::from(dx_px) / scale;
        self.center_mm[1] += f64::from(dy_px) / scale;
    }

    /// Zoom by `factor` while keeping the CNC world point under `cursor_pos` stationary.
    pub fn zoom_around_screen_pos(&mut self, factor: f64, cursor_pos: Pos2, rect: Rect) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let (world_x, world_y) = self.screen_to_world(cursor_pos, rect);
        let new_scale =
            (self.scale_px_per_mm * factor).clamp(MIN_SCALE_PX_PER_MM, MAX_SCALE_PX_PER_MM);
        self.scale_px_per_mm = new_scale;

        let cx = f64::from(rect.center().x);
        let cy = f64::from(rect.center().y);
        self.center_mm[0] = world_x - (f64::from(cursor_pos.x) - cx) / new_scale;
        self.center_mm[1] = world_y + (f64::from(cursor_pos.y) - cy) / new_scale;
    }

    /// Frame `[min_x..max_x, min_y..max_y]` inside `rect` with `padding_ratio` margin.
    /// Guarded against degenerate (zero-width / zero-height) or non-finite bounds.
    pub fn fit_bounds(
        &mut self,
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
        rect: Rect,
        padding_ratio: f64,
    ) {
        let (lo_x, hi_x) = if min_x.is_finite() && max_x.is_finite() {
            (min_x.min(max_x), min_x.max(max_x))
        } else {
            (0.0, 100.0)
        };
        let (lo_y, hi_y) = if min_y.is_finite() && max_y.is_finite() {
            (min_y.min(max_y), min_y.max(max_y))
        } else {
            (0.0, 100.0)
        };

        let world_w = (hi_x - lo_x).max(10.0);
        let world_h = (hi_y - lo_y).max(10.0);
        let pad = padding_ratio.clamp(0.0, 0.45);
        let usable_w = f64::from(rect.width()).max(1.0) * (1.0 - 2.0 * pad);
        let usable_h = f64::from(rect.height()).max(1.0) * (1.0 - 2.0 * pad);

        let scale = (usable_w / world_w)
            .min(usable_h / world_h)
            .clamp(MIN_SCALE_PX_PER_MM, MAX_SCALE_PX_PER_MM);

        self.center_mm = [(lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0];
        self.scale_px_per_mm = scale;
    }

    /// Choose a clean adaptive millimeter grid spacing (10 / 50 / 100 / 500 mm) for current zoom.
    #[must_use]
    pub fn adaptive_grid_step_mm(&self) -> f64 {
        const STEPS: [f64; 4] = [10.0, 50.0, 100.0, 500.0];
        for step in STEPS {
            if step * self.scale_px_per_mm >= 36.0 {
                return step;
            }
        }
        500.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rect() -> Rect {
        Rect::from_min_max(Pos2::new(100.0, 50.0), Pos2::new(1100.0, 850.0))
    }

    #[test]
    fn world_and_screen_roundtrip_and_y_up_inversion() {
        let rect = test_rect();
        let vp = ViewportTransform {
            center_mm: [500.0, 400.0],
            scale_px_per_mm: 2.0,
        };

        // Round-trip exactness (f32 Pos2 is exact for integer pixel coordinates here).
        let (wx, wy) = (625.0, 475.0);
        let screen = vp.world_to_screen(wx, wy, rect);
        let (rx, ry) = vp.screen_to_world(screen, rect);
        assert!((rx - wx).abs() < 1e-6, "rx={rx}, wx={wx}");
        assert!((ry - wy).abs() < 1e-6, "ry={ry}, wy={wy}");

        // Verify Y-up inversion: higher world Y maps to smaller screen Y.
        let low = vp.world_to_screen(500.0, 100.0, rect);
        let high = vp.world_to_screen(500.0, 700.0, rect);
        assert!(high.y < low.y, "expected +Y world to go upward on screen");
    }

    #[test]
    fn zoom_around_screen_pos_keeps_world_point_stationary() {
        let rect = test_rect();
        let mut vp = ViewportTransform {
            center_mm: [762.0, 1524.0],
            scale_px_per_mm: 0.4,
        };
        let cursor = Pos2::new(820.0, 290.0);
        let (before_x, before_y) = vp.screen_to_world(cursor, rect);

        vp.zoom_around_screen_pos(2.5, cursor, rect);
        let (after_x, after_y) = vp.screen_to_world(cursor, rect);

        assert!((after_x - before_x).abs() < 1e-6);
        assert!((after_y - before_y).abs() < 1e-6);

        vp.zoom_around_screen_pos(0.25, cursor, rect);
        let (after2_x, after2_y) = vp.screen_to_world(cursor, rect);
        assert!((after2_x - before_x).abs() < 1e-6);
        assert!((after2_y - before_y).abs() < 1e-6);
    }

    #[test]
    fn fit_bounds_handles_5x20_bed_and_degenerate_bounds() {
        let rect = test_rect();
        let mut vp = ViewportTransform::default();

        // Standard 5x20 ft bed (1524 x 6096 mm).
        vp.fit_bounds(0.0, 1524.0, 0.0, 6096.0, rect, 0.06);
        assert!(vp.scale_px_per_mm.is_finite() && vp.scale_px_per_mm > 0.0);
        assert!((vp.center_mm[0] - 762.0).abs() < 1e-6);
        assert!((vp.center_mm[1] - 3048.0).abs() < 1e-6);

        // Both bed corners must lie inside the viewport rect.
        let bl = vp.world_to_screen(0.0, 0.0, rect);
        let tr = vp.world_to_screen(1524.0, 6096.0, rect);
        assert!(rect.contains(bl));
        assert!(rect.contains(tr));

        // Degenerate zero-width / zero-height bounds (single point).
        vp.fit_bounds(100.0, 100.0, 200.0, 200.0, rect, 0.06);
        assert!(vp.scale_px_per_mm.is_finite() && vp.scale_px_per_mm > 0.0);
        assert!(vp.center_mm[0].is_finite() && vp.center_mm[1].is_finite());

        // Non-finite input guard.
        vp.fit_bounds(f64::NAN, f64::INFINITY, 0.0, 0.0, rect, 0.06);
        assert!(vp.scale_px_per_mm.is_finite() && vp.scale_px_per_mm > 0.0);
        assert!(vp.center_mm[0].is_finite() && vp.center_mm[1].is_finite());
    }
}
