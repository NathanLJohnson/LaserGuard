use std::collections::HashMap;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Key, Layout, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Vec2,
};
use lg_core::{
    ArcCenterMode, AuditReport, MachineProfile, ModalState, MotionMode, PositioningMode,
    SegmentKind, Severity, Units, Violation,
};

use crate::viewport::ViewportTransform;

/// Main `eframe` desktop HMI state for `laser-guard`.
pub struct LaserGuardApp {
    file_name: String,
    is_online: bool,
    profile: MachineProfile,
    report: AuditReport,
    selected_line: usize,
    scroll_to_selected: bool,
    violation_lines: Vec<usize>,
    line_violations: HashMap<usize, Vec<usize>>,
    viewport: ViewportTransform,
    viewport_initialized: bool,
    pending_fit: Option<FitRequest>,
    last_canvas_rect: Option<Rect>,
    show_rapids: bool,
    show_grid: bool,
    cursor_world_mm: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FitRequest {
    Bed,
    Part,
}

impl LaserGuardApp {
    /// Construct a new GUI application from an audited report and profile.
    #[must_use]
    pub fn new(
        file_name: String,
        is_online: bool,
        profile: MachineProfile,
        report: AuditReport,
    ) -> Self {
        let line_count = report.source_lines.len().max(1);
        let mut line_violations: HashMap<usize, Vec<usize>> = HashMap::new();
        for (idx, violation) in report.violations.iter().enumerate() {
            let line_0 = violation
                .line
                .saturating_sub(1)
                .min(line_count.saturating_sub(1));
            line_violations.entry(line_0).or_default().push(idx);
        }

        let mut violation_lines: Vec<usize> = line_violations.keys().copied().collect();
        violation_lines.sort_unstable();
        violation_lines.dedup();

        Self {
            file_name,
            is_online,
            profile,
            report,
            selected_line: 0,
            scroll_to_selected: false,
            violation_lines,
            line_violations,
            viewport: ViewportTransform::default(),
            viewport_initialized: false,
            pending_fit: Some(FitRequest::Bed),
            last_canvas_rect: None,
            show_rapids: true,
            show_grid: true,
            cursor_world_mm: None,
        }
    }

    fn max_line_index(&self) -> usize {
        self.report.source_lines.len().saturating_sub(1)
    }

    fn select_line(&mut self, line_0: usize, scroll: bool) {
        self.selected_line = line_0.min(self.max_line_index());
        if scroll {
            self.scroll_to_selected = true;
        }
    }

    fn jump_next_violation(&mut self) {
        if self.violation_lines.is_empty() {
            return;
        }
        let target = self
            .violation_lines
            .iter()
            .copied()
            .find(|&l| l > self.selected_line)
            .unwrap_or(self.violation_lines[0]);
        self.select_line(target, true);
    }

    fn jump_prev_violation(&mut self) {
        if self.violation_lines.is_empty() {
            return;
        }
        let target = self
            .violation_lines
            .iter()
            .rev()
            .copied()
            .find(|&l| l < self.selected_line)
            .unwrap_or(self.violation_lines[self.violation_lines.len() - 1]);
        self.select_line(target, true);
    }

    fn apply_fit(&mut self, fit: FitRequest, rect: Rect) {
        let env = &self.profile.envelope;
        match fit {
            FitRequest::Bed => {
                let mut min_x = env.x_min_mm;
                let mut max_x = env.x_max_mm;
                let mut min_y = env.y_min_mm;
                let mut max_y = env.y_max_mm;
                if let Some(bb) = self.report.telemetry.bounding_box {
                    min_x = min_x.min(bb.x_min_mm);
                    max_x = max_x.max(bb.x_max_mm);
                    min_y = min_y.min(bb.y_min_mm);
                    max_y = max_y.max(bb.y_max_mm);
                }
                self.viewport
                    .fit_bounds(min_x, max_x, min_y, max_y, rect, 0.06);
            }
            FitRequest::Part => {
                if let Some(bb) = self.report.telemetry.bounding_box {
                    self.viewport.fit_bounds(
                        bb.x_min_mm,
                        bb.x_max_mm,
                        bb.y_min_mm,
                        bb.y_max_mm,
                        rect,
                        0.08,
                    );
                } else {
                    self.viewport.fit_bounds(
                        env.x_min_mm,
                        env.x_max_mm,
                        env.y_min_mm,
                        env.y_max_mm,
                        rect,
                        0.06,
                    );
                }
            }
        }
    }

