use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use lg_core::{
    AuditReport, LaserState, MachineProfile, MotionMode, PositioningMode, SegmentKind, Severity,
    Units, Violation,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine, Points, Rectangle};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

/// Canvas zoom mode: fit around the cut toolpath or show the full machine bed envelope.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ViewportFit {
    Toolpath,
    MachineBed,
}

impl ViewportFit {
    const fn toggle(self) -> Self {
        match self {
            Self::Toolpath => Self::MachineBed,
            Self::MachineBed => Self::Toolpath,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Toolpath => "Fit: Toolpath",
            Self::MachineBed => "Fit: Bed",
        }
    }
}

/// Interactive state for the `laser-guard` Phase 2 TUI dashboard.
pub struct TuiApp {
    file_label: String,
    source_lines: Vec<String>,
    profile: MachineProfile,
    report: AuditReport,
    line_violations: HashMap<usize, Vec<usize>>,
    violation_lines: Vec<usize>,
    selected_line: usize,
    list_state: ListState,
    fit_mode: ViewportFit,
    marker: Marker,
    show_rapids: bool,
    should_quit: bool,
}

impl TuiApp {
    /// Construct a `TuiApp` from already-loaded source text, profile, and audit report.
    #[must_use]
    pub fn new(
        file_path: &Path,
        source: &str,
        profile: MachineProfile,
        report: AuditReport,
    ) -> Self {
        let mut source_lines: Vec<String> = source.lines().map(ToString::to_string).collect();
        if source_lines.is_empty() {
            source_lines.push(String::new());
        }

        let mut line_violations: HashMap<usize, Vec<usize>> = HashMap::new();
        for (idx, violation) in report.violations.iter().enumerate() {
            let line_0 = violation
                .line
                .saturating_sub(1)
                .min(source_lines.len().saturating_sub(1));
            line_violations.entry(line_0).or_default().push(idx);
        }

        let mut violation_lines: Vec<usize> = line_violations.keys().copied().collect();
        violation_lines.sort_unstable();

        // Start cursor on the first violation line if any exist, otherwise line 0.
        let initial_line = violation_lines.first().copied().unwrap_or(0);
        let mut list_state = ListState::default();
        list_state.select(Some(initial_line));

        let file_label = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| file_path.display().to_string());

