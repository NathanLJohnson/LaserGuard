use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use lg_core::{
    AuditReport, LaserState, MachineProfile, ModalState, MotionMode, PositioningMode, SegmentKind,
    Severity, Units, Violation,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine, Points, Rectangle};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::mode::RuntimeMode;

/// Application state for the interactive `ratatui` pre-flight dashboard.
pub struct AppState {
    pub report: AuditReport,
    pub profile: MachineProfile,
    pub file_name: String,
    pub runtime_mode: RuntimeMode,
    pub list_state: ListState,
    pub zoom_to_part: bool,
    pub violation_lines: Vec<usize>,
    line_violations: HashMap<usize, Vec<usize>>,
    should_quit: bool,
}

impl AppState {
    /// Build a new `AppState` initialized to line 0.
    #[must_use]
    pub fn new(
        report: AuditReport,
        profile: MachineProfile,
        file_name: String,
        runtime_mode: RuntimeMode,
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

        let mut list_state = ListState::default();
        list_state.select(Some(0));

        Self {
            report,
            profile,
            file_name,
            runtime_mode,
            list_state,
            zoom_to_part: false,
            violation_lines,
            line_violations,
            should_quit: false,
        }
    }

    /// Return the currently selected 0-indexed line number.
    #[must_use]
    pub fn selected_line(&self) -> usize {
        self.list_state.selected().unwrap_or(0)
    }

    fn max_line_index(&self) -> usize {
        self.report.source_lines.len().saturating_sub(1)
    }

    fn select_index(&mut self, idx: usize) {
        self.list_state.select(Some(idx.min(self.max_line_index())));
    }

    pub fn select_next(&mut self) {
        let next = self.selected_line().saturating_add(1);
        self.select_index(next);
    }

    pub fn select_prev(&mut self) {
        let prev = self.selected_line().saturating_sub(1);
        self.select_index(prev);
    }

    pub fn page_down(&mut self, n: usize) {
        let next = self.selected_line().saturating_add(n);
        self.select_index(next);
    }

    pub fn page_up(&mut self, n: usize) {
        let prev = self.selected_line().saturating_sub(n);
        self.select_index(prev);
    }

    pub fn jump_next_violation(&mut self) {
        if self.violation_lines.is_empty() {
            return;
        }
        let current = self.selected_line();
        let target = self
            .violation_lines
            .iter()
            .copied()
            .find(|&l| l > current)
            .unwrap_or(self.violation_lines[0]);
        self.select_index(target);
    }

    pub fn jump_prev_violation(&mut self) {
        if self.violation_lines.is_empty() {
            return;
        }
        let current = self.selected_line();
        let target = self
            .violation_lines
            .iter()
            .rev()
            .copied()
            .find(|&l| l < current)
            .unwrap_or(self.violation_lines[self.violation_lines.len() - 1]);
        self.select_index(target);
    }

    pub fn toggle_zoom(&mut self) {
        self.zoom_to_part = !self.zoom_to_part;
    }

