//! The trace canvas: a row ("lane") per context, events as two-letter icons, green bars for the
//! context that is running between events, black lines for context switches, coloured lines for
//! the ready/suspended state of each thread and shading for priority inversions.
//! Time view places events by time stamp, Sequential view places them one after another.

use crate::events::{self, EventInfo};
use crate::model::{LaneKind, Loaded};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use serde::{Deserialize, Serialize};

pub const NAME_W: f32 = 190.0;
pub const RULER_H: f32 = 22.0;
pub const SUMMARY_H: f32 = 30.0;
pub const LANE_H: f32 = 30.0;
pub const SCROLL_H: f32 = 12.0;
pub const EVW: f64 = 12.0;
const ICON_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Time,
    Sequential,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusLines {
    All,
    ReadyOnly,
    Off,
}

pub struct View {
    pub mode: Mode,
    /// Pixels per tick (Time view).
    pub ppt: f64,
    /// Pixels per event (Sequential view).
    pub ppe: f64,
    /// Domain value (ticks or event index) at the left edge of the event area.
    pub left: f64,
    /// Vertical scroll of the lanes, in pixels.
    pub top: f32,
    pub selected: Option<usize>,
    pub marker: Option<usize>,
    pub selected_lane: Option<usize>,
    pub status_lines: StatusLines,
    pub show_inversions: bool,
    pub show_running: bool,
    fit_pending: bool,
    /// The whole trace is shown; keep it fitted when the window is resized.
    fitted: bool,
    reveal: Option<usize>,
    width: f64,
    drag_scroll: Option<f64>,
}

pub struct Output {
    pub hovered: Option<usize>,
    pub cursor_domain: Option<f64>,
    pub context_action: Option<ContextAction>,
}

pub enum ContextAction {
    SetMarker(usize),
    ClearMarker,
    FindSameType(usize, bool),
    FindSameContext(usize, bool),
    CopyDetails(usize),
}

impl View {
    pub fn new(mode: Mode, status_lines: StatusLines) -> Self {
        View {
            mode,
            ppt: 1.0,
            ppe: 14.0,
            left: 0.0,
            top: 0.0,
            selected: None,
            marker: None,
            selected_lane: None,
            status_lines,
            show_inversions: true,
            show_running: true,
            fit_pending: true,
            fitted: false,
            reveal: None,
            width: 800.0,
            drag_scroll: None,
        }
    }

    pub fn reset(&mut self) {
        self.left = 0.0;
        self.top = 0.0;
        self.selected = None;
        self.marker = None;
        self.selected_lane = None;
        self.fit_pending = true;
    }

    pub fn fit(&mut self) {
        self.fit_pending = true;
    }

    /// Scroll so that event `i` is visible (centred if it is outside the view).
    pub fn reveal(&mut self, i: usize) {
        self.reveal = Some(i);
    }

    pub fn set_mode(&mut self, l: &Loaded, mode: Mode) {
        if mode == self.mode {
            return;
        }
        // Keep the event in the middle of the view in the middle.
        let mid = self.left + self.width / 2.0 / self.scale();
        let centre_event = match self.mode {
            Mode::Time => l.first_at_or_after(mid).min(l.len().saturating_sub(1)),
            Mode::Sequential => (mid.max(0.0) as usize).min(l.len().saturating_sub(1)),
        };
        self.mode = mode;
        let target = self.selected.unwrap_or(centre_event);
        self.reveal = Some(target);
        self.center_on(l, target);
    }

    fn scale(&self) -> f64 {
        match self.mode {
            Mode::Time => self.ppt,
            Mode::Sequential => self.ppe,
        }
    }

    fn set_scale(&mut self, s: f64) {
        match self.mode {
            Mode::Time => self.ppt = s,
            Mode::Sequential => self.ppe = s,
        }
    }

    fn extent(&self, l: &Loaded) -> f64 {
        match self.mode {
            Mode::Time => (l.t.max_ticks.max(1)) as f64,
            Mode::Sequential => l.len().max(1) as f64,
        }
    }

