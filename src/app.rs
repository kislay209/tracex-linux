//! Main window: menus, toolbar, the trace canvas, the details panel and the analysis windows.

use crate::events;
use crate::model::{self, LaneKind, Loaded, Sort};
use crate::tml::{self, CTX_IDLE, CTX_INITIALIZE, CTX_INTERRUPT, Event};
use crate::view::{self, ContextAction, Mode, StatusLines, View};
use eframe::egui::{self, Color32, Key, Modifiers, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------------------------- settings

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    recent: Vec<PathBuf>,
    /// Time-stamp ticks per microsecond (0 = show raw ticks).
    ticks_per_us: f64,
    mode: Mode,
    status_lines: StatusLines,
    sort: Sort,
    theme: String,
    show_inversions: bool,
    show_running: bool,
    last_dir: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            recent: Vec::new(),
            ticks_per_us: 0.0,
            mode: Mode::Time,
            status_lines: StatusLines::All,
            sort: Sort::CreationOrder,
            theme: "system".into(),
            show_inversions: true,
            show_running: true,
            last_dir: None,
        }
    }
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("tracex-linux").join("config.json")
}

impl Config {
    fn load() -> Self {
        std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    fn save(&self) {
        let p = config_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

/// Format ticks as time if a tick rate is set, else as ticks.
pub fn fmt_time(ticks: i64, ticks_per_us: f64) -> String {
    if ticks_per_us > 0.0 {
        let us = ticks as f64 / ticks_per_us;
        let a = us.abs();
        if a < 1000.0 {
            format!("{us:.2} µs")
        } else if a < 1_000_000.0 {
            format!("{:.3} ms", us / 1000.0)
        } else {
            format!("{:.4} s", us / 1_000_000.0)
        }
    } else {
        format!("{ticks}")
    }
}

// ------------------------------------------------------------------------------------- find

#[derive(Clone, Copy, PartialEq, Eq)]
enum FindField {
    AnyParameter,
    Info(usize),
    Context,
    EventType,
    Priority,
    TimeStamp,
}

impl FindField {
    const ALL: [FindField; 9] = [
        FindField::AnyParameter,
        FindField::Info(0),
        FindField::Info(1),
        FindField::Info(2),
        FindField::Info(3),
        FindField::Context,
        FindField::EventType,
        FindField::Priority,
        FindField::TimeStamp,
    ];

    fn label(self) -> String {
        match self {
            FindField::AnyParameter => "Any parameter (Info 1-4)".into(),
            FindField::Info(k) => format!("Info {}", k + 1),
            FindField::Context => "Context (address or name)".into(),
            FindField::EventType => "Event type (id or name)".into(),
            FindField::Priority => "Thread priority".into(),
            FindField::TimeStamp => "Raw time stamp".into(),
        }
    }
}

struct Find {
    field: FindField,
    query: String,
    results: Vec<usize>,
    message: String,
}

fn parse_num(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else {
        s.parse::<u32>().ok().or_else(|| s.parse::<i64>().ok().map(|v| v as u32))
    }
}

// ------------------------------------------------------------------------------------- app

#[derive(Default)]
struct Windows {
    profile: bool,
    stats: bool,
    stack: bool,
    popular: bool,
    netx: bool,
    filex: bool,
    info: bool,
    legend: bool,
    find: bool,
    goto: bool,
    mapping: bool,
    keys: bool,
    about: bool,
}

pub struct App {
    cfg: Config,
    loaded: Option<Loaded>,
    view: View,
    w: Windows,
    find: Find,
    goto_text: String,
    legend_filter: String,
    popular_lane: Option<usize>,
    error: Option<String>,
    status: String,
    hovered: Option<usize>,
    cursor_domain: Option<f64>,
    applied_theme: String,
    pending_step: Option<Step>,
    test: Option<TestHook>,
    step_by: StepBy,
}

/// Test hook (environment TRACEX_SCREENSHOT=out.ppm, TRACEX_SCRIPT="seq;zoom1;select=120;win=profile"):
/// applies the script, saves a screenshot of the window and exits.
struct TestHook {
    out: PathBuf,
    script: String,
    frame: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<PathBuf>) -> Self {
        let cfg = Config::load();
        let mut view = View::new(cfg.mode, cfg.status_lines);
        view.show_inversions = cfg.show_inversions;
        view.show_running = cfg.show_running;
        let mut app = App {
            cfg,
            loaded: None,
            view,
            w: Windows::default(),
            find: Find { field: FindField::AnyParameter, query: String::new(), results: Vec::new(), message: String::new() },
            goto_text: String::new(),
            legend_filter: String::new(),
            popular_lane: None,
            error: None,
            status: "Open a trace file (File > Open, Ctrl+O, or drop a .trx file here).".into(),
            hovered: None,
            cursor_domain: None,
            applied_theme: String::new(),
            pending_step: None,
            step_by: StepBy::Event,
            test: std::env::var_os("TRACEX_SCREENSHOT").map(|o| TestHook { out: o.into(), script: std::env::var("TRACEX_SCRIPT").unwrap_or_default(), frame: 0 }),
        };
        app.apply_theme(&cc.egui_ctx);
        if let Some(f) = file {
            app.open(&f);
        }
        app
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme == self.cfg.theme {
            return;
        }
        ctx.set_theme(match self.cfg.theme.as_str() {
            "light" => egui::ThemePreference::Light,
            "dark" => egui::ThemePreference::Dark,
            _ => egui::ThemePreference::System,
        });
        self.applied_theme = self.cfg.theme.clone();
    }

    fn open(&mut self, path: &Path) {
        match tml::load(path) {
            Ok(t) => {
                let n = t.events.len();
                let threads = t.threads.len();
                self.loaded = Some(Loaded::new(t, self.cfg.sort));
                self.view.reset();
                self.find.results.clear();
                self.popular_lane = None;
                self.error = None;
                self.status = format!("Loaded {} ({n} events, {threads} threads)", path.display());
                let p = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                self.cfg.recent.retain(|r| r != &p);
                self.cfg.recent.insert(0, p.clone());
                self.cfg.recent.truncate(10);
                self.cfg.last_dir = p.parent().map(Path::to_path_buf);
                self.cfg.save();
            }
            Err(e) => {
                self.error = Some(format!("Could not open {}:\n{e}", path.display()));
            }
        }
    }

    fn open_dialog(&mut self) {
        let mut d = rfd::FileDialog::new()
            .set_title("Open trace file")
            .add_filter("Trace files", &["trx", "TRX", "hex", "HEX", "srec", "s19", "s28", "s37", "mot"])
            .add_filter("All files", &["*"]);
        if let Some(dir) = &self.cfg.last_dir {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.pick_file() {
            self.open(&p);
        }
    }

    fn fmt(&self) -> impl Fn(i64) -> String + use<> {
        let tpu = self.cfg.ticks_per_us;
        move |t| fmt_time(t, tpu)
    }

    fn select(&mut self, i: usize) {
        if let Some(l) = &self.loaded {
            if i < l.len() {
                self.view.selected = Some(i);
                let lane = l.ev_lane[i];
                if lane >= 0 {
                    self.view.selected_lane = Some(lane as usize);
                }
                self.view.reveal(i);
            }
        }
    }

    fn step(&mut self, how: Step) {
        let Some(l) = &self.loaded else { return };
        let n = l.len();
        if n == 0 {
            return;
        }
        let cur = self.view.selected;
        let target = match how {
            Step::First => Some(0),
            Step::Last => Some(n - 1),
            Step::Next => Some(cur.map(|c| (c + 1).min(n - 1)).unwrap_or(0)),
            Step::Prev => Some(cur.map(|c| c.saturating_sub(1)).unwrap_or(0)),
            Step::SameContext(fwd) => cur.and_then(|c| {
                let ctx = l.t.events[c].context;
                l.find(c, fwd, |i| l.t.events[i].context == ctx)
            }),
            Step::SameType(fwd) => cur.and_then(|c| {
                let id = l.t.events[c].id;
                l.find(c, fwd, |i| l.t.events[i].id == id)
            }),
            Step::ContextSwitch(fwd) => cur.and_then(|c| l.find(c, fwd, |i| i > 0 && l.ev_lane[i] != l.ev_lane[i - 1])),
            Step::Lane(fwd) => {
                let lane = self.view.selected_lane.unwrap_or(0) as i32;
                let from = cur.unwrap_or(if fwd { 0 } else { n });
                l.find(if fwd && cur.is_none() { usize::MAX } else { from }, fwd, |i| l.ev_lane[i] == lane)
                    .or_else(|| if fwd && cur.is_none() { (0..n).find(|&i| l.ev_lane[i] == lane) } else { None })
            }
            Step::Inversion(fwd) => {
                let c = cur.unwrap_or(0);
                if fwd {
                    l.inversions.iter().map(|v| v.start).filter(|&s| s > c || cur.is_none()).min()
                } else {
                    l.inversions.iter().map(|v| v.start).filter(|&s| s < c).max()
                }
            }
        };
        match target {
            Some(t) => self.select(t),
            None => self.status = "No more matching events.".into(),
        }
    }

    /// TraceX event tooltip text as (caption, value) rows.
    fn event_details(&self, l: &Loaded, i: usize) -> Vec<(String, String)> {
        let e: &Event = &l.t.events[i];
        let tpu = self.cfg.ticks_per_us;
        let mut v: Vec<(String, String)> = vec![("Event".into(), format!("{i}"))];
        match e.context {
            CTX_INITIALIZE => v.push(("Context".into(), "Initialize".into())),
            CTX_IDLE => v.push(("Context".into(), "Idle".into())),
            CTX_INTERRUPT => {
                v.push(("Context".into(), "Interrupt".into()));
                if e.priority != 0 {
                    let nm = l.names.object(e.priority).map(|n| format!(" ({n})")).unwrap_or_default();
                    v.push(("Interrupted context".into(), format!("0x{:08X}{nm}", e.priority)));
                }
            }
            c => {
                let mut s = format!("{} (priority {})", l.names.context(c), e.priority);
                if e.preemption_threshold != u32::MAX && e.preemption_threshold != e.priority {
                    s.push_str(&format!(", preemption threshold {}", e.preemption_threshold));
                }
                v.push(("Context".into(), s));
            }
        }
        let t = if tpu > 0.0 { format!("{} ({})", e.ticks, fmt_time(e.ticks, tpu)) } else { format!("{} ticks", e.ticks) };
        v.push(("Relative time".into(), t));
        v.push(("Raw time stamp".into(), format!("0x{:08X}", e.time_stamp)));
        v.push(("Event type".into(), events::type_name(e.id)));
        v.extend(events::parameters(e, &l.names));
        v.push(("Next context".into(), format!("{} (0x{:08X})", l.names.context(e.next_context), e.next_context)));
        let delta = |d: i64| if tpu > 0.0 { format!("{d} ticks ({})", fmt_time(d, tpu)) } else { format!("{d} ticks") };
        if i > 0 {
            v.push(("Delta previous".into(), delta(e.ticks - l.t.events[i - 1].ticks)));
        }
        if i + 1 < l.len() {
            v.push(("Delta next".into(), delta(l.t.events[i + 1].ticks - e.ticks)));
        }
        if e.inversion_end > 0 {
            v.push(("Priority inversion".into(), format!("deterministic, until event {}", e.inversion_end)));
        }
        if e.bad_inversion_end > 0 {
            v.push(("Priority inversion".into(), format!("undeterministic, until event {}", e.bad_inversion_end)));
        }
        v
    }

    fn details_text(&self, l: &Loaded, i: usize) -> String {
        self.event_details(l, i).into_iter().map(|(a, b)| format!("{a}: {b}\n")).collect()
    }

    fn export_csv(&mut self) {
        let Some(l) = &self.loaded else { return };
        let stem = l.t.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "trace".into());
        let Some(out) = rfd::FileDialog::new().set_title("Export events as CSV").set_file_name(format!("{stem}_events.csv")).save_file() else { return };
        let mut s = String::from("index,relative_ticks,time_us,raw_time_stamp,context,context_name,priority,event_id,event,info1,info2,info3,info4,next_context,next_context_name\n");
        let tpu = self.cfg.ticks_per_us;
        for e in &l.t.events {
            let us = if tpu > 0.0 { format!("{:.3}", e.ticks as f64 / tpu) } else { String::new() };
            s.push_str(&format!(
                "{},{},{},0x{:08X},0x{:08X},\"{}\",{},{},\"{}\",0x{:08X},0x{:08X},0x{:08X},0x{:08X},0x{:08X},\"{}\"\n",
                e.index, e.ticks, us, e.time_stamp, e.context, l.names.context(e.context).replace('"', "'"), e.priority, e.id,
                events::info_or_user(e.id).name, e.info[0], e.info[1], e.info[2], e.info[3], e.next_context,
                l.names.context(e.next_context).replace('"', "'")
            ));
        }
        self.status = match std::fs::write(&out, s) {
            Ok(()) => format!("Wrote {}", out.display()),
            Err(e) => format!("Could not write {}: {e}", out.display()),
        };
    }

    fn export_dump(&mut self) {
        let Some(l) = &self.loaded else { return };
        let stem = l.t.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "trace".into());
        let Some(out) = rfd::FileDialog::new().set_title("Save raw trace dump").set_file_name(format!("{stem}_dump.txt")).save_file() else { return };
        self.status = match tml::raw_dump(&l.t.path, &out) {
            Ok(()) => format!("Wrote {}", out.display()),
            Err(e) => format!("Dump failed: {e}"),
        };
    }

    fn run_find(&mut self) {
        let Some(l) = &self.loaded else { return };
        let q = self.find.query.trim().to_string();
        self.find.results.clear();
        if q.is_empty() {
            self.find.message = "Enter a value.".into();
            return;
        }
        let num = parse_num(&q);
        let ql = q.to_lowercase();
        let ev = &l.t.events;
        let field = self.find.field;
        let matches = |e: &Event| -> bool {
            match field {
                FindField::AnyParameter => num.is_some_and(|v| e.info.contains(&v)),
                FindField::Info(k) => num == Some(e.info[k]),
                FindField::Context => num == Some(e.context) || (num.is_none() && l.names.context(e.context).to_lowercase().contains(&ql)),
                FindField::EventType => num == Some(e.id) || (num.is_none() && events::info_or_user(e.id).name.to_lowercase().contains(&ql)),
                FindField::Priority => num == Some(e.priority) && !matches!(e.context, CTX_INTERRUPT | CTX_INITIALIZE | CTX_IDLE),
                FindField::TimeStamp => num == Some(e.time_stamp),
            }
        };
        if num.is_none() && !matches!(field, FindField::Context | FindField::EventType) {
            self.find.message = "Use a number: decimal or 0x hex.".into();
            return;
        }
        self.find.results = ev.iter().enumerate().filter(|(_, e)| matches(e)).map(|(i, _)| i).collect();
        self.find.message = format!("{} matching events", self.find.results.len());
        if let Some(&first) = self.find.results.first() {
            self.select(first);
        }
    }

    fn find_step(&mut self, fwd: bool) {
        if self.find.results.is_empty() {
            self.run_find();
            return;
        }
        let cur = self.view.selected.unwrap_or(0);
        let r = &self.find.results;
        let t = if fwd { r.iter().copied().find(|&i| i > cur).or(r.first().copied()) } else { r.iter().rev().copied().find(|&i| i < cur).or(r.last().copied()) };
        if let Some(t) = t {
            self.select(t);
        }
    }


    fn run_test_hook(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.test else { return };
        t.frame += 1;
        ctx.request_repaint();
        let (frame, script, out) = (t.frame, t.script.clone(), t.out.clone());
        if frame == 5 {
            for cmd in script.split(';').map(str::trim).filter(|c| !c.is_empty()) {
                let (k, v) = cmd.split_once('=').unwrap_or((cmd, ""));
                match k {
                    "seq" => if let Some(l) = &self.loaded { self.view.set_mode(l, Mode::Sequential) },
                    "zoom1" => if let Some(l) = &self.loaded { self.view.zoom_one_to_one(l) },
                    "zoom" => if let Some(l) = &self.loaded { self.view.zoom(l, v.parse().unwrap_or(2.0), None) },
                    "select" => if let Ok(i) = v.parse() { self.select(i) },
                    "marker" => self.view.marker = v.parse().ok(),
                    "lane" => self.view.selected_lane = v.parse().ok(),
                    "tpu" => self.cfg.ticks_per_us = v.parse().unwrap_or(0.0),
                    "theme" => self.cfg.theme = v.into(),
                    "size" => if let Some((w, h)) = v.split_once('x') {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w.parse().unwrap_or(1600.0), h.parse().unwrap_or(1000.0))));
                    },
                    "max" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
                    "find" => { self.w.find = true; self.find.field = FindField::EventType; self.find.query = v.into(); self.run_find(); }
                    "win" => match v {
                        "profile" => self.w.profile = true,
                        "stats" => self.w.stats = true,
                        "stack" => self.w.stack = true,
                        "popular" => self.w.popular = true,
                        "netx" => self.w.netx = true,
                        "info" => self.w.info = true,
                        "legend" => self.w.legend = true,
                        "mapping" => self.w.mapping = true,
                        _ => {}
                    },
                    _ => eprintln!("unknown test command {k}"),
                }
            }
        }
        if frame == 25 {
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
                for p in &img.pixels {
                    data.extend_from_slice(&[p.r(), p.g(), p.b()]);
                }
                let _ = std::fs::write(&out, data);
                std::process::exit(0);
            });
        }
    }

    // --------------------------------------------------------------------------------- UI parts

    fn menu(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Open…            Ctrl+O").clicked() {
                    ui.close();
                    self.open_dialog();
                }
                ui.menu_button("Open recent", |ui| {
                    if self.cfg.recent.is_empty() {
                        ui.label("(none)");
                    }
                    let mut pick = None;
                    for p in &self.cfg.recent {
                        if ui.button(p.display().to_string()).clicked() {
                            pick = Some(p.clone());
                            ui.close();
                        }
                    }
                    if let Some(p) = pick {
                        self.open(&p);
                    }
                });
                let have = self.loaded.is_some();
                if ui.add_enabled(have, egui::Button::new("Reload               F5")).clicked() {
                    ui.close();
                    if let Some(p) = self.loaded.as_ref().map(|l| l.t.path.clone()) {
                        self.open(&p);
                    }
                }
                ui.separator();
                if ui.add_enabled(have, egui::Button::new("Export events as CSV…")).clicked() {
                    ui.close();
                    self.export_csv();
                }
                if ui.add_enabled(have, egui::Button::new("Save raw trace dump…")).clicked() {
                    ui.close();
                    self.export_dump();
                }
                ui.separator();
                if ui.button("Quit                 Ctrl+Q").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("View", |ui| {
                if ui.radio(self.view.mode == Mode::Time, "Time view").clicked() {
                    if let Some(l) = &self.loaded {
                        self.view.set_mode(l, Mode::Time);
                    } else {
                        self.view.mode = Mode::Time;
                    }
                    self.cfg.mode = Mode::Time;
                    ui.close();
                }
                if ui.radio(self.view.mode == Mode::Sequential, "Sequential view").clicked() {
                    if let Some(l) = &self.loaded {
                        self.view.set_mode(l, Mode::Sequential);
                    } else {
                        self.view.mode = Mode::Sequential;
                    }
                    self.cfg.mode = Mode::Sequential;
                    ui.close();
                }
                ui.separator();
                if let Some(l) = &self.loaded {
                    if ui.button("Zoom in               +").clicked() {
                        self.view.zoom(l, 2.0, None);
                    }
                    if ui.button("Zoom out              -").clicked() {
                        self.view.zoom(l, 0.5, None);
                    }
                    if ui.button("Fit whole trace       0").clicked() {
                        self.view.fit();
                    }
                    if ui.button("Full-size events      1").clicked() {
                        self.view.zoom_one_to_one(l);
                    }
                    ui.separator();
                }
                ui.menu_button("Thread status lines", |ui| {
                    for (s, label) in [(StatusLines::All, "All states"), (StatusLines::ReadyOnly, "Ready only"), (StatusLines::Off, "Off")] {
                        if ui.radio(self.view.status_lines == s, label).clicked() {
                            self.view.status_lines = s;
                            self.cfg.status_lines = s;
                        }
                    }
                });
                if ui.checkbox(&mut self.view.show_inversions, "Priority inversions").changed() {
                    self.cfg.show_inversions = self.view.show_inversions;
                }
                if ui.checkbox(&mut self.view.show_running, "Running bars (Time view)").changed() {
                    self.cfg.show_running = self.view.show_running;
                }
                ui.menu_button("Sort threads by", |ui| {
                    for s in Sort::ALL {
                        if ui.radio(self.cfg.sort == s, s.label()).clicked() {
                            self.cfg.sort = s;
                            if let Some(l) = &mut self.loaded {
                                l.sort(s);
                            }
                        }
                    }
                });
                ui.separator();
                if ui.button("Time-stamp rate…").clicked() {
                    self.w.mapping = true;
                    ui.close();
                }
                ui.menu_button("Theme", |ui| {
                    for (k, label) in [("system", "Follow system"), ("light", "Light"), ("dark", "Dark")] {
                        if ui.radio(self.cfg.theme == k, label).clicked() {
                            self.cfg.theme = k.into();
                        }
                    }
                });
                if ui.button("Event legend").clicked() {
                    self.w.legend = true;
                    ui.close();
                }
            });
            ui.add_enabled_ui(self.loaded.is_some(), |ui| {
                ui.menu_button("Analysis", |ui| {
                    for (flag, label) in [
                        (&mut self.w.profile, "Execution profile"),
                        (&mut self.w.stats, "Performance statistics"),
                        (&mut self.w.stack, "Thread stack usage"),
                        (&mut self.w.popular, "Popular services"),
                        (&mut self.w.netx, "NetX statistics"),
                        (&mut self.w.filex, "FileX statistics"),
                        (&mut self.w.info, "Trace file information"),
                    ] {
                        if ui.button(label).clicked() {
                            *flag = true;
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Search", |ui| {
                    if ui.button("Find by value…       Ctrl+F").clicked() {
                        self.w.find = true;
                        ui.close();
                    }
                    if ui.button("Go to event / time…  Ctrl+G").clicked() {
                        self.w.goto = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Next priority inversion").clicked() {
                        self.step(Step::Inversion(true));
                    }
                    if ui.button("Previous priority inversion").clicked() {
                        self.step(Step::Inversion(false));
                    }
                });
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard and mouse").clicked() {
                    self.w.keys = true;
                    ui.close();
                }
                if ui.button("Event legend").clicked() {
                    self.w.legend = true;
                    ui.close();
                }
                if ui.button("About").clicked() {
                    self.w.about = true;
                    ui.close();
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("📂 Open").on_hover_text("Open a trace file (Ctrl+O)").clicked() {
                self.open_dialog();
            }
            ui.separator();
            let have = self.loaded.is_some();
            ui.add_enabled_ui(have, |ui| {
                let m = self.view.mode;
                if ui.selectable_label(m == Mode::Time, "Time").on_hover_text("Events placed by time stamp (T)").clicked() {
                    if let Some(l) = &self.loaded {
                        self.view.set_mode(l, Mode::Time);
                        self.cfg.mode = Mode::Time;
                    }
                }
                if ui.selectable_label(m == Mode::Sequential, "Sequential").on_hover_text("Events placed one after another (T)").clicked() {
                    if let Some(l) = &self.loaded {
                        self.view.set_mode(l, Mode::Sequential);
                        self.cfg.mode = Mode::Sequential;
                    }
                }
                ui.separator();
                if let Some(l) = &self.loaded {
                    if ui.button("➖").on_hover_text("Zoom out (-, wheel)").clicked() {
                        self.view.zoom(l, 0.5, None);
                    }
                    if ui.button("➕").on_hover_text("Zoom in (+, wheel)").clicked() {
                        self.view.zoom(l, 2.0, None);
                    }
                    if ui.button("Fit").on_hover_text("Whole trace (0)").clicked() {
                        self.view.fit();
                    }
                    if ui.button("1:1").on_hover_text("Full-size event icons (1)").clicked() {
                        self.view.zoom_one_to_one(l);
                    }
                }
                ui.separator();
                if ui.button("⏮").on_hover_text("First event (Home)").clicked() {
                    self.step(Step::First);
                }
                if ui.button("◀").on_hover_text(self.step_by.hint(false)).clicked() {
                    self.step(self.step_by.step(false));
                }
                egui::ComboBox::from_id_salt("step_by").selected_text(self.step_by.label()).width(110.0).show_ui(ui, |ui| {
                    for s in StepBy::ALL {
                        ui.selectable_value(&mut self.step_by, s, s.label());
                    }
                }).response.on_hover_text("What ◀ / ▶ move to");
                if ui.button("▶").on_hover_text(self.step_by.hint(true)).clicked() {
                    self.step(self.step_by.step(true));
                }
                if ui.button("⏭").on_hover_text("Last event (End)").clicked() {
                    self.step(Step::Last);
                }
                ui.separator();
                if ui.button("🔍 Find").on_hover_text("Find by value (Ctrl+F)").clicked() {
                    self.w.find = true;
                }
            });
        });
    }

    fn details_panel(&mut self, ui: &mut Ui) {
        let Some(l) = self.loaded.take() else {
            ui.label("No trace loaded.");
            return;
        };
        self.details_panel_inner(ui, &l);
        self.loaded = Some(l);
    }

    fn details_panel_inner(&mut self, ui: &mut Ui, l: &Loaded) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading("Event");
            match self.view.selected {
                Some(i) if i < l.len() => {
                    let info = events::info_or_user(l.t.events[i].id);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 26.0), egui::Sense::hover());
                        view::draw_icon(ui.painter(), r, info);
                        ui.label(RichText::new(info.name).strong());
                    });
                    grid(ui, "ev_details", &self.event_details(l, i));
                    ui.horizontal(|ui| {
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(self.details_text(l, i));
                        }
                        if ui.small_button("Set as delta marker").clicked() {
                            self.view.marker = Some(i);
                        }
                    });
                }
                _ => {
                    ui.label("Click an event to see its details.\nShift+click sets a second (delta) marker.");
                }
            }
            if let (Some(a), Some(b)) = (self.view.selected, self.view.marker) {
                if a < l.len() && b < l.len() {
                    ui.separator();
                    ui.heading("Delta");
                    let d = (l.t.events[a].ticks - l.t.events[b].ticks).abs();
                    let rows = vec![
                        ("Between events".to_string(), format!("{} and {}", a.min(b), a.max(b))),
                        ("Events".to_string(), format!("{}", a.abs_diff(b))),
                        ("Ticks".to_string(), format!("{d}")),
                        ("Time".to_string(), if self.cfg.ticks_per_us > 0.0 { fmt_time(d, self.cfg.ticks_per_us) } else { "set View > Time-stamp rate".into() }),
                    ];
                    grid(ui, "delta", &rows);
                    if ui.small_button("Clear marker (Esc)").clicked() {
                        self.view.marker = None;
                    }
                }
            }
            if let Some(k) = self.view.selected_lane {
                if k < l.lanes.len() {
                    ui.separator();
                    ui.heading("Context");
                    let f = self.fmt();
                    grid(ui, "lane_details", &model::thread_details(l, k, &f));
                    ui.horizontal(|ui| {
                        if ui.small_button("◀ previous").on_hover_text("Previous event on this row").clicked() {
                            self.pending_step = Some(Step::Lane(false));
                        }
                        if ui.small_button("next ▶").on_hover_text("Next event on this row").clicked() {
                            self.pending_step = Some(Step::Lane(true));
                        }
                    });
                }
            }
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(l) = &self.loaded {
                let name = l.t.path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(RichText::new(name).strong());
                ui.label(format!("{} events · {} threads · {}", l.len(), l.t.threads.len(), fmt_time(l.t.max_ticks, self.cfg.ticks_per_us)));
                if self.cfg.ticks_per_us <= 0.0 {
                    ui.label(" ticks").on_hover_text("Set View > Time-stamp rate to show times in µs/ms");
                }
                ui.separator();
                if let Some(d) = self.cursor_domain {
                    match self.view.mode {
                        Mode::Time => ui.label(format!("cursor {}", fmt_time(d.max(0.0) as i64, self.cfg.ticks_per_us))),
                        Mode::Sequential => ui.label(format!("cursor event {}", d.max(0.0) as i64)),
                    };
                }
                if let Some(h) = self.hovered {
                    ui.separator();
                    ui.label(format!("{h}: {} in {}", events::type_name(l.t.events[h].id), l.names.context(l.t.events[h].context)));
                }
            }
            ui.separator();
            ui.add(egui::Label::new(RichText::new(&self.status).weak()).truncate());
        });
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::CTRL, Key::O) {
            self.open_dialog();
        }
        if k(Modifiers::CTRL, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.loaded.is_none() {
            return;
        }
        if k(Modifiers::NONE, Key::F5) {
            if let Some(p) = self.loaded.as_ref().map(|l| l.t.path.clone()) {
                self.open(&p);
            }
            return;
        }
        if k(Modifiers::CTRL, Key::F) {
            self.w.find = true;
        }
        if k(Modifiers::CTRL, Key::G) {
            self.w.goto = true;
        }
        if k(Modifiers::NONE, Key::F3) {
            self.find_step(true);
        }
        if k(Modifiers::SHIFT, Key::F3) {
            self.find_step(false);
        }
        for (m, fwd) in [(Key::ArrowRight, true), (Key::ArrowLeft, false)] {
            if k(Modifiers::CTRL, m) {
                self.step(Step::SameContext(fwd));
            } else if k(Modifiers::ALT, m) {
                self.step(Step::SameType(fwd));
            } else if k(Modifiers::SHIFT, m) {
                self.step(Step::ContextSwitch(fwd));
            } else if k(Modifiers::NONE, m) {
                self.step(if fwd { Step::Next } else { Step::Prev });
            }
        }
        if k(Modifiers::NONE, Key::Home) {
            self.step(Step::First);
        }
        if k(Modifiers::NONE, Key::End) {
            self.step(Step::Last);
        }
        if k(Modifiers::NONE, Key::Escape) {
            self.view.marker = None;
        }
        if k(Modifiers::NONE, Key::T) {
            if let Some(l) = &self.loaded {
                let m = if self.view.mode == Mode::Time { Mode::Sequential } else { Mode::Time };
                self.view.set_mode(l, m);
                self.cfg.mode = m;
            }
        }
        let l = self.loaded.as_ref().unwrap();
        if k(Modifiers::NONE, Key::Plus) || k(Modifiers::NONE, Key::Equals) || k(Modifiers::SHIFT, Key::Equals) {
            self.view.zoom(l, 2.0, None);
        }
        if k(Modifiers::NONE, Key::Minus) {
            self.view.zoom(l, 0.5, None);
        }
        if k(Modifiers::NONE, Key::Num0) {
            self.view.fit();
        }
        if k(Modifiers::NONE, Key::Num1) {
            self.view.zoom_one_to_one(l);
        }
    }

    // --------------------------------------------------------------------------------- windows

    fn windows(&mut self, ctx: &egui::Context) {
        if let Some(err) = self.error.clone() {
            let mut open = true;
            egui::Window::new("Error").collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label(err);
                if ui.button("OK").clicked() {
                    self.error = None;
                }
            });
            if !open {
                self.error = None;
            }
        }

        let mut o = self.w.mapping;
        egui::Window::new("Time-stamp rate").open(&mut o).resizable(false).show(ctx, |ui| {
            ui.label("Time-stamp ticks per microsecond.\nOn the STM32N6 ThreadX uses the DWT cycle counter,\nso this is the CPU clock in MHz. 0 = show raw ticks.");
            ui.add(egui::DragValue::new(&mut self.cfg.ticks_per_us).range(0.0..=10000.0).speed(1.0).suffix(" ticks/µs"));
            ui.horizontal(|ui| {
                for mhz in [0.0, 1.0, 64.0, 200.0, 400.0, 600.0, 800.0] {
                    let label = if mhz == 0.0 { "off".to_string() } else { format!("{mhz} MHz") };
                    if ui.small_button(label).clicked() {
                        self.cfg.ticks_per_us = mhz;
                    }
                }
            });
        });
        self.w.mapping = o;

        let mut o = self.w.keys;
        egui::Window::new("Keyboard and mouse").open(&mut o).show(ctx, |ui| {
            grid(ui, "keys", &[
                ("Click".into(), "select event / select row (on a name)".into()),
                ("Shift+click".into(), "set the delta marker".into()),
                ("Right-click".into(), "event menu".into()),
                ("Drag".into(), "pan".into()),
                ("Wheel, + / -".into(), "zoom at the cursor / centre".into()),
                ("Shift+wheel".into(), "pan left / right".into()),
                ("Wheel on names, Ctrl+wheel".into(), "scroll the rows".into()),
                ("0 / 1".into(), "fit whole trace / full-size icons".into()),
                ("T".into(), "toggle Time / Sequential view".into()),
                ("← / →, Home / End".into(), "previous / next, first / last event".into()),
                ("Ctrl+← / →".into(), "same context".into()),
                ("Alt+← / →".into(), "same event type".into()),
                ("Shift+← / →".into(), "context switch".into()),
                ("Ctrl+F, F3 / Shift+F3".into(), "find, next / previous match".into()),
                ("Ctrl+G".into(), "go to event or time".into()),
                ("Esc".into(), "clear the delta marker".into()),
                ("Ctrl+O, F5, Ctrl+Q".into(), "open, reload, quit".into()),
            ]);
        });
        self.w.keys = o;

        let mut o = self.w.about;
        egui::Window::new("About").open(&mut o).resizable(false).show(ctx, |ui| {
            ui.heading(format!("tracex-linux {}", env!("CARGO_PKG_VERSION")));
            ui.label("Native Linux viewer for ThreadX TraceX trace files.");
            ui.label("Trace decoding uses the Trace Management Library and event tables\nof Eclipse ThreadX TraceX 6.4.1 (MIT licence).");
        });
        self.w.about = o;

        let mut o = self.w.legend;
        egui::Window::new("Event legend").open(&mut o).default_size([520.0, 560.0]).show(ctx, |ui| self.legend_ui(ui));
        self.w.legend = o;

        if self.loaded.is_none() {
            return;
        }

        let mut o = self.w.find;
        egui::Window::new("Find by value").open(&mut o).default_size([480.0, 420.0]).show(ctx, |ui| self.find_ui(ui));
        self.w.find = o;

        let mut o = self.w.goto;
        egui::Window::new("Go to").open(&mut o).resizable(false).show(ctx, |ui| self.goto_ui(ui));
        self.w.goto = o;

        let mut o = self.w.profile;
        egui::Window::new("Execution profile").open(&mut o).default_size([520.0, 380.0]).show(ctx, |ui| self.profile_ui(ui));
        self.w.profile = o;

        let mut o = self.w.stats;
        egui::Window::new("Performance statistics").open(&mut o).default_size([560.0, 460.0]).show(ctx, |ui| self.stats_ui(ui));
        self.w.stats = o;

        let mut o = self.w.stack;
        egui::Window::new("Thread stack usage").open(&mut o).default_size([680.0, 360.0]).show(ctx, |ui| self.stack_ui(ui));
        self.w.stack = o;

        let mut o = self.w.popular;
        egui::Window::new("Popular services").open(&mut o).default_size([460.0, 460.0]).show(ctx, |ui| self.popular_ui(ui));
        self.w.popular = o;

        let mut o = self.w.netx;
        egui::Window::new("NetX statistics").open(&mut o).show(ctx, |ui| {
            let rows: Vec<(String, String)> = self.loaded.as_ref().unwrap().t.netx.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            grid(ui, "netx", &rows);
        });
        self.w.netx = o;

        let mut o = self.w.filex;
        egui::Window::new("FileX statistics").open(&mut o).show(ctx, |ui| {
            let rows: Vec<(String, String)> = self.loaded.as_ref().unwrap().t.filex.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            grid(ui, "filex", &rows);
        });
        self.w.filex = o;

        let mut o = self.w.info;
        egui::Window::new("Trace file information").open(&mut o).show(ctx, |ui| {
            let l = self.loaded.as_ref().unwrap();
            let h = &l.t.header;
            let x = |v: u32| format!("0x{v:08X}");
            grid(ui, "info", &[
                ("File".into(), l.t.path.display().to_string()),
                ("File size".into(), format!("{} bytes", h.file_size)),
                ("Trace ID".into(), format!("{} ({})", x(h.trace_id), if h.trace_id == 0x4254_5854 { "little endian" } else { "big endian" })),
                ("Timer valid mask".into(), x(h.timer_valid_mask)),
                ("Trace base address".into(), x(h.trace_base_address)),
                ("Object registry".into(), format!("{} .. {}", x(h.object_registry_start), x(h.object_registry_end))),
                ("Object name size".into(), h.object_name_size.to_string()),
                ("Trace buffer".into(), format!("{} .. {}", x(h.buffer_start), x(h.buffer_end))),
                ("Oldest entry".into(), x(h.buffer_current)),
                ("Buffer capacity".into(), format!("{} events", h.buffer_end.wrapping_sub(h.buffer_start) / 32)),
                ("Events".into(), l.len().to_string()),
                ("Threads".into(), l.t.threads.len().to_string()),
                ("Objects".into(), l.t.objects.len().to_string()),
                ("Total time".into(), format!("{} ticks{}", l.t.max_ticks, if self.cfg.ticks_per_us > 0.0 { format!(" ({})", fmt_time(l.t.max_ticks, self.cfg.ticks_per_us)) } else { String::new() })),
            ]);
            ui.separator();
            ui.label(RichText::new("Registered objects").strong());
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                egui::Grid::new("objs").striped(true).show(ui, |ui| {
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Address").strong());
                    ui.label(RichText::new("Parameter 1").strong());
                    ui.label(RichText::new("Parameter 2").strong());
                    ui.end_row();
                    for ob in &l.t.objects {
                        ui.label(&ob.name);
                        ui.monospace(x(ob.address));
                        ui.monospace(x(ob.parameter1));
                        ui.monospace(x(ob.parameter2));
                        ui.end_row();
                    }
                });
            });
        });
        self.w.info = o;
    }

    fn legend_ui(&mut self, ui: &mut Ui) {
        egui::CollapsingHeader::new("Lines and colours").default_open(false).show(ui, |ui| self.legend_display(ui));
        self.legend_events(ui);
    }

    fn legend_display(&mut self, ui: &mut Ui) {
        let sw = |ui: &mut Ui, c: Color32, h: f32, text: &str| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), egui::vec2(28.0, h)), 0.0, c);
                ui.label(text);
            });
        };
        sw(ui, Color32::from_rgb(0, 200, 5), 6.0, "context that is running (Time view)");
        sw(ui, ui.visuals().text_color(), 12.0, "black vertical line: context switch");
        sw(ui, Color32::from_rgba_unmultiplied(255, 100, 130, 110), 12.0, "deterministic priority inversion");
        sw(ui, Color32::from_rgba_unmultiplied(255, 0, 0, 120), 12.0, "undeterministic priority inversion");
        sw(ui, Color32::from_rgb(30, 110, 255), 3.0, "selected event");
        sw(ui, Color32::from_rgb(255, 140, 0), 3.0, "delta marker");
        ui.label(RichText::new("Thread status line (bottom of each row)").strong());
        for code in [99, 3, 5, 6, 7, 8, 9, 12, 13] {
            sw(ui, view::status_color(code).unwrap(), 3.0, view::status_name(code));
        }
    }

    fn legend_events(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.text_edit_singleline(&mut self.legend_filter);
        });
        let f = self.legend_filter.to_lowercase();
        let list: Vec<_> = events::all()
            .iter()
            .filter(|e| f.is_empty() || e.name.to_lowercase().contains(&f) || e.constant.to_lowercase().contains(&f) || e.caption.to_lowercase() == f || e.id.to_string() == f)
            .collect();
        TableBuilder::new(ui)
            .striped(true)
            .column(Column::exact(22.0))
            .column(Column::exact(50.0))
            .column(Column::initial(200.0).resizable(true))
            .column(Column::remainder())
            .header(18.0, |mut h| {
                h.col(|_| {});
                h.col(|ui| { ui.strong("Id"); });
                h.col(|ui| { ui.strong("Event"); });
                h.col(|ui| { ui.strong("Parameters"); });
            })
            .body(|body| {
                body.rows(28.0, list.len(), |mut row| {
                    let e = list[row.index()];
                    row.col(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 24.0), egui::Sense::hover());
                        view::draw_icon(ui.painter(), r, e);
                    });
                    row.col(|ui| { ui.label(e.id.to_string()); });
                    row.col(|ui| { ui.add(egui::Label::new(e.name).truncate()).on_hover_text(e.constant); });
                    row.col(|ui| {
                        let p: Vec<&str> = e.info.iter().filter(|&&t| t != 0).map(|&t| events::param_caption(t)).collect();
                        ui.add(egui::Label::new(p.join(", ")).truncate());
                    });
                });
            });
    }

    fn find_ui(&mut self, ui: &mut Ui) {
        egui::Grid::new("find_form").num_columns(2).show(ui, |ui| {
            ui.label("Search in");
            egui::ComboBox::from_id_salt("find_field").selected_text(self.find.field.label()).width(240.0).show_ui(ui, |ui| {
                for f in FindField::ALL {
                    ui.selectable_value(&mut self.find.field, f, f.label());
                }
            });
            ui.end_row();
            ui.label("Value");
            let r = ui.add(egui::TextEdit::singleline(&mut self.find.query).hint_text("0x2000A000, 42 or a name").desired_width(240.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.run_find();
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Find all").clicked() {
                self.run_find();
            }
            if ui.button("◀ Previous").clicked() {
                self.find_step(false);
            }
            if ui.button("Next ▶").clicked() {
                self.find_step(true);
            }
            ui.label(&self.find.message);
        });
        ui.separator();
        let Some(l) = &self.loaded else { return };
        let results = self.find.results.clone();
        let mut pick = None;
        let sel = self.view.selected;
        let f = self.fmt();
        TableBuilder::new(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .column(Column::exact(60.0))
            .column(Column::exact(100.0))
            .column(Column::initial(130.0).resizable(true))
            .column(Column::remainder())
            .header(18.0, |mut h| {
                h.col(|ui| { ui.strong("Event"); });
                h.col(|ui| { ui.strong("Time"); });
                h.col(|ui| { ui.strong("Context"); });
                h.col(|ui| { ui.strong("Type"); });
            })
            .body(|body| {
                body.rows(20.0, results.len(), |mut row| {
                    let i = results[row.index()];
                    let e = &l.t.events[i];
                    row.set_selected(sel == Some(i));
                    row.col(|ui| { ui.label(i.to_string()); });
                    row.col(|ui| { ui.label(f(e.ticks)); });
                    row.col(|ui| { ui.add(egui::Label::new(l.names.context(e.context)).truncate()); });
                    row.col(|ui| { ui.add(egui::Label::new(events::type_name(e.id)).truncate()); });
                    if row.response().clicked() {
                        pick = Some(i);
                    }
                });
            });
        if let Some(i) = pick {
            self.select(i);
        }
    }

    fn goto_ui(&mut self, ui: &mut Ui) {
        ui.label("Event number, or a time in ticks (t1234) or µs (1234us).");
        let r = ui.text_edit_singleline(&mut self.goto_text);
        let go = ui.button("Go").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        if go {
            let Some(l) = &self.loaded else { return };
            let s = self.goto_text.trim().to_lowercase();
            let target = if let Some(t) = s.strip_prefix('t') {
                t.trim().parse::<f64>().ok().map(|t| l.first_at_or_after(t))
            } else if let Some(us) = s.strip_suffix("us").or_else(|| s.strip_suffix("µs")) {
                if self.cfg.ticks_per_us > 0.0 {
                    us.trim().parse::<f64>().ok().map(|u| l.first_at_or_after(u * self.cfg.ticks_per_us))
                } else {
                    self.status = "Set View > Time-stamp rate first.".into();
                    None
                }
            } else {
                s.parse::<usize>().ok()
            };
            if let Some(t) = target {
                self.select(t.min(l.len().saturating_sub(1)));
            }
        }
    }

    fn profile_ui(&mut self, ui: &mut Ui) {
        let l = self.loaded.as_ref().unwrap();
        let f = self.fmt();
        let mut rows: Vec<(String, i64)> = (0..l.lanes.len()).map(|k| (l.lanes[k].name.clone(), l.lane_usage(k))).collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        ui.label(format!("Total: {} ({} ticks)", f(l.t.max_ticks), l.t.max_ticks));
        ui.label(RichText::new(format!(
            "Interrupt {:.2}%   Idle {:.2}%   Initialize {:.2}%",
            l.percent(l.t.interrupt_ticks), l.percent(l.t.idle_ticks), l.percent(l.t.initialize_ticks)
        )).weak());
        bar_table(ui, "profile", &["Context", "Time", "%"], rows.iter().map(|(n, t)| (n.clone(), f(*t), l.percent(*t))).collect());
    }

    fn stats_ui(&mut self, ui: &mut Ui) {
        let l = self.loaded.as_ref().unwrap();
        let p = &l.t.performance;
        grid(ui, "sys", &[
            ("Context switches".into(), p.context_switches.to_string()),
            ("Thread preemptions".into(), p.preemptions.to_string()),
            ("Time slices".into(), p.time_slices.to_string()),
            ("Thread suspensions".into(), p.suspensions.to_string()),
            ("Thread resumptions".into(), p.resumptions.to_string()),
            ("Interrupts".into(), p.interrupts.to_string()),
            ("Nested interrupts".into(), p.nested_interrupts.to_string()),
            ("Deterministic priority inversions".into(), p.deterministic_inversions.to_string()),
            ("Undeterministic priority inversions".into(), p.undeterministic_inversions.to_string()),
        ]);
        ui.separator();
        ui.label(RichText::new("Per thread").strong());
        TableBuilder::new(ui)
            .striped(true)
            .column(Column::initial(170.0).resizable(true))
            .columns(Column::auto(), 5)
            .header(18.0, |mut h| {
                for t in ["Thread", "Events", "Suspensions", "Resumptions", "Priority", "Execution"] {
                    h.col(|ui| { ui.strong(t); });
                }
            })
            .body(|body| {
                body.rows(20.0, l.t.threads.len(), |mut row| {
                    let th = &l.t.threads[row.index()];
                    row.col(|ui| { ui.add(egui::Label::new(th.name.as_str()).truncate()); });
                    row.col(|ui| { ui.label(th.total_events.to_string()); });
                    row.col(|ui| { ui.label(th.suspensions.to_string()); });
                    row.col(|ui| { ui.label(th.resumptions.to_string()); });
                    row.col(|ui| {
                        ui.label(if th.highest_priority == u32::MAX { "?".into() } else if th.highest_priority == th.lowest_priority { th.highest_priority.to_string() } else { format!("{}..{}", th.highest_priority, th.lowest_priority) });
                    });
                    row.col(|ui| { ui.label(format!("{:.2}%", l.percent(th.usage_ticks))); });
                });
            });
    }

    fn stack_ui(&mut self, ui: &mut Ui) {
        let l = self.loaded.as_ref().unwrap();
        ui.label(RichText::new("Minimum free stack seen in the trace (from the stack pointers recorded in events).").weak());
        let mut pick = None;
        TableBuilder::new(ui)
            .striped(true)
            .column(Column::initial(160.0).resizable(true))
            .columns(Column::auto(), 4)
            .column(Column::exact(120.0))
            .column(Column::auto())
            .header(18.0, |mut h| {
                for t in ["Thread", "Stack start", "Size", "Min. free", "Used", "", "At event"] {
                    h.col(|ui| { ui.strong(t); });
                }
            })
            .body(|body| {
                body.rows(20.0, l.t.threads.len(), |mut row| {
                    let th = &l.t.threads[row.index()];
                    let used = if th.stack_size > 0 { (th.stack_size - th.stack_min_available.min(th.stack_size)) as f64 / th.stack_size as f64 } else { 0.0 };
                    row.col(|ui| { ui.add(egui::Label::new(th.name.as_str()).truncate()); });
                    row.col(|ui| { ui.monospace(format!("0x{:08X}", th.stack_start)); });
                    row.col(|ui| { ui.label(th.stack_size.to_string()); });
                    row.col(|ui| { ui.label(th.stack_min_available.to_string()); });
                    row.col(|ui| { ui.label(format!("{:.1}%", used * 100.0)); });
                    row.col(|ui| {
                        let col = if used > 0.9 { Color32::from_rgb(220, 40, 40) } else if used > 0.7 { Color32::from_rgb(230, 160, 0) } else { Color32::from_rgb(0, 170, 60) };
                        bar(ui, used as f32, col);
                    });
                    row.col(|ui| {
                        if th.stack_size > 0 && (th.stack_min_event as usize) < l.len() && ui.link(th.stack_min_event.to_string()).clicked() {
                            pick = Some(th.stack_min_event as usize);
                        }
                    });
                });
            });
        if let Some(i) = pick {
            self.select(i);
        }
    }

    fn popular_ui(&mut self, ui: &mut Ui) {
        let l = self.loaded.as_ref().unwrap();
        let label = |k: Option<usize>| k.map(|k| l.lanes[k].name.clone()).unwrap_or_else(|| "All contexts".into());
        egui::ComboBox::from_id_salt("pop_ctx").selected_text(label(self.popular_lane)).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.popular_lane, None, "All contexts");
            for (k, lane) in l.lanes.iter().enumerate() {
                if matches!(lane.kind, LaneKind::Thread(_)) {
                    ui.selectable_value(&mut self.popular_lane, Some(k), &lane.name);
                }
            }
        });
        let list = match self.popular_lane.and_then(|k| l.thread_of_lane(k)) {
            Some(th) => th.popularity.clone(),
            None => l.t.popularity.clone(),
        };
        let mut list = list;
        list.sort_by(|a, b| b.1.cmp(&a.1));
        let total: u32 = list.iter().map(|p| p.1).sum::<u32>().max(1);
        bar_table(ui, "popular", &["Service", "Count", "%"],
                  list.iter().map(|(id, n)| (events::type_name(*id), n.to_string(), 100.0 * *n as f64 / total as f64)).collect());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepBy {
    Event,
    Context,
    Type,
    Switch,
    Row,
    Inversion,
}