        Self {
            file_label,
            source_lines,
            profile,
            report,
            line_violations,
            violation_lines,
            selected_line: initial_line,
            list_state,
            fit_mode: ViewportFit::Toolpath,
            marker: Marker::Braille,
            show_rapids: true,
            should_quit: false,
        }
    }

    /// Launch the interactive terminal UI, guaranteeing terminal restoration on exit.
    pub fn run_terminal(mut self) -> Result<()> {
        ratatui::run(|terminal| -> Result<()> {
            while !self.should_quit {
                terminal
                    .draw(|frame| self.render(frame))
                    .context("failed to draw TUI frame")?;

                if event::poll(Duration::from_millis(100)).context("failed polling events")?
                    && let Event::Key(key) = event::read().context("failed reading event")?
                    && key.kind == KeyEventKind::Press
                {
                    self.handle_key(key);
                }
            }
            Ok(())
        })
    }

    /// Handle a single key press event.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(15),
            KeyCode::PageUp => self.move_selection(-15),
            KeyCode::Home | KeyCode::Char('g') => self.select_line(0),
            KeyCode::End | KeyCode::Char('G') => {
                self.select_line(self.source_lines.len().saturating_sub(1));
            }
            KeyCode::Char('n') => self.jump_next_violation(),
            KeyCode::Char('N') | KeyCode::Char('p') => self.jump_prev_violation(),
            KeyCode::Char('z') => self.fit_mode = self.fit_mode.toggle(),
            KeyCode::Char('r') => self.show_rapids = !self.show_rapids,
            KeyCode::Char('m') => self.cycle_marker(),
            _ => {}
        }
    }

    fn select_line(&mut self, line_0: usize) {
        let max_idx = self.source_lines.len().saturating_sub(1);
        self.selected_line = line_0.min(max_idx);
        self.list_state.select(Some(self.selected_line));
    }

    fn move_selection(&mut self, delta: isize) {
        let max_idx = self.source_lines.len().saturating_sub(1);
        let next = if delta.is_negative() {
            self.selected_line.saturating_sub(delta.unsigned_abs())
        } else {
            self.selected_line
                .saturating_add(delta.unsigned_abs())
                .min(max_idx)
        };
        self.select_line(next);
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
        self.select_line(target);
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
        self.select_line(target);
    }

    fn cycle_marker(&mut self) {
        self.marker = match self.marker {
            Marker::Braille => Marker::HalfBlock,
            Marker::HalfBlock => Marker::Dot,
            _ => Marker::Braille,
        };
    }

    const fn marker_label(&self) -> &'static str {
        match self.marker {
            Marker::Braille => "Braille",
            Marker::HalfBlock => "HalfBlock",
            Marker::Dot => "Dot",
            _ => "Other",
        }
    }

    /// Render the full dashboard into a `ratatui::Frame`.
    pub fn render(&mut self, frame: &mut Frame) {
        let root_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(10),
                Constraint::Length(1),
            ])
            .split(frame.area());

        self.render_header(frame, root_chunks[0]);

        let body = root_chunks[1];
        if body.width >= 90 {
            let main_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
                .split(body);

            let right_rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(65), Constraint::Percentage(35)])
                .split(main_cols[1]);

            self.render_gcode_pane(frame, main_cols[0]);
            self.render_canvas(frame, right_rows[0]);
            self.render_inspector(frame, right_rows[1]);
        } else {
            // Compact vertical layout for narrow terminals (e.g., Android Termux portrait).
            let stacked = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Percentage(38),
                    Constraint::Percentage(37),
                    Constraint::Percentage(25),
                ])
                .split(body);

            self.render_canvas(frame, stacked[0]);
            self.render_gcode_pane(frame, stacked[1]);
            self.render_inspector(frame, stacked[2]);
        }

        self.render_footer(frame, root_chunks[2]);
    }

    fn render_header(&self, frame: &mut Frame, area: Rect) {
        let (status_text, status_style) = if self.report.passed {
            (
                " PASS ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (
                " FAIL ",
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            )
        };

        let header_line = Line::from(vec![
            Span::styled(
                " laser-guard ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(status_text, status_style),
            Span::raw(format!(
                "  File: {}  |  Profile: {}  |  ",
                self.file_label, self.report.profile_name
            )),
            Span::styled(
                format!("{} ERR", self.report.error_count),
                Style::default()
                    .fg(if self.report.error_count > 0 {
                        Color::Red
                    } else {
                        Color::Green
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" / "),
            Span::styled(
                format!("{} WARN", self.report.warning_count),
                Style::default()
                    .fg(if self.report.warning_count > 0 {
                        Color::Yellow
                    } else {
                        Color::Green
                    })
                    .add_modifier(Modifier::BOLD),
            ),
        ]);

        let header = Paragraph::new(header_line).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Pre-Flight Auditor "),
        );
        frame.render_widget(header, area);
    }

    fn render_gcode_pane(&mut self, frame: &mut Frame, area: Rect) {
        let line_num_width = self.source_lines.len().to_string().len().max(3);

        let items: Vec<ListItem> = self
            .source_lines
            .iter()
            .enumerate()
            .map(|(idx, text)| {
                let severity = self.highest_severity_at(idx);
                let (badge, line_style) = match severity {
                    Some(Severity::Error) => (
                        "E",
                        Style::default()
                            .fg(Color::LightRed)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Some(Severity::Warning) => ("W", Style::default().fg(Color::Yellow)),
                    None => (" ", Style::default().fg(Color::Gray)),
                };

                let badge_style = match severity {
                    Some(Severity::Error) => Style::default()
                        .fg(Color::White)
                        .bg(Color::Red)
                        .add_modifier(Modifier::BOLD),
                    Some(Severity::Warning) => Style::default()
                        .fg(Color::Black)
                        .bg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                    None => Style::default().fg(Color::DarkGray),
                };

                let line = Line::from(vec![
                    Span::styled(format!(" {badge} "), badge_style),
                    Span::styled(
                        format!("{:>width$} │ ", idx + 1, width = line_num_width),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(text.as_str(), line_style),
                ]);
                ListItem::new(line)
            })
            .collect();

        let title = format!(
            " G-Code (line {}/{}) ",
            self.selected_line + 1,
            self.source_lines.len()
        );
        let list = List::new(items)
            .block(Block::default().borders(Borders::ALL).title(title))
            .highlight_style(
                Style::default()
                    .bg(Color::DarkGray)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▶");

        frame.render_stateful_widget(list, area, &mut self.list_state);
    }

    fn render_canvas(&self, frame: &mut Frame, area: Rect) {
        let (x_bounds, y_bounds) = self.compute_canvas_bounds(area);
        let selected_1_indexed = self.selected_line + 1;
        let current_state = self.report.state_at_line(selected_1_indexed);
        let cur_x = current_state.position.x_mm;
        let cur_y = current_state.position.y_mm;

        let span_x = (x_bounds[1] - x_bounds[0]).max(1.0);
        let span_y = (y_bounds[1] - y_bounds[0]).max(1.0);
        let cross_r_x = span_x * 0.025;
        let cross_r_y = span_y * 0.025;

        let rapids_tag = if self.show_rapids {
            "Rapids: ON"
        } else {
            "Rapids: OFF"
        };
        let title = format!(
            " 2D XY Toolpath [{} | {} | {}] ",
            self.fit_mode.label(),
            self.marker_label(),
            rapids_tag
        );

        let env = &self.profile.envelope;
        let bed_w = (env.x_max_mm - env.x_min_mm).max(0.0);
        let bed_h = (env.y_max_mm - env.y_min_mm).max(0.0);

        let canvas = Canvas::default()
            .block(Block::default().borders(Borders::ALL).title(title))
            .marker(self.marker)
            .x_bounds(x_bounds)
            .y_bounds(y_bounds)
            .paint(|ctx| {
                // Machine travel envelope rectangle.
                ctx.draw(&Rectangle {
                    x: env.x_min_mm,
                    y: env.y_min_mm,
                    width: bed_w,
                    height: bed_h,
                    color: Color::DarkGray,
                });

                // Toolpath segments: draw rapids first, then cuts, then errors, then active line.
                for seg in &self.report.toolpath {
                    if seg.kind == SegmentKind::Rapid && !self.show_rapids && !seg.has_error {
                        continue;
                    }
                    let color = if seg.line == selected_1_indexed {
                        Color::Magenta
                    } else if seg.has_error {
                        Color::LightRed
                    } else if seg.has_warning {
                        Color::Yellow
                    } else {
                        match seg.kind {
                            SegmentKind::Rapid => Color::Cyan,
                            SegmentKind::Cut => Color::Green,
                            SegmentKind::TravelLaserOff => Color::Gray,
                        }
                    };
                    ctx.draw(&CanvasLine {
                        x1: seg.x1_mm,
                        y1: seg.y1_mm,
                        x2: seg.x2_mm,
                        y2: seg.y2_mm,
                        color,
                    });
                }

                ctx.layer();

                // Active laser head crosshair at selected line position.
                ctx.draw(&CanvasLine {
                    x1: cur_x - cross_r_x,
                    y1: cur_y,
                    x2: cur_x + cross_r_x,
                    y2: cur_y,
                    color: Color::Yellow,
                });
                ctx.draw(&CanvasLine {
                    x1: cur_x,
                    y1: cur_y - cross_r_y,
                    x2: cur_x,
                    y2: cur_y + cross_r_y,
                    color: Color::Yellow,
                });
                let head = [(cur_x, cur_y)];
                ctx.draw(&Points {
                    coords: &head,
                    color: Color::LightMagenta,
                });
            });

        frame.render_widget(canvas, area);
    }

    fn render_inspector(&self, frame: &mut Frame, area: Rect) {
        let selected_1_indexed = self.selected_line + 1;
        let st = self.report.state_at_line(selected_1_indexed);

        let units_str = match st.units {
            Units::Millimeters => "G21 (mm)",
            Units::Inches => "G20 (in→mm)",
        };
        let pos_str = match st.positioning {
            PositioningMode::Absolute => "G90 (ABS)",
            PositioningMode::Incremental => "G91 (INC)",
        };
        let motion_str = match st.motion {
            MotionMode::Rapid => "G0 RAPID",
            MotionMode::Linear => "G1 LINEAR",
            MotionMode::ArcCw => "G2 ARC CW",
            MotionMode::ArcCcw => "G3 ARC CCW",
        };
        let (laser_str, laser_color) = match st.laser {
            LaserState::Off => ("OFF (M5)", Color::DarkGray),
            LaserState::OnConstant => ("ON  (M3)", Color::LightRed),
            LaserState::OnDynamic => ("ON  (M4)", Color::LightRed),
        };

        let mut lines = vec![
            Line::from(vec![
                Span::styled("Pos:   ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    format!(
                        "X={:.2}  Y={:.2}  Z={:.2} mm  A={:.1}°",
                        st.position.x_mm, st.position.y_mm, st.position.z_mm, st.position.a_deg
                    ),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("Modal: ", Style::default().fg(Color::DarkGray)),
                Span::raw(format!("{units_str}  |  {pos_str}  |  {motion_str}")),
            ]),
            Line::from(vec![
                Span::styled("Laser: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    laser_str,
                    Style::default()
                        .fg(laser_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!(
                    "  |  S={:.1}  |  F={:.1} mm/min  |  Air: {}  |  Homed: {}",
                    st.power_s,
                    st.feedrate_mm_min,
                    if st.air_assist_on { "ON" } else { "OFF" },
                    if st.is_homed { "YES" } else { "NO" }
                )),
            ]),
        ];

        // Telemetry line
        let tel = &self.report.telemetry;
        lines.push(Line::from(vec![
            Span::styled("Stats: ", Style::default().fg(Color::DarkGray)),
            Span::raw(format!(
                "Cut {:.1} mm | Rapid {:.1} mm | Pierces {} | Peak S{:.0} | Est {:.1}s",
                tel.cut_distance_mm,
                tel.rapid_distance_mm,
                tel.pierce_count,
                tel.max_power_seen,
                tel.estimated_time_sec
            )),
        ]));

        // Violations for the currently selected line (or global summary)
        lines.push(Line::raw(""));
        let active_violations = self.violations_at(self.selected_line);
        if active_violations.is_empty() {
            if self.report.violations.is_empty() {
                lines.push(Line::from(Span::styled(
                    "✓ No violations in this program.",
                    Style::default().fg(Color::Green),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    format!(
                        "No violations on line {}. Press 'n'/'N' to jump across {} flagged line(s).",
                        selected_1_indexed,
                        self.violation_lines.len()
                    ),
                    Style::default().fg(Color::Gray),
                )));
            }
        } else {
            for v in active_violations {
                let (tag, color) = match v.severity {
                    Severity::Error => ("[ERROR]", Color::LightRed),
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

        let inspector = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::default().borders(Borders::ALL).title(format!(
                " Live Modal Inspector (line {selected_1_indexed}) "
            )),
        );
        frame.render_widget(inspector, area);
    }

    fn render_footer(&self, frame: &mut Frame, area: Rect) {
        let footer = Paragraph::new(Line::from(vec![
            Span::styled(" ↑/↓/j/k ", Style::default().fg(Color::Cyan)),
            Span::raw("Scroll  "),
            Span::styled(" n/N ", Style::default().fg(Color::Cyan)),
            Span::raw("Next/Prev Violation  "),
            Span::styled(" z ", Style::default().fg(Color::Cyan)),
            Span::raw("Fit Bed/Toolpath  "),
            Span::styled(" r ", Style::default().fg(Color::Cyan)),
            Span::raw("Toggle Rapids  "),
            Span::styled(" m ", Style::default().fg(Color::Cyan)),
            Span::raw("Marker  "),
            Span::styled(" g/G ", Style::default().fg(Color::Cyan)),
            Span::raw("Top/End  "),
            Span::styled(" q ", Style::default().fg(Color::Cyan)),
            Span::raw("Quit"),
        ]))
        .style(Style::default().bg(Color::Black).fg(Color::Gray));

        frame.render_widget(footer, area);
    }

    fn highest_severity_at(&self, line_0: usize) -> Option<Severity> {
        let indices = self.line_violations.get(&line_0)?;
        let mut found_warning = false;
        for &idx in indices {
            if let Some(v) = self.report.violations.get(idx) {
                match v.severity {
                    Severity::Error => return Some(Severity::Error),
                    Severity::Warning => found_warning = true,
                }
            }
        }
        if found_warning {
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

    fn compute_canvas_bounds(&self, area: Rect) -> ([f64; 2], [f64; 2]) {
        let env = &self.profile.envelope;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = match self.fit_mode {
            ViewportFit::MachineBed => (env.x_min_mm, env.x_max_mm, env.y_min_mm, env.y_max_mm),
            ViewportFit::Toolpath => {
                if let Some(bb) = self.report.telemetry.bounding_box {
                    (bb.x_min_mm, bb.x_max_mm, bb.y_min_mm, bb.y_max_mm)
                } else {
                    (env.x_min_mm, env.x_max_mm, env.y_min_mm, env.y_max_mm)
                }
            }
        };

        // Always include OOB toolpath points even in MachineBed mode so violations remain visible.
        if self.fit_mode == ViewportFit::MachineBed
            && let Some(bb) = self.report.telemetry.bounding_box
        {
            min_x = min_x.min(bb.x_min_mm);
            max_x = max_x.max(bb.x_max_mm);
            min_y = min_y.min(bb.y_min_mm);
            max_y = max_y.max(bb.y_max_mm);
        }

        let raw_w = (max_x - min_x).max(10.0);
        let raw_h = (max_y - min_y).max(10.0);
        let pad_x = raw_w * 0.08;
        let pad_y = raw_h * 0.08;
        min_x -= pad_x;
        max_x += pad_x;
        min_y -= pad_y;
        max_y += pad_y;

        // Preserve 1:1 physical aspect ratio inside terminal cells (~2:1 height-to-width ratio).
        let inner_w = f64::from(area.width.saturating_sub(2).max(1));
        let inner_h = f64::from(area.height.saturating_sub(2).max(1)) * 2.0;
        let target_aspect = inner_w / inner_h;

        let cur_w = (max_x - min_x).max(1.0);
        let cur_h = (max_y - min_y).max(1.0);
        let cur_aspect = cur_w / cur_h;

        if cur_aspect < target_aspect {
            let needed_w = cur_h * target_aspect;
            let extra = (needed_w - cur_w) / 2.0;
            min_x -= extra;
            max_x += extra;
        } else {
            let needed_h = cur_w / target_aspect;
            let extra = (needed_h - cur_h) / 2.0;
            min_y -= extra;
            max_y += extra;
        }

        ([min_x, max_x], [min_y, max_y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lg_core::audit_gcode;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn sample_profile() -> MachineProfile {
        MachineProfile::from_toml_str(
            r#"
[machine]
name = "Test 6kW Hybrid"
machine_type = "Hybrid Fiber Laser"
power_watts = 6000
has_rotary = true

[envelope]
x_min_mm = 0.0
x_max_mm = 1524.0
y_min_mm = 0.0
y_max_mm = 3048.0
z_min_mm = 0.0
z_max_mm = 200.0

[limits]
max_feedrate_mm_min = 40000.0
rapid_feedrate_mm_min = 80000.0
max_power_s_value = 6000.0
require_air_assist_code = true
air_assist_codes = [7, 8]
require_home_before_cut = false
"#,
        )
        .unwrap()
    }

    #[test]
    fn tui_renders_valid_and_invalid_programs_without_panicking() {
        let profile = sample_profile();
        let src = "\
G21
G90
M8
G0 X100.0 Y100.0
M3 S8500
G1 X1600.0 Y500.0 F45000
G0 X200.0 Y200.0
M5
M9
M30
";
        let report = audit_gcode(src, &profile).unwrap();
        let mut app = TuiApp::new(Path::new("invalid.nc"), src, profile, report);

        // Initial selection jumps to first violation line (line 5 -> index 4).
        assert_eq!(app.selected_line, 4);

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| app.render(f)).unwrap();

        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(rendered.contains("FAIL"));
        assert!(rendered.contains("invalid.nc"));
        assert!(rendered.contains("Live Modal Inspector"));

        // Verify key navigation & view toggles.
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(app.selected_line, 5);
        app.handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        assert_eq!(app.fit_mode, ViewportFit::MachineBed);
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        assert_eq!(app.marker, Marker::HalfBlock);
        app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(!app.show_rapids);

        // Also test narrow Termux-style portrait layout.
        let narrow_backend = TestBackend::new(60, 40);
        let mut narrow_term = Terminal::new(narrow_backend).unwrap();
        narrow_term.draw(|f| app.render(f)).unwrap();

        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }
}