    /// Handle a single `KeyEvent` (callers should filter to `KeyEventKind::Press`).
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => {
                    self.should_quit = true;
                    return;
                }
                KeyCode::Char('d') => {
                    self.page_down(20);
                    return;
                }
                KeyCode::Char('u') => {
                    self.page_up(20);
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.select_prev(),
            KeyCode::PageDown => self.page_down(20),
            KeyCode::PageUp => self.page_up(20),
            KeyCode::Home | KeyCode::Char('g') => self.select_index(0),
            KeyCode::End | KeyCode::Char('G') => self.select_index(self.max_line_index()),
            KeyCode::Char('n') => self.jump_next_violation(),
            KeyCode::Char('N') => self.jump_prev_violation(),
            KeyCode::Char('z') => self.toggle_zoom(),
            _ => {}
        }
    }

    fn current_modal_state(&self) -> ModalState {
        self.report
            .line_states
            .get(self.selected_line())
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

    /// Compute finite `[min, max]` X and Y bounds for the 2D XY canvas.
    #[must_use]
    pub fn canvas_bounds(&self, area: Rect) -> ([f64; 2], [f64; 2]) {
        let env = &self.profile.envelope;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = if self.zoom_to_part {
            if let Some(bb) = self.report.telemetry.bounding_box {
                (bb.x_min_mm, bb.x_max_mm, bb.y_min_mm, bb.y_max_mm)
            } else {
                (env.x_min_mm, env.x_max_mm, env.y_min_mm, env.y_max_mm)
            }
        } else {
            let mut bx_min = env.x_min_mm;
            let mut bx_max = env.x_max_mm;
            let mut by_min = env.y_min_mm;
            let mut by_max = env.y_max_mm;
            if let Some(bb) = self.report.telemetry.bounding_box {
                bx_min = bx_min.min(bb.x_min_mm);
                bx_max = bx_max.max(bb.x_max_mm);
                by_min = by_min.min(bb.y_min_mm);
                by_max = by_max.max(bb.y_max_mm);
            }
            (bx_min, bx_max, by_min, by_max)
        };

        // Guard against zero-width / zero-height or non-finite bounds.
        if !min_x.is_finite() || !max_x.is_finite() {
            min_x = 0.0;
            max_x = 100.0;
        }
        if !min_y.is_finite() || !max_y.is_finite() {
            min_y = 0.0;
            max_y = 100.0;
        }

        let raw_w = (max_x - min_x).abs().max(10.0);
        let raw_h = (max_y - min_y).abs().max(10.0);
        let pad_frac = if self.zoom_to_part { 0.05 } else { 0.04 };
        let pad_x = raw_w * pad_frac;
        let pad_y = raw_h * pad_frac;

        let cx = (min_x + max_x) / 2.0;
        let cy = (min_y + max_y) / 2.0;
        min_x = cx - raw_w / 2.0 - pad_x;
        max_x = cx + raw_w / 2.0 + pad_x;
        min_y = cy - raw_h / 2.0 - pad_y;
        max_y = cy + raw_h / 2.0 + pad_y;

        // Preserve 1:1 physical aspect ratio inside terminal cells (~2:1 height-to-width).
        let inner_w = f64::from(area.width.saturating_sub(2).max(1));
        let inner_h = f64::from(area.height.saturating_sub(2).max(1)) * 2.0;
        let target_aspect = inner_w / inner_h;

        let cur_w = (max_x - min_x).max(1.0);
        let cur_h = (max_y - min_y).max(1.0);
        let cur_aspect = cur_w / cur_h;

        if cur_aspect < target_aspect {
            let extra = (cur_h * target_aspect - cur_w) / 2.0;
            min_x -= extra;
            max_x += extra;
        } else {
            let extra = (cur_w / target_aspect - cur_h) / 2.0;
            min_y -= extra;
            max_y += extra;
        }

        ([min_x, max_x], [min_y, max_y])
    }
}

/// Launch the interactive TUI event loop with guaranteed terminal cleanup on exit or panic.
pub fn run_tui(
    report: AuditReport,
    profile: MachineProfile,
    file_name: String,
    runtime_mode: RuntimeMode,
) -> Result<()> {
    let mut app = AppState::new(report, profile, file_name, runtime_mode);
    ratatui::run(|terminal| -> Result<()> {
        while !app.should_quit {
            terminal
                .draw(|frame| render(frame, &mut app))
                .context("failed to draw TUI frame")?;

            if event::poll(Duration::from_millis(50)).context("failed to poll terminal events")?
                && let Event::Key(key) = event::read().context("failed to read terminal event")?
                && key.kind == KeyEventKind::Press
            {
                app.handle_key(key);
            }
        }
        Ok(())
    })
}

/// Pure render function for the `laser-guard` dashboard (testable via `TestBackend`).
pub fn render(frame: &mut Frame, app: &mut AppState) {
    let area = frame.area();
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(1),
        ])
        .split(area);

    render_status_bar(frame, app, root[0]);

    let body = root[1];
    if body.width >= 100 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
            .split(body);

        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(65), Constraint::Percentage(35)])
            .split(cols[1]);

        render_gcode_pane(frame, app, cols[0]);
        render_canvas_pane(frame, app, right[0]);
        render_inspector_pane(frame, app, right[1]);
    } else {
        // Responsive narrow / Android Termux portrait stack.
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(45),
                Constraint::Percentage(35),
                Constraint::Percentage(20),
            ])
            .split(body);

        render_gcode_pane(frame, app, rows[0]);
        render_canvas_pane(frame, app, rows[1]);
        render_inspector_pane(frame, app, rows[2]);
    }

    render_footer(frame, root[2]);
}

fn render_status_bar(frame: &mut Frame, app: &AppState, area: Rect) {
    let zoom_label = if app.zoom_to_part { "[Part]" } else { "[Bed]" };
    let tel = &app.report.telemetry;
    let mode_color = match app.runtime_mode {
        RuntimeMode::Offline => Color::Yellow,
        RuntimeMode::Online => Color::Cyan,
    };

    let line = Line::from(vec![
        Span::styled(
            " laser-guard ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            app.runtime_mode.badge(),
            Style::default().fg(mode_color).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            zoom_label,
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            format!("E:{}", app.report.error_count),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            format!("W:{}", app.report.warning_count),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            " | {} | P:{} {:.1}s | {}",
            app.file_name, tel.pierce_count, tel.estimated_time_sec, app.report.profile_name
        )),
    ]);

    frame.render_widget(Paragraph::new(line), area);
}