    fn fit_scale(&self, l: &Loaded) -> f64 {
        (self.width - EVW - 4.0).max(50.0) / self.extent(l)
    }

    fn scale_limits(&self, l: &Loaded) -> (f64, f64) {
        let fit = self.fit_scale(l);
        match self.mode {
            Mode::Time => (fit.min(1.0) * 0.5, 60.0),
            Mode::Sequential => (fit.min(1.0) * 0.5, 48.0),
        }
    }

    /// Domain position of event `i` (its left edge).
    fn dom(&self, l: &Loaded, i: usize) -> f64 {
        match self.mode {
            Mode::Time => l.ticks(i) as f64,
            Mode::Sequential => i as f64,
        }
    }

    fn center_on(&mut self, l: &Loaded, i: usize) {
        self.fitted = false;
        self.left = self.dom(l, i) - self.width / 2.0 / self.scale();
        self.clamp(l);
    }

    pub fn zoom(&mut self, l: &Loaded, factor: f64, anchor_x: Option<f64>) {
        self.fitted = false;
        let (lo, hi) = self.scale_limits(l);
        let old = self.scale();
        let new = (old * factor).clamp(lo, hi);
        let ax = anchor_x.unwrap_or(self.width / 2.0);
        let anchor_dom = self.left + ax / old;
        self.set_scale(new);
        self.left = anchor_dom - ax / new;
        self.clamp(l);
    }

    /// Zoom so that one event icon is shown at full size (Time) or 14 px per event (Sequential).
    pub fn zoom_one_to_one(&mut self, l: &Loaded) {
        self.fitted = false;
        let centre = self.left + self.width / 2.0 / self.scale();
        let s = match self.mode {
            Mode::Time => {
                // Median gap between events, so that a typical event gets a full-size icon.
                let mut gaps: Vec<i64> = l.t.events.windows(2).map(|w| w[1].ticks - w[0].ticks).filter(|&g| g > 0).collect();
                gaps.sort_unstable();
                let g = gaps.get(gaps.len() / 2).copied().unwrap_or(1).max(1) as f64;
                (EVW + 2.0) / g
            }
            Mode::Sequential => 14.0,
        };
        let (lo, hi) = self.scale_limits(l);
        self.set_scale(s.clamp(lo, hi));
        self.left = centre - self.width / 2.0 / self.scale();
        self.clamp(l);
    }

    fn clamp(&mut self, l: &Loaded) {
        let visible = self.width / self.scale();
        let ext = self.extent(l);
        let margin = (EVW + 4.0) / self.scale();
        // Lowest left edge is a small margin before 0; highest keeps the end of the trace in view.
        // When the whole trace fits in the window, max_left == lo and the view stays at the start.
        let lo = -margin;
        let hi = (ext + margin - visible).max(lo);
        self.left = if self.left.is_finite() { self.left.clamp(lo, hi) } else { lo };
    }