impl StepBy {
    const ALL: [StepBy; 6] = [StepBy::Event, StepBy::Context, StepBy::Type, StepBy::Switch, StepBy::Row, StepBy::Inversion];

    fn label(self) -> &'static str {
        match self {
            StepBy::Event => "Event",
            StepBy::Context => "Same context",
            StepBy::Type => "Same type",
            StepBy::Switch => "Context switch",
            StepBy::Row => "Selected row",
            StepBy::Inversion => "Inversion",
        }
    }

    fn hint(self, fwd: bool) -> String {
        let dir = if fwd { "Next" } else { "Previous" };
        let key = if fwd { "→" } else { "←" };
        match self {
            StepBy::Event => format!("{dir} event ({key})"),
            StepBy::Context => format!("{dir} event in the same context (Ctrl+{key})"),
            StepBy::Type => format!("{dir} event of the same type (Alt+{key})"),
            StepBy::Switch => format!("{dir} context switch (Shift+{key})"),
            StepBy::Row => format!("{dir} event on the selected row"),
            StepBy::Inversion => format!("{dir} priority inversion"),
        }
    }

    fn step(self, fwd: bool) -> Step {
        match self {
            StepBy::Event => if fwd { Step::Next } else { Step::Prev },
            StepBy::Context => Step::SameContext(fwd),
            StepBy::Type => Step::SameType(fwd),
            StepBy::Switch => Step::ContextSwitch(fwd),
            StepBy::Row => Step::Lane(fwd),
            StepBy::Inversion => Step::Inversion(fwd),
        }
    }
}