fn render_gcode_pane(frame: &mut Frame, app: &mut AppState, area: Rect) {
    let items: Vec<ListItem> = app
        .report
        .source_lines
        .iter()
        .enumerate()
        .map(|(idx, raw_line)| {
            let line_num = idx + 1;
            let color = match app.highest_severity_at(idx) {
                Some(Severity::Error) => Color::Red,
                Some(Severity::Warning) => Color::Yellow,
                None => Color::Reset,
            };
            ListItem::new(Line::from(Span::styled(
                format!("{line_num:>4} | {raw_line}"),
                Style::default().fg(color),
            )))
        })
        .collect();

    let title = Line::from(format!(
        " G-Code (line {}/{}) ",
        app.selected_line() + 1,
        app.report.source_lines.len().max(1)
    ));
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));

    frame.render_stateful_widget(list, area, &mut app.list_state);
}

fn render_canvas_pane(frame: &mut Frame, app: &AppState, area: Rect) {
    let (x_bounds, y_bounds) = app.canvas_bounds(area);
    let selected_1_indexed = app.selected_line() + 1;
    let cur_state = app.current_modal_state();
    let cur_x = cur_state.position.x_mm;
    let cur_y = cur_state.position.y_mm;

    let span_x = (x_bounds[1] - x_bounds[0]).max(1.0);
    let span_y = (y_bounds[1] - y_bounds[0]).max(1.0);
    let cross_x = span_x * 0.025;
    let cross_y = span_y * 0.025;

    let env = &app.profile.envelope;
    let bed_w = (env.x_max_mm - env.x_min_mm).max(0.0);
    let bed_h = (env.y_max_mm - env.y_min_mm).max(0.0);

    let zoom_label = if app.zoom_to_part { "Part" } else { "Bed" };
    let title = Line::from(format!(" 2D XY Toolpath [{zoom_label} | Braille] "));

    let canvas = Canvas::default()
        .block(Block::default().borders(Borders::ALL).title(title))
        .marker(Marker::Braille)
        .x_bounds(x_bounds)
        .y_bounds(y_bounds)
        .paint(|ctx| {
            // Machine bed envelope rectangle.
            ctx.draw(&Rectangle {
                x: env.x_min_mm,
                y: env.y_min_mm,
                width: bed_w,
                height: bed_h,
                color: Color::DarkGray,
            });

            // Pre-computed toolpath segments.
            for seg in &app.report.segments {
                let color = if seg.line_number == selected_1_indexed {
                    Color::White
                } else {
                    match seg.kind {
                        SegmentKind::Rapid => Color::Cyan,
                        SegmentKind::Cut => Color::Green,
                        SegmentKind::Violation => Color::Red,
                    }
                };
                ctx.draw(&CanvasLine {
                    x1: seg.x1,
                    y1: seg.y1,
                    x2: seg.x2,
                    y2: seg.y2,
                    color,
                });
            }

            ctx.layer();

            // Crosshair + point at selected line's (X, Y) coordinate.
            ctx.draw(&CanvasLine {
                x1: cur_x - cross_x,
                y1: cur_y,
                x2: cur_x + cross_x,
                y2: cur_y,
                color: Color::Yellow,
            });
            ctx.draw(&CanvasLine {
                x1: cur_x,
                y1: cur_y - cross_y,
                x2: cur_x,
                y2: cur_y + cross_y,
                color: Color::Yellow,
            });
            let head = [(cur_x, cur_y)];
            ctx.draw(&Points {
                coords: &head,
                color: Color::White,
            });
        });

    frame.render_widget(canvas, area);
}