    pub fn show(&mut self, ui: &mut Ui, l: &Loaded, fmt_ticks: &dyn Fn(i64) -> String) -> Output {
        let full = ui.available_rect_before_wrap();
        let (resp, painter) = ui.allocate_painter(full.size(), Sense::click_and_drag());
        let rect = resp.rect;
        let visuals = ui.visuals().clone();
        let dark = visuals.dark_mode;
        let text = visuals.text_color();
        let weak = visuals.weak_text_color();
        let line_col = if dark { Color32::from_gray(220) } else { Color32::BLACK };

        let ev_area = Rect::from_min_max(
            Pos2::new(rect.left() + NAME_W, rect.top() + RULER_H + SUMMARY_H),
            Pos2::new(rect.right() - SCROLL_H, rect.bottom() - SCROLL_H),
        );
        let x0 = ev_area.left() as f64;
        let new_width = ev_area.width() as f64;
        if self.fitted && (new_width - self.width).abs() > 0.5 {
            self.fit_pending = true;
        }
        self.width = new_width;
        let lanes_h = l.lanes.len() as f32 * LANE_H;
        let max_top = (lanes_h - ev_area.height()).max(0.0);

        if self.fit_pending && self.width > 10.0 {
            self.set_scale(self.fit_scale(l));
            self.left = 0.0;
            self.fit_pending = false;
            self.fitted = true;
        }
        if let Some(i) = self.reveal.take() {
            let x = (self.dom(l, i) - self.left) * self.scale();
            if x < EVW || x > self.width - 2.0 * EVW {
                self.center_on(l, i);
            }
            let lane = l.ev_lane.get(i).copied().unwrap_or(-1);
            if lane >= 0 {
                let y = lane as f32 * LANE_H - self.top;
                if y < 0.0 || y + LANE_H > ev_area.height() {
                    self.top = (lane as f32 * LANE_H - ev_area.height() / 2.0).clamp(0.0, max_top);
                }
            }
        }

        // ---------------------------------------------------------------- input
        let pointer = resp.hover_pos();
        let in_events = pointer.is_some_and(|p| ev_area.contains(p) || p.y < ev_area.top() && p.x > ev_area.left());
        if resp.hovered() {
            let (scroll, zoom, mods) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers));
            let ax = pointer.map(|p| p.x as f64 - x0);
            // Wheel over the events zooms at the cursor; Shift+wheel or a horizontal wheel pans;
            // the wheel over the names column (or Ctrl+wheel) scrolls the rows.
            let over_names = pointer.is_some_and(|p| p.x < ev_area.left());
            if zoom != 1.0 && in_events {
                self.zoom(l, zoom as f64, ax);
            } else if mods.shift {
                let dx = scroll.y + scroll.x;
                if dx != 0.0 {
                    self.left -= dx as f64 / self.scale();
                    self.fitted = false;
                }
            } else if over_names || mods.ctrl {
                if scroll.y != 0.0 {
                    self.top = (self.top - scroll.y).clamp(0.0, max_top);
                }
            } else {
                if scroll.x != 0.0 {
                    self.left -= scroll.x as f64 / self.scale();
                    self.fitted = false;
                }
                if scroll.y != 0.0 && in_events {
                    self.zoom(l, (scroll.y as f64 / 200.0).exp(), ax);
                }
            }
        }
        let scroll_track = Rect::from_min_max(Pos2::new(ev_area.left(), ev_area.bottom()), Pos2::new(ev_area.right(), rect.bottom()));
        let vtrack = Rect::from_min_max(Pos2::new(ev_area.right(), ev_area.top()), Pos2::new(rect.right(), ev_area.bottom()));
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.drag_scroll = if scroll_track.contains(p) { Some(0.0) } else if vtrack.contains(p) { Some(1.0) } else { None };
            }
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            match self.drag_scroll {
                Some(k) if k == 0.0 => {
                    self.left += d.x as f64 * self.extent(l) / self.width;
                    self.fitted = false;
                }
                Some(_) => self.top = (self.top + d.y * lanes_h / ev_area.height().max(1.0)).clamp(0.0, max_top),
                None => {
                    if d.x != 0.0 {
                        self.fitted = false;
                    }
                    self.left -= d.x as f64 / self.scale();
                    self.top = (self.top - d.y).clamp(0.0, max_top);
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
            }
        }
        if resp.drag_stopped() {
            self.drag_scroll = None;
        }
        self.clamp(l);
        self.top = self.top.clamp(0.0, max_top);

        let scale = self.scale();
        let (left, top, mode) = (self.left, self.top, self.mode);
        let xs = |d: f64| (x0 + (d - left) * scale) as f32;
        let dom_at = |x: f32| left + (x as f64 - x0) / scale;
        let lane_y = |k: usize| ev_area.top() + k as f32 * LANE_H - top;

        // Visible event range.
        let n = l.len();
        let (vis_lo, vis_hi) = if n == 0 {
            (0, 0)
        } else {
            let d0 = dom_at(ev_area.left());
            let d1 = dom_at(ev_area.right());
            match self.mode {
                Mode::Time => {
                    let a = l.first_at_or_after(d0).saturating_sub(1);
                    let b = (l.first_at_or_after(d1) + 1).min(n);
                    (a, b)
                }
                Mode::Sequential => ((d0.floor().max(0.0) as usize).min(n), ((d1.ceil() + 1.0).max(0.0) as usize).min(n)),
            }
        };

        // Box (x, width) of event i.
        let ev_box = |i: usize| -> (f32, f32) {
            match mode {
                Mode::Time => {
                    let x = xs(l.ticks(i) as f64);
                    let w = if i + 1 < n { ((l.ticks(i + 1) - l.ticks(i)) as f64 * scale).min(EVW) } else { EVW };
                    (x, w.max(1.0) as f32)
                }
                Mode::Sequential => (xs(i as f64), (scale.min(48.0) - if scale > 4.0 { 1.0 } else { 0.0 }).max(1.0) as f32),
            }
        };

        // ---------------------------------------------------------------- background
        painter.rect_filled(rect, CornerRadius::ZERO, visuals.extreme_bg_color);
        let lanes_clip = Rect::from_min_max(Pos2::new(rect.left(), ev_area.top()), Pos2::new(rect.right(), ev_area.bottom()));
        let lp = painter.with_clip_rect(lanes_clip);
        for k in 0..l.lanes.len() {
            let y = lane_y(k);
            if y > ev_area.bottom() || y + LANE_H < ev_area.top() {
                continue;
            }
            let r = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), LANE_H));
            let bg = if self.selected_lane == Some(k) {
                visuals.selection.bg_fill.gamma_multiply(0.35)
            } else if k % 2 == 1 {
                visuals.faint_bg_color
            } else {
                visuals.extreme_bg_color
            };
            lp.rect_filled(r, CornerRadius::ZERO, bg);
            lp.hline(rect.left()..=rect.right(), y + LANE_H - 0.5, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.5)));
        }

        let ep = painter.with_clip_rect(ev_area);

        // Priority inversions (TraceX: pink = deterministic, red = undeterministic).
        if self.show_inversions {
            for inv in &l.inversions {
                if inv.end < vis_lo || inv.start > vis_hi {
                    continue;
                }
                let a = ev_box(inv.start).0;
                let b = ev_box(inv.end).0;
                let col = if inv.bad { Color32::from_rgba_unmultiplied(255, 0, 0, 90) } else { Color32::from_rgba_unmultiplied(255, 100, 130, 70) };
                ep.rect_filled(Rect::from_x_y_ranges(a..=b.max(a + 1.0), ev_area.y_range()), CornerRadius::ZERO, col);
            }
        }

        // Delta region between selection and marker.
        if let (Some(a), Some(b)) = (self.selected, self.marker) {
            let (lo, hi) = (a.min(b), a.max(b));
            let xa = ev_box(lo).0;
            let xb = ev_box(hi).0;
            let r = Rect::from_x_y_ranges(xa..=xb.max(xa + 1.0), Rect::from_min_max(Pos2::new(ev_area.left(), rect.top() + RULER_H), ev_area.max).y_range());
            painter.with_clip_rect(Rect::from_min_max(Pos2::new(ev_area.left(), rect.top()), ev_area.max))
                .rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(80, 140, 255, 40));
        }

        // Thread status lines.
        if self.status_lines != StatusLines::Off && n > 0 {
            for (k, lane) in l.lanes.iter().enumerate() {
                let LaneKind::Thread(ti) = lane.kind else { continue };
                let y = lane_y(k) + LANE_H - 3.0;
                if y < ev_area.top() || y > ev_area.bottom() {
                    continue;
                }
                let st = &l.t.threads[ti].status;
                for (j, &(ev, code)) in st.iter().enumerate() {
                    let end = st.get(j + 1).map(|p| p.0 as usize).unwrap_or(n - 1);
                    let ev = ev as usize;
                    if end < vis_lo || ev > vis_hi {
                        continue;
                    }
                    let Some(col) = status_color(code) else { continue };
                    if self.status_lines == StatusLines::ReadyOnly && code != 99 {
                        continue;
                    }
                    let a = ev_box(ev.min(n - 1)).0;
                    let b = if end >= n - 1 { ev_box(n - 1).0 + ev_box(n - 1).1 } else { ev_box(end).0 };
                    ep.rect_filled(Rect::from_x_y_ranges(a..=b.max(a + 1.0), y - 1.0..=y + 1.0), CornerRadius::ZERO, col);
                }
            }
        }

        // Events, running bars and context-switch lines.
        let summary_y = rect.top() + RULER_H + (SUMMARY_H - ICON_H) / 2.0;
        let sp = painter.with_clip_rect(Rect::from_min_max(Pos2::new(ev_area.left(), rect.top() + RULER_H), Pos2::new(ev_area.right(), ev_area.top())));
        let green = Color32::from_rgb(0, 200, 5);
        let mut last_px: Vec<f32> = vec![f32::NEG_INFINITY; l.lanes.len()];
        let mut last_sum_px = f32::NEG_INFINITY;
        for i in vis_lo..vis_hi {
            let lane = l.ev_lane[i];
            let next_lane = l.ev_next_lane[i];
            let (x, w) = ev_box(i);
            let info = events::info_or_user(l.t.events[i].id);
            let prev_lane = if i > 0 { if self.mode == Mode::Time { l.ev_next_lane[i - 1] } else { l.ev_lane[i - 1] } } else { lane };

            // Context switch into this event.
            if i > 0 && lane >= 0 && prev_lane >= 0 && prev_lane != lane {
                let (a, b) = (prev_lane.min(lane) as usize, prev_lane.max(lane) as usize);
                ep.vline(x, lane_y(a) + LANE_H / 2.0..=lane_y(b) + LANE_H / 2.0, Stroke::new(1.0, line_col));
            }
            if self.mode == Mode::Time && i + 1 < n {
                let nx = ev_box(i + 1).0;
                // Context that runs after this event.
                if self.show_running && next_lane >= 0 && nx > x + w + 0.5 {
                    let y = lane_y(next_lane as usize) + LANE_H / 2.0;
                    ep.rect_filled(Rect::from_x_y_ranges(x + w..=nx, y - 3.0..=y + 3.0), CornerRadius::ZERO, green);
                }
                if lane >= 0 && next_lane >= 0 && next_lane != lane {
                    let (a, b) = (lane.min(next_lane) as usize, lane.max(next_lane) as usize);
                    ep.vline(x + w, lane_y(a) + LANE_H / 2.0..=lane_y(b) + LANE_H / 2.0, Stroke::new(1.0, line_col));
                }
            }
            if lane >= 0 {
                let k = lane as usize;
                if x - last_px[k] >= 1.0 || w >= 2.0 {
                    let y = lane_y(k) + (LANE_H - ICON_H) / 2.0 - 1.0;
                    draw_icon(&ep, Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, ICON_H)), info);
                    last_px[k] = x;
                }
            }
            if x - last_sum_px >= 1.0 || w >= 2.0 {
                draw_icon(&sp, Rect::from_min_size(Pos2::new(x, summary_y), Vec2::new(w, ICON_H)), info);
                last_sum_px = x;
            }
        }

        // Selection and marker.
        let indicator = |i: usize, col: Color32| {
            if i >= n {
                return;
            }
            let (x, w) = ev_box(i);
            let full = painter.with_clip_rect(Rect::from_min_max(Pos2::new(ev_area.left(), rect.top()), ev_area.max));
            full.vline(x + w / 2.0, rect.top() + RULER_H..=ev_area.bottom(), Stroke::new(1.5, col));
            let lane = l.ev_lane[i];
            if lane >= 0 {
                let y = lane_y(lane as usize) + (LANE_H - ICON_H) / 2.0 - 1.0;
                ep.rect_stroke(Rect::from_min_size(Pos2::new(x - 2.0, y - 2.0), Vec2::new(w + 4.0, ICON_H + 4.0)), CornerRadius::same(2), Stroke::new(2.0, col), StrokeKind::Outside);
            }
        };
        if let Some(m) = self.marker {
            indicator(m, Color32::from_rgb(255, 140, 0));
        }
        if let Some(s) = self.selected {
            indicator(s, Color32::from_rgb(30, 110, 255));
        }

        // ---------------------------------------------------------------- ruler
        let ruler = Rect::from_min_max(Pos2::new(ev_area.left(), rect.top()), Pos2::new(ev_area.right(), rect.top() + RULER_H));
        painter.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + RULER_H)), CornerRadius::ZERO, visuals.panel_fill);
        let rp = painter.with_clip_rect(ruler);
        let step = nice_step(80.0 / scale);
        let first = (dom_at(ruler.left()) / step).floor() * step;
        let mut d = first;
        let small = FontId::proportional(11.0);
        while d <= dom_at(ruler.right()) {
            let x = xs(d);
            rp.vline(x, ruler.bottom() - 6.0..=ruler.bottom(), Stroke::new(1.0, weak));
            let label = match self.mode {
                Mode::Time => fmt_ticks(d.round() as i64),
                Mode::Sequential => format!("{}", d.round() as i64),
            };
            rp.text(Pos2::new(x + 3.0, ruler.top() + 2.0), Align2::LEFT_TOP, label, small.clone(), weak);
            let sub = step / 5.0;
            for s in 1..5 {
                rp.vline(xs(d + sub * s as f64), ruler.bottom() - 3.0..=ruler.bottom(), Stroke::new(1.0, weak.gamma_multiply(0.6)));
            }
            d += step;
        }
        painter.hline(rect.left()..=rect.right(), rect.top() + RULER_H, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color));
        painter.hline(rect.left()..=rect.right(), ev_area.top(), Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color));

        // ---------------------------------------------------------------- lane names
        let names_rect = Rect::from_min_max(Pos2::new(rect.left(), ev_area.top()), Pos2::new(ev_area.left(), ev_area.bottom()));
        let np = painter.with_clip_rect(names_rect);
        np.rect_filled(names_rect, CornerRadius::ZERO, visuals.panel_fill);
        let body = FontId::proportional(13.0);
        for (k, lane) in l.lanes.iter().enumerate() {
            let y = lane_y(k);
            if y > ev_area.bottom() || y + LANE_H < ev_area.top() {
                continue;
            }
            if self.selected_lane == Some(k) {
                np.rect_filled(Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(NAME_W, LANE_H)), CornerRadius::ZERO, visuals.selection.bg_fill.gamma_multiply(0.5));
            }
            let pct = l.percent(l.lane_usage(k));
            let col = match lane.kind {
                LaneKind::Thread(_) => text,
                _ => weak,
            };
            let name = elide(&lane.name, 20);
            np.text(Pos2::new(rect.left() + 6.0, y + LANE_H / 2.0), Align2::LEFT_CENTER, name, body.clone(), col);
            np.text(Pos2::new(ev_area.left() - 6.0, y + LANE_H / 2.0), Align2::RIGHT_CENTER, format!("{pct:.1}%"), small.clone(), weak);
            // execution-time bar
            let bw = ((NAME_W - 12.0) * (pct as f32 / 100.0)).clamp(0.0, NAME_W - 12.0);
            np.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 6.0, y + LANE_H - 5.0), Vec2::new(bw, 2.0)), CornerRadius::ZERO, Color32::from_rgb(0, 160, 5));
            np.hline(rect.left()..=ev_area.left(), y + LANE_H - 0.5, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.5)));
        }
        painter.vline(ev_area.left() - 0.5, rect.top()..=rect.bottom(), Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color));
        let corner = Rect::from_min_max(rect.min, Pos2::new(ev_area.left() - 1.0, ev_area.top() - 1.0));
        painter.rect_filled(corner, CornerRadius::ZERO, visuals.panel_fill);
        painter.text(Pos2::new(rect.left() + 6.0, rect.top() + RULER_H / 2.0), Align2::LEFT_CENTER,
                     match self.mode { Mode::Time => "Time view", Mode::Sequential => "Sequential view" }, small.clone(), weak);
        painter.text(Pos2::new(rect.left() + 6.0, rect.top() + RULER_H + SUMMARY_H / 2.0), Align2::LEFT_CENTER, "All events", body.clone(), weak);

        // ---------------------------------------------------------------- scroll bars
        let track_col = visuals.widgets.inactive.bg_fill;
        let thumb_col = visuals.widgets.hovered.bg_fill;
        painter.rect_filled(scroll_track, CornerRadius::ZERO, visuals.panel_fill);
        let ext = self.extent(l);
        let vis = self.width / scale;
        let t0 = (self.left / ext).clamp(0.0, 1.0) as f32;
        let t1 = ((self.left + vis) / ext).clamp(0.0, 1.0) as f32;
        let tr = scroll_track.shrink(2.0);
        painter.rect_filled(tr, CornerRadius::same(4), track_col);
        painter.rect_filled(Rect::from_x_y_ranges(tr.left() + tr.width() * t0..=(tr.left() + tr.width() * t1).max(tr.left() + tr.width() * t0 + 8.0), tr.y_range()), CornerRadius::same(4), thumb_col);
        painter.rect_filled(vtrack, CornerRadius::ZERO, visuals.panel_fill);
        if lanes_h > ev_area.height() {
            let vr = vtrack.shrink(2.0);
            painter.rect_filled(vr, CornerRadius::same(4), track_col);
            let a = self.top / lanes_h;
            let b = (self.top + ev_area.height()) / lanes_h;
            painter.rect_filled(Rect::from_x_y_ranges(vr.x_range(), vr.top() + vr.height() * a..=vr.top() + vr.height() * b.min(1.0)), CornerRadius::same(4), thumb_col);
        }

        // ---------------------------------------------------------------- hit testing
        let hit = |p: Pos2| -> Option<usize> {
            if n == 0 || p.x < ev_area.left() || p.x > ev_area.right() {
                return None;
            }
            let in_summary = p.y >= rect.top() + RULER_H && p.y < ev_area.top();
            let lane = if in_summary { None } else if ev_area.contains(p) { Some(((p.y - ev_area.top() + top) / LANE_H).floor() as i32) } else { return None };
            let d = dom_at(p.x);
            let centre = match mode {
                Mode::Time => l.first_at_or_after(d),
                Mode::Sequential => d.floor().max(0.0) as usize,
            }
            .min(n - 1);
            let mut best: Option<(f32, usize)> = None;
            let lo = centre.saturating_sub(64);
            let hi = (centre + 64).min(n);
            for i in lo..hi {
                if let Some(k) = lane {
                    if l.ev_lane[i] != k {
                        continue;
                    }
                }
                let (x, w) = ev_box(i);
                let dist = if p.x >= x && p.x <= x + w { 0.0 } else { (p.x - x).abs().min((p.x - x - w).abs()) };
                if dist <= 6.0 && best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, i));
                }
            }
            best.map(|(_, i)| i)
        };

        let hovered = pointer.and_then(hit);
        let mut out = Output { hovered, cursor_domain: pointer.filter(|p| p.x >= ev_area.left()).map(|p| dom_at(p.x)), context_action: None };

        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if names_rect.contains(p) {
                    let k = ((p.y - ev_area.top() + self.top) / LANE_H).floor();
                    if k >= 0.0 && (k as usize) < l.lanes.len() {
                        self.selected_lane = Some(k as usize);
                    }
                } else if scroll_track.contains(p) {
                    let f = ((p.x - tr.left()) / tr.width()) as f64;
                    self.left = f * ext - vis / 2.0;
                    self.clamp(l);
                } else if let Some(i) = hit(p) {
                    if ui.input(|i| i.modifiers.shift) {
                        self.marker = Some(i);
                    } else {
                        self.selected = Some(i);
                        let lane = l.ev_lane[i];
                        if lane >= 0 {
                            self.selected_lane = Some(lane as usize);
                        }
                    }
                }
            }
        }
        let ctx_target = resp.interact_pointer_pos().and_then(hit).or(hovered).or(self.selected);
        resp.context_menu(|ui| {
            if let Some(i) = ctx_target {
                ui.label(format!("Event {i}: {}", events::type_name(l.t.events[i].id)));
                ui.separator();
                if ui.button("Select").clicked() {
                    self.selected = Some(i);
                    ui.close();
                }
                if ui.button("Set delta marker here").clicked() {
                    out.context_action = Some(ContextAction::SetMarker(i));
                    ui.close();
                }
                if ui.button("Next event of this type").clicked() {
                    out.context_action = Some(ContextAction::FindSameType(i, true));
                    ui.close();
                }
                if ui.button("Previous event of this type").clicked() {
                    out.context_action = Some(ContextAction::FindSameType(i, false));
                    ui.close();
                }
                if ui.button("Next event in this context").clicked() {
                    out.context_action = Some(ContextAction::FindSameContext(i, true));
                    ui.close();
                }
                if ui.button("Previous event in this context").clicked() {
                    out.context_action = Some(ContextAction::FindSameContext(i, false));
                    ui.close();
                }
                if ui.button("Copy details").clicked() {
                    out.context_action = Some(ContextAction::CopyDetails(i));
                    ui.close();
                }
            }
            if self.marker.is_some() && ui.button("Clear delta marker").clicked() {
                out.context_action = Some(ContextAction::ClearMarker);
                ui.close();
            }
        });
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        out
    }
}