    fn current_modal_state(&self) -> ModalState {
        self.report
            .line_states
            .get(self.selected_line)
            .cloned()
            .unwrap_or_default()
    }

    fn highest_severity_at(&self, line_0: usize) -> Option<Severity> {
        let indices = self.line_violations.get(&line_0)?;
        let mut saw_warning = false;
        for &idx in indices {
            if let Some(v) = self.report.violations.get(idx) {
                match v.severity {
                    Severity::Error => return Some(Severity::Error),
                    Severity::Warning => saw_warning = true,
                }
            }
        }
        if saw_warning {
            Some(Severity::Warning)
        } else {
            None
        }
    }

    fn violations_at(&self, line_0: usize) -> Vec<&Violation> {
        self.line_violations
            .get(&line_0)
            .map(|indices| {
                indices
                    .iter()
                    .filter_map(|&idx| self.report.violations.get(idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        ctx.input(|input| {
            if input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::J) {
                self.select_line(self.selected_line.saturating_add(1), true);
            }
            if input.key_pressed(Key::ArrowUp) || input.key_pressed(Key::K) {
                self.select_line(self.selected_line.saturating_sub(1), true);
            }
            if input.key_pressed(Key::N) {
                if input.modifiers.shift {
                    self.jump_prev_violation();
                } else {
                    self.jump_next_violation();
                }
            }
            if input.key_pressed(Key::B) {
                self.pending_fit = Some(FitRequest::Bed);
            }
            if input.key_pressed(Key::P) {
                self.pending_fit = Some(FitRequest::Part);
            }
        });
    }

    fn draw_top_toolbar(&mut self, ui: &mut egui::Ui) {
        let pierce_count = self.report.telemetry.pierce_count;
        let cut_distance_mm = self.report.telemetry.cut_distance_mm;
        let total_dwell_sec = self.report.telemetry.total_dwell_sec;
        let estimated_time_sec = self.report.telemetry.estimated_time_sec;
        egui::Panel::top("top_toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (badge_text, badge_color) = if self.report.passed {
                    ("PASS", Color32::from_rgb(60, 220, 110))
                } else {
                    ("FAIL", Color32::from_rgb(245, 70, 70))
                };
                ui.label(
                    RichText::new("laser-guard")
                        .strong()
                        .color(Color32::from_rgb(80, 210, 240)),
                );
                let (mode_badge, mode_color) = if self.is_online {
                    ("[ONLINE]", Color32::from_rgb(80, 210, 240))
                } else {
                    ("[OFFLINE]", Color32::from_rgb(245, 195, 70))
                };
                ui.label(RichText::new(mode_badge).strong().color(mode_color));
                ui.label(
                    RichText::new(format!("[{badge_text}]"))
                        .strong()
                        .color(badge_color),
                );
                ui.separator();
                ui.label(RichText::new(&self.file_name).strong());
                ui.label(RichText::new(format!("| {}", self.report.profile_name)).weak());
                ui.separator();

                ui.label(
                    RichText::new(format!("Err: {}", self.report.error_count))
                        .strong()
                        .color(if self.report.error_count > 0 {
                            Color32::from_rgb(255, 85, 85)
                        } else {
                            Color32::from_rgb(90, 210, 120)
                        }),
                );
                ui.label(
                    RichText::new(format!("Warn: {}", self.report.warning_count))
                        .strong()
                        .color(if self.report.warning_count > 0 {
                            Color32::from_rgb(245, 200, 70)
                        } else {
                            Color32::from_rgb(90, 210, 120)
                        }),
                );
                ui.separator();
                ui.label(format!(
                    "Pierces: {pierce_count} | Cut: {cut_distance_mm:.1} mm | Dwell: {total_dwell_sec:.2} s | Est: {estimated_time_sec:.1} s"
                ));
            });

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Fit Bed (b)").clicked() {
                    self.pending_fit = Some(FitRequest::Bed);
                }
                if ui.button("Fit Part (p)").clicked() {
                    self.pending_fit = Some(FitRequest::Part);
                }
                ui.separator();
                if ui.button("Prev Issue (N)").clicked() {
                    self.jump_prev_violation();
                }
                if ui.button("Next Issue (n)").clicked() {
                    self.jump_next_violation();
                }
                ui.separator();
                ui.checkbox(&mut self.show_rapids, "Show Rapids");
                ui.checkbox(&mut self.show_grid, "Show Grid");
            });
        });
    }

    fn draw_bottom_inspector(&self, ui: &mut egui::Ui) {
        let st = self.current_modal_state();
        let selected_1 = self.selected_line + 1;

        let units_str = match st.units {
            Units::Millimeters => "G21 (mm)",
            Units::Inches => "G20 (in)",
        };
        let pos_str = match st.positioning {
            PositioningMode::Absolute => "G90 (ABS)",
            PositioningMode::Incremental => "G91 (INC)",
        };
        let arc_str = match st.arc_center_mode {
            ArcCenterMode::Incremental => "G91.1 (INC I/J)",
            ArcCenterMode::Absolute => "G90.1 (ABS I/J)",
        };
        let motion_str = match st.motion {
            MotionMode::Rapid => "G0 RAPID",
            MotionMode::Linear => "G1 LINEAR",
            MotionMode::ArcCw => "G2 ARC CW",
            MotionMode::ArcCcw => "G3 ARC CCW",
        };
        let (beam_str, beam_color) = if st.is_beam_emitting() {
            ("ACTIVE", Color32::from_rgb(255, 110, 50))
        } else {
            ("OFF", Color32::GRAY)
        };

        egui::Panel::bottom("inspector_panel")
            .resizable(true)
            .default_size(110.0)
            .min_size(85.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Line {selected_1}"))
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.separator();
                    ui.label(format!(
                        "{units_str} | {pos_str} | {arc_str} | {motion_str}"
                    ));
                    ui.separator();
                    ui.label("Beam:");
                    ui.label(RichText::new(beam_str).strong().color(beam_color));
                    ui.label(format!(
                        "| S {:.1} | F {:.1} mm/min",
                        st.power_s, st.feedrate_mm_min
                    ));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let cursor_text = match self.cursor_world_mm {
                            Some((cx, cy)) => format!("Cursor: X {cx:.2} mm, Y {cy:.2} mm"),
                            None => "Cursor: —".to_string(),
                        };
                        ui.label(
                            RichText::new(cursor_text)
                                .monospace()
                                .color(Color32::from_rgb(160, 210, 255)),
                        );
                    });
                });

                ui.label(
                    RichText::new(format!(
                        "Position: X {:>8.2} mm | Y {:>8.2} mm | Z {:>7.2} mm | A {:>6.1}°",
                        st.position.x_mm, st.position.y_mm, st.position.z_mm, st.position.a_deg
                    ))
                    .monospace(),
                );

                ui.separator();
                let active_violations = self.violations_at(self.selected_line);
                if active_violations.is_empty() {
                    ui.label(
                        RichText::new("No issues on this line.")
                            .color(Color32::from_rgb(80, 215, 120)),
                    );
                } else {
                    ScrollArea::vertical().show(ui, |ui| {
                        for v in active_violations {
                            let (tag, color) = match v.severity {
                                Severity::Error => ("[ERROR]", Color32::from_rgb(255, 85, 85)),
                                Severity::Warning => ("[WARN] ", Color32::from_rgb(245, 200, 70)),
                            };
                            ui.label(
                                RichText::new(format!("{tag} {}", v.message))
                                    .color(color)
                                    .strong(),
                            );
                        }
                    });
                }
            });
    }

    fn draw_left_gcode_panel(&mut self, ui: &mut egui::Ui) {
        let total_rows = self.report.source_lines.len();
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;

        egui::Panel::left("gcode_panel")
            .resizable(true)
            .default_size(360.0)
            .min_size(220.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "G-Code ({} lines, {} flagged)",
                        total_rows,
                        self.violation_lines.len()
                    ))
                    .strong(),
                );
                ui.separator();

                let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
                if self.scroll_to_selected {
                    let target_offset = (self.selected_line as f32
                        * (row_height + ui.spacing().item_spacing.y))
                        .saturating_sub_f32(120.0);
                    scroll = scroll.vertical_scroll_offset(target_offset);
                    self.scroll_to_selected = false;
                }

                let mut clicked_row: Option<usize> = None;
                scroll.show_rows(ui, row_height, total_rows, |ui, row_range| {
                    for row_idx in row_range {
                        let raw_line = self
                            .report
                            .source_lines
                            .get(row_idx)
                            .map(String::as_str)
                            .unwrap_or_default();
                        let line_num = row_idx + 1;
                        let is_selected = row_idx == self.selected_line;

                        let text_color = match self.highest_severity_at(row_idx) {
                            Some(Severity::Error) => Color32::from_rgb(255, 90, 90),
                            Some(Severity::Warning) => Color32::from_rgb(245, 205, 75),
                            None => Color32::from_rgb(215, 220, 225),
                        };

                        let label_text = RichText::new(format!("{line_num:>5} | {raw_line}"))
                            .monospace()
                            .color(text_color);

                        let response = ui.selectable_label(is_selected, label_text);
                        if response.clicked() {
                            clicked_row = Some(row_idx);
                        }
                    }
                });

                if let Some(row) = clicked_row {
                    self.select_line(row, false);
                }
            });
    }

    fn draw_central_canvas(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let avail = ui.available_rect_before_wrap();
            let response = ui.allocate_rect(avail, Sense::click_and_drag());
            let rect = response.rect;
            self.last_canvas_rect = Some(rect);

            if !self.viewport_initialized && rect.width() > 20.0 && rect.height() > 20.0 {
                self.apply_fit(FitRequest::Bed, rect);
                self.viewport_initialized = true;
                self.pending_fit = None;
            } else if let Some(fit) = self.pending_fit.take() {
                self.apply_fit(fit, rect);
            }

            // Mouse pan (left or middle button drag).
            if response.dragged_by(egui::PointerButton::Primary)
                || response.dragged_by(egui::PointerButton::Middle)
            {
                let delta = response.drag_delta();
                self.viewport.pan_by_screen_delta(delta.x, delta.y);
            }

            // Live cursor world coordinates & scroll-wheel zoom around cursor.
            if let Some(hover_pos) = response.hover_pos() {
                self.cursor_world_mm = Some(self.viewport.screen_to_world(hover_pos, rect));
                let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll_y.abs() > 0.01 {
                    let zoom_factor = (f64::from(scroll_y) * 0.0025).exp();
                    self.viewport
                        .zoom_around_screen_pos(zoom_factor, hover_pos, rect);
                }
            } else {
                self.cursor_world_mm = None;
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(16, 19, 24));

            // 1. Adaptive millimeter grid.
            if self.show_grid {
                self.paint_grid(&painter, rect);
            }

            // 2. Machine bed envelope rectangle + origin axes.
            self.paint_machine_bed(&painter, rect);

            // 3. Toolpath segments (rapids -> cuts -> violations -> selected line highlight).
            let selected_1 = self.selected_line + 1;
            let rapid_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(60, 195, 225, 115));
            let cut_stroke = Stroke::new(1.8, Color32::from_rgb(55, 230, 115));
            let violation_stroke = Stroke::new(2.8, Color32::from_rgb(255, 65, 65));
            let selected_stroke = Stroke::new(3.2, Color32::from_rgb(255, 235, 90));

            for seg in &self.report.segments {
                if seg.kind == SegmentKind::Rapid && !self.show_rapids {
                    continue;
                }
                if seg.line_number == selected_1 {
                    continue;
                }
                let p1 = self.viewport.world_to_screen(seg.x1, seg.y1, rect);
                let p2 = self.viewport.world_to_screen(seg.x2, seg.y2, rect);
                let stroke = match seg.kind {
                    SegmentKind::Rapid => rapid_stroke,
                    SegmentKind::Cut => cut_stroke,
                    SegmentKind::Violation => violation_stroke,
                };
                painter.line_segment([p1, p2], stroke);
            }

            // 4. Selected line segment(s) on top + live crosshair at line_states[selected].
            for seg in &self.report.segments {
                if seg.line_number == selected_1 {
                    let p1 = self.viewport.world_to_screen(seg.x1, seg.y1, rect);
                    let p2 = self.viewport.world_to_screen(seg.x2, seg.y2, rect);
                    painter.line_segment([p1, p2], selected_stroke);
                }
            }

            let cur_state = self.current_modal_state();
            let head = self.viewport.world_to_screen(
                cur_state.position.x_mm,
                cur_state.position.y_mm,
                rect,
            );
            let cross = 9.0_f32;
            let cross_stroke = Stroke::new(1.8, Color32::from_rgb(255, 235, 90));
            painter.line_segment(
                [
                    Pos2::new(head.x - cross, head.y),
                    Pos2::new(head.x + cross, head.y),
                ],
                cross_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(head.x, head.y - cross),
                    Pos2::new(head.x, head.y + cross),
                ],
                cross_stroke,
            );
            painter.circle_filled(head, 3.0, Color32::WHITE);
        });
    }

    fn paint_grid(&self, painter: &egui::Painter, rect: Rect) {
        let step = self.viewport.adaptive_grid_step_mm();
        let (min_x, max_y) = self.viewport.screen_to_world(rect.min, rect);
        let (max_x, min_y) = self.viewport.screen_to_world(rect.max, rect);

        let start_x = (min_x / step).floor() as i64;
        let end_x = (max_x / step).ceil() as i64;
        let start_y = (min_y / step).floor() as i64;
        let end_y = (max_y / step).ceil() as i64;

        let grid_stroke = Stroke::new(1.0, Color32::from_rgb(30, 36, 46));
        let max_lines = 200_i64;

        if end_x - start_x <= max_lines {
            for ix in start_x..=end_x {
                let x_mm = ix as f64 * step;
                let p_top = self.viewport.world_to_screen(x_mm, max_y, rect);
                let p_bot = self.viewport.world_to_screen(x_mm, min_y, rect);
                painter.line_segment([p_top, p_bot], grid_stroke);
            }
        }
        if end_y - start_y <= max_lines {
            for iy in start_y..=end_y {
                let y_mm = iy as f64 * step;
                let p_left = self.viewport.world_to_screen(min_x, y_mm, rect);
                let p_right = self.viewport.world_to_screen(max_x, y_mm, rect);
                painter.line_segment([p_left, p_right], grid_stroke);
            }
        }

        // Subtle grid scale indicator in top-left corner of canvas.
        painter.text(
            rect.min + Vec2::new(8.0, 6.0),
            egui::Align2::LEFT_TOP,
            format!("Grid: {step:.0} mm"),
            FontId::monospace(11.0),
            Color32::from_rgb(120, 130, 145),
        );
    }

    fn paint_machine_bed(&self, painter: &egui::Painter, rect: Rect) {
        let env = &self.profile.envelope;
        let top_left = self
            .viewport
            .world_to_screen(env.x_min_mm, env.y_max_mm, rect);
        let bot_right = self
            .viewport
            .world_to_screen(env.x_max_mm, env.y_min_mm, rect);
        let bed_rect = Rect::from_two_pos(top_left, bot_right);

        painter.rect_stroke(
            bed_rect,
            CornerRadius::ZERO,
            Stroke::new(1.5, Color32::GRAY),
            StrokeKind::Middle,
        );

        // Origin (0, 0) axis ticks: red +X, green +Y.
        let origin = self.viewport.world_to_screen(0.0, 0.0, rect);
        let tick = 22.0_f32;
        painter.line_segment(
            [origin, Pos2::new(origin.x + tick, origin.y)],
            Stroke::new(2.0, Color32::from_rgb(230, 75, 75)),
        );
        painter.line_segment(
            [origin, Pos2::new(origin.x, origin.y - tick)],
            Stroke::new(2.0, Color32::from_rgb(75, 220, 110)),
        );
    }
}

trait SaturatingSubF32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32;
}

impl SaturatingSubF32 for f32 {
    fn saturating_sub_f32(self, rhs: f32) -> f32 {
        (self - rhs).max(0.0)
    }
}

impl eframe::App for LaserGuardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_keyboard_shortcuts(&ctx);

        self.draw_top_toolbar(ui);
        self.draw_bottom_inspector(ui);
        self.draw_left_gcode_panel(ui);
        self.draw_central_canvas(ui);
    }
}