fn render_inspector_pane(frame: &mut Frame, app: &AppState, area: Rect) {
    let selected_0 = app.selected_line();
    let selected_1 = selected_0 + 1;
    let st = app.current_modal_state();

    let units_str = match st.units {
        Units::Millimeters => "G21 (mm)",
        Units::Inches => "G20 (in)",
    };
    let mode_str = match st.positioning {
        PositioningMode::Absolute => "G90 (ABS)",
        PositioningMode::Incremental => "G91 (INC)",
    };
    let motion_str = match st.motion {
        MotionMode::Rapid => "G0",
        MotionMode::Linear => "G1",
        MotionMode::ArcCw => "G2",
        MotionMode::ArcCcw => "G3",
    };
    let (laser_str, laser_color) = match st.laser {
        LaserState::Off => ("OFF (M5)", Color::DarkGray),
        LaserState::OnConstant => ("ON (M3)", Color::Red),
        LaserState::OnDynamic => ("ON (M4)", Color::Red),
    };

    let mut lines = vec![
        Line::from(vec![
            Span::raw(format!(
                "Units: {units_str} | Mode: {mode_str} | Motion: {motion_str} | Laser: "
            )),
            Span::styled(
                laser_str,
                Style::default()
                    .fg(laser_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(format!(
            "S: {:.1} | F: {:.1} mm/min | X: {:.2}  Y: {:.2}  Z: {:.2} mm  A: {:.1}°",
            st.power_s,
            st.feedrate_mm_min,
            st.position.x_mm,
            st.position.y_mm,
            st.position.z_mm,
            st.position.a_deg
        )),
    ];

    let active_violations = app.violations_at(selected_0);
    if active_violations.is_empty() {
        lines.push(Line::from(Span::styled(
            "No issues on this line.",
            Style::default().fg(Color::Green),
        )));
    } else {
        for v in active_violations {
            let (tag, color) = match v.severity {
                Severity::Error => ("[ERROR]", Color::Red),
                Severity::Warning => ("[WARN] ", Color::Yellow),
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{tag} "),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(v.message.as_str(), Style::default().fg(color)),
            ]));
        }
    }

    let title = Line::from(format!(" Live Modal Inspector (line {selected_1}) "));
    let inspector = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title(title));
    frame.render_widget(inspector, area);
}

fn render_footer(frame: &mut Frame, area: Rect) {
    let footer = Paragraph::new(Line::from(
        " j/k: Scroll | PgUp/PgDn: Page | n/N: Next/Prev Issue | z: Zoom Bed/Part | q: Quit ",
    ))
    .style(Style::default().fg(Color::DarkGray));
    frame.render_widget(footer, area);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use lg_core::audit_file;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn load_fixture_app(fixture: &str) -> AppState {
        let root = workspace_root();
        let profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        let report = audit_file(&root.join("fixtures").join(fixture), &profile).unwrap();
        AppState::new(report, profile, fixture.to_string(), RuntimeMode::Offline)
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn renders_valid_fixture_desktop_and_termux_layouts() {
        let mut app = load_fixture_app("valid_5x10_bracket.nc");

        let mut desktop = Terminal::new(TestBackend::new(120, 40)).unwrap();
        desktop.draw(|f| render(f, &mut app)).unwrap();
        let desktop_text = buffer_text(&desktop);
        assert!(desktop_text.contains("valid_5x10_bracket.nc"));
        assert!(desktop_text.contains("No issues on this line."));

        let mut narrow = Terminal::new(TestBackend::new(80, 24)).unwrap();
        narrow.draw(|f| render(f, &mut app)).unwrap();
        let narrow_text = buffer_text(&narrow);
        assert!(narrow_text.contains("valid_5x10_bracket.nc"));
    }

    #[test]
    fn jump_next_violation_moves_to_first_error_and_displays_message() {
        let mut app = load_fixture_app("invalid_oob_and_power.nc");
        assert_eq!(app.selected_line(), 0);

        app.jump_next_violation();
        // First flagged line in invalid_oob_and_power.nc is line 7 (0-indexed: 6) -> S8500 over-power.
        assert_eq!(app.selected_line(), 6);

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|f| render(f, &mut app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("S8500.0 exceeds profile maximum"));
    }

    #[test]
    fn toggle_zoom_produces_finite_bed_and_part_bounds() {
        let mut app = load_fixture_app("valid_5x10_bracket.nc");
        let area = Rect::new(0, 0, 66, 25);

        assert!(!app.zoom_to_part);
        let (bx, by) = app.canvas_bounds(area);
        assert!(bx[0].is_finite() && bx[1].is_finite() && bx[1] > bx[0]);
        assert!(by[0].is_finite() && by[1].is_finite() && by[1] > by[0]);

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|f| render(f, &mut app)).unwrap();
        assert!(buffer_text(&terminal).contains("[Bed]"));

        app.toggle_zoom();
        assert!(app.zoom_to_part);
        let (px, py) = app.canvas_bounds(area);
        assert!(px[0].is_finite() && px[1].is_finite() && px[1] > px[0]);
        assert!(py[0].is_finite() && py[1].is_finite() && py[1] > py[0]);

        terminal.draw(|f| render(f, &mut app)).unwrap();
        assert!(buffer_text(&terminal).contains("[Part]"));
    }
}