/// TraceX status line colours (SequentialView.DrawStatusLines).
pub fn status_color(code: u32) -> Option<Color32> {
    Some(match code {
        3 | 4 => Color32::from_rgb(230, 200, 40),
        5 => Color32::from_rgb(0, 25, 150),
        6 => Color32::from_rgb(61, 197, 175),
        7 => Color32::from_rgb(255, 128, 0),
        8 => Color32::from_rgb(100, 230, 235),
        9 => Color32::from_rgb(50, 150, 200),
        12 => Color32::from_rgb(128, 128, 255),
        13 => Color32::from_rgb(115, 10, 80),
        99 => Color32::from_rgb(0, 220, 5),
        _ => return None,
    })
}

pub fn status_name(code: u32) -> &'static str {
    match code {
        0 => "unknown",
        1 => "completed",
        2 => "terminated",
        3 => "suspended",
        4 => "sleeping",
        5 => "queue suspend",
        6 => "semaphore suspend",
        7 => "event flag suspend",
        8 => "block pool suspend",
        9 => "byte pool suspend",
        12 => "NetX suspend",
        13 => "mutex suspend",
        99 => "ready",
        _ => "?",
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Event icon: coloured box (top colour / bottom colour) with the two caption letters stacked.
pub fn draw_icon(p: &egui::Painter, r: Rect, info: &EventInfo) {
    let bg = rgb(info.bg);
    let has2 = info.bg2 != [0, 0, 0];
    if has2 && r.width() > 2.0 {
        let mid = r.center().y;
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.right(), mid)), CornerRadius::ZERO, bg);
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), mid), r.max), CornerRadius::ZERO, rgb(info.bg2));
    } else {
        p.rect_filled(r, CornerRadius::ZERO, bg);
    }
    if r.width() > 2.0 {
        p.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_gray(40)), StrokeKind::Inside);
    }
    if r.width() >= 9.0 {
        let mut ch = info.caption.chars();
        let font = FontId::monospace((r.width() * 0.85).min(11.0));
        if let Some(a) = ch.next() {
            p.text(Pos2::new(r.center().x, r.top() + r.height() * 0.27), Align2::CENTER_CENTER, a, font.clone(), rgb(info.fg));
        }
        if let Some(b) = ch.next() {
            p.text(Pos2::new(r.center().x, r.top() + r.height() * 0.73), Align2::CENTER_CENTER, b, font, rgb(info.fg2));
        }
    }
}

fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    let s = if m <= 1.0 { 1.0 } else if m <= 2.0 { 2.0 } else if m <= 5.0 { 5.0 } else { 10.0 };
    (s * p).max(1.0)
}

fn elide(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}