#[derive(Clone, Copy)]
enum Step {
    First,
    Last,
    Next,
    Prev,
    SameContext(bool),
    SameType(bool),
    ContextSwitch(bool),
    Lane(bool),
    Inversion(bool),
}

fn grid(ui: &mut Ui, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id).num_columns(2).striped(true).spacing([12.0, 3.0]).show(ui, |ui| {
        for (a, b) in rows {
            ui.label(RichText::new(a).weak());
            ui.add(egui::Label::new(b).selectable(true));
            ui.end_row();
        }
    });
}

/// Horizontal bar filling `f` (0..1) of the cell.
fn bar(ui: &mut Ui, f: f32, col: Color32) {
    let w = ui.available_width().max(40.0);
    let (r, _) = ui.allocate_exact_size(egui::vec2(w, 10.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 2.0, ui.visuals().faint_bg_color.gamma_multiply(2.0));
    let fr = egui::Rect::from_min_size(r.min, egui::vec2(r.width() * f.clamp(0.0, 1.0), r.height()));
    ui.painter().rect_filled(fr, 2.0, col);
}

fn bar_table(ui: &mut Ui, id: &str, heads: &[&str; 3], rows: Vec<(String, String, f64)>) {
    let max = rows.iter().map(|r| r.2).fold(0.0f64, f64::max).max(1e-9);
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .column(Column::initial(200.0).resizable(true))
        .column(Column::auto())
        .column(Column::exact(60.0))
        .column(Column::remainder())
        .header(18.0, |mut h| {
            for t in heads {
                h.col(|ui| { ui.strong(*t); });
            }
            h.col(|_| {});
        })
        .body(|body| {
            body.rows(20.0, rows.len(), |mut row| {
                let (a, b, p) = &rows[row.index()];
                row.col(|ui| { ui.add(egui::Label::new(a.as_str()).truncate()).on_hover_text(a.as_str()); });
                row.col(|ui| { ui.label(b); });
                row.col(|ui| { ui.label(format!("{p:.2}%")); });
                row.col(|ui| bar(ui, (*p / max) as f32, Color32::from_rgb(0, 170, 60)));
            });
        });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if std::env::var_os("TRACEX_TIMING").is_some() {
            thread_local!(static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
            LAST.with(|c| {
                if let Some(t) = c.get() {
                    eprintln!("frame interval {:?}", t.elapsed());
                }
                c.set(Some(std::time::Instant::now()));
            });
        }
        self.apply_theme(&ctx);

        // Files dropped on the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.into_iter().next() {
            self.open(&p);
        }

        let title = match &self.loaded {
            Some(l) => format!("TraceX for Linux - {}", l.t.path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            None => "TraceX for Linux".into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        self.keyboard(&ctx);

        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if self.loaded.is_some() {
            egui::Panel::right("details").resizable(true).default_size(330.0).size_range(220.0..=700.0).show(ui, |ui| self.details_panel(ui));
        }
        if let Some(s) = self.pending_step.take() {
            self.step(s);
        }
        let loaded = self.loaded.take();
        egui::CentralPanel::no_frame().show(ui, |ui| match &loaded {
            Some(l) => {
                let f = self.fmt();
                let t0 = std::time::Instant::now();
                let out = self.view.show(ui, l, &f);
                if std::env::var_os("TRACEX_TIMING").is_some() {
                    eprintln!("view {:?}", t0.elapsed());
                }
                self.hovered = out.hovered;
                self.cursor_domain = out.cursor_domain;
                if let Some(h) = out.hovered {
                    // Lightweight tooltip next to the pointer.
                    let rows = self.event_details(l, h);
                    egui::Tooltip::always_open(ctx.clone(), ui.layer_id(), egui::Id::unique("ev_tip"), egui::PopupAnchor::Pointer).show(|ui| {
                        ui.set_max_width(420.0);
                        grid(ui, "tip", &rows);
                    });
                }
                if let Some(a) = out.context_action {
                    match a {
                        ContextAction::SetMarker(i) => self.view.marker = Some(i),
                        ContextAction::ClearMarker => self.view.marker = None,
                        ContextAction::FindSameType(i, fwd) => {
                            self.view.selected = Some(i);
                            self.pending_step = Some(Step::SameType(fwd));
                        }
                        ContextAction::FindSameContext(i, fwd) => {
                            self.view.selected = Some(i);
                            self.pending_step = Some(Step::SameContext(fwd));
                        }
                        ContextAction::CopyDetails(i) => ctx.copy_text(self.details_text(l, i)),
                    }
                }
            }
            None => {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() / 3.0);
                        ui.heading("TraceX for Linux");
                        ui.label("Open a ThreadX trace (.trx, Intel HEX or S-record) with File > Open or Ctrl+O,\nor drop the file on this window.");
                        ui.add_space(8.0);
                        if ui.button("Open trace…").clicked() {
                            self.open_dialog();
                        }
                        if !self.cfg.recent.is_empty() {
                            ui.add_space(12.0);
                            ui.label(RichText::new("Recent").weak());
                            let mut pick = None;
                            for p in self.cfg.recent.iter().take(6) {
                                if ui.link(p.display().to_string()).clicked() {
                                    pick = Some(p.clone());
                                }
                            }
                            if let Some(p) = pick {
                                self.open(&p);
                            }
                        }
                    });
                });
            }
        });
        if self.loaded.is_none() {
            self.loaded = loaded;
        }

        self.windows(&ctx);
        self.run_test_hook(&ctx);
    }

}

impl Drop for App {
    fn drop(&mut self) {
        self.cfg.mode = self.view.mode;
        self.cfg.status_lines = self.view.status_lines;
        self.cfg.save();
    }
}
