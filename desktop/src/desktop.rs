//! Native immediate-mode desktop. No browser, IPC bridge or script runtime.
use crate::runtime::Result;
use crate::{advice, agent, compare, controls, host, queue, runtime::*, state};
#[path = "software.rs"]
mod software;
use egui::{self as e, *};
use serde_json::{json, Value as V};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
const INK: Color32 = Color32::from_rgb(7, 28, 41);
const NAV: Color32 = Color32::from_rgb(5, 21, 32);
const PAPER: Color32 = Color32::from_rgb(244, 250, 255);
const MINT: Color32 = Color32::from_rgb(83, 224, 207);
const ICE: Color32 = Color32::from_rgb(201, 234, 250);
const DIM: Color32 = Color32::from_rgb(190, 218, 228);
const LAV: Color32 = Color32::from_rgb(195, 185, 255);
const LINE: Color32 = Color32::from_rgb(49, 93, 109);
const TINT: Color32 = Color32::from_rgb(11, 73, 83);
// Source units stay binary in the monitor, MCP payloads, and saved records.
// Convert only when formatting readings for the desktop.
fn mb(mib: f64) -> f64 {
    mib * 1_048_576. / 1_000_000.
}
fn gb(gib: f64) -> f64 {
    gib * 1_073_741_824. / 1_000_000_000.
}
fn memory_label(value: &V) -> String {
    value
        .as_f64()
        .map(|n| format!("{:.0} MB", mb(n)))
        .unwrap_or_else(|| "—".into())
}

fn bold(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("Chip".into()))
}
fn title(p: &Painter, x: f32, y: f32, size: f32, c: Color32, s: impl ToString) {
    p.text(pos2(x, y), Align2::LEFT_TOP, s, bold(size), c);
}
fn text(p: &Painter, x: f32, y: f32, size: f32, c: Color32, s: impl ToString) {
    p.text(
        pos2(x, y),
        Align2::LEFT_TOP,
        s,
        FontId::proportional(size),
        c,
    );
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn line(p: &Painter, x: f32, y: f32, w: f32) {
    p.line_segment([pos2(x, y), pos2(x + w, y)], (1., LINE));
}
fn btn(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32, s: &str, kind: u8, enabled: bool) -> bool {
    let r = rect(x, y, w, h);
    let res = ui.put(
        r,
        Button::new(
            RichText::new(s)
                .font(bold(if h < 33. { 14. } else { 16. }))
                .color(if !enabled {
                    Color32::from_rgb(145, 176, 191)
                } else if kind == 2 {
                    INK
                } else if kind == 3 {
                    PAPER
                } else {
                    MINT
                }),
        )
        .fill(if !enabled {
            Color32::TRANSPARENT
        } else {
            match kind {
                1 => TINT,
                2 => MINT,
                _ => Color32::TRANSPARENT,
            }
        })
        .stroke(Stroke::NONE)
        .wrap_mode(TextWrapMode::Extend)
        .corner_radius(6.),
    );
    if enabled && res.hovered() {
        ui.painter()
            .rect_filled(r, 6., Color32::from_white_alpha(18));
    }
    enabled && res.clicked()
}
fn sky(p: &Painter, r: Rect, split: bool) {
    let mut m = Mesh::default();
    for (pt, c) in [
        (r.left_top(), Color32::from_rgb(7, 28, 41)),
        (r.right_top(), Color32::from_rgb(11, 73, 83)),
        (r.right_bottom(), Color32::from_rgb(10, 49, 64)),
        (r.left_bottom(), INK),
    ] {
        m.colored_vertex(pt, c)
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
    for i in 0..53 {
        let x = r.left() + r.width() * ((i * 167 + 33) % 197) as f32 / 197.;
        let y = r.top() + r.height() * ((i * 101 + 7) % 157) as f32 / 157.;
        // Keep the reading area clear. Split views put a mascot in each half.
        let local = (x - r.left()) / r.width();
        if (split && (local * 2.).fract() < 0.47) || (!split && local < 0.61) {
            continue;
        }
        let col = Color32::from_white_alpha(if i % 6 == 0 { 120 } else { 55 });
        p.circle_filled(pos2(x, y), if i % 5 == 0 { 1.6 } else { 0.9 }, col);
        if i % 13 == 0 {
            for v in [vec2(4., 0.), vec2(0., 5.)] {
                p.line_segment([pos2(x, y) - v, pos2(x, y) + v], (1., col));
            }
        }
    }
}
fn load(ctx: &Context, bytes: &[u8], name: &str) -> TextureHandle {
    let im = ::image::load_from_memory(bytes).unwrap().into_rgba8();
    ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
fn fit(p: &Painter, x: f32, y: f32, w: f32, c: Color32, s: &str) {
    let mut part = String::new();
    for ch in s.chars().take((w / 6.) as usize) {
        part.push(ch)
    }
    let mut cut = part.len() != s.len();
    while !part.is_empty() && p.layout_no_wrap(part.clone(), bold(16.), c).size().x > w - 13. {
        part.pop();
        cut = true
    }
    if cut {
        part.push('…')
    }
    title(p, x, y, 16., c, part)
}
fn activity_reason(r: &V, narrow: bool) -> (String, String) {
    let reason = r["awake_reason"].as_str().unwrap_or("");
    let held = r["held"].as_u64().unwrap_or(0);
    let simple = |s: &str| (s.to_owned(), String::new());
    if r["state"] == "asleep" {
        return simple("Asleep");
    }
    if reason == "starting" {
        return simple("Starting");
    }
    if reason == "request" || r["state"] == "busy" {
        return simple("Active request");
    }
    if held > 0 {
        return (
            "User hold".into(),
            format!("{} min left", held.div_ceil(60)),
        );
    }
    match reason {
        "page" => {
            let left = match r["page_left"].as_u64() {
                Some(0) | None => "Checking…".to_owned(),
                Some(n) if n < 60 => format!("{n} sec left"),
                Some(n) => format!("{} min left", n.div_ceil(60)),
            };
            (
                if narrow {
                    "Next page"
                } else {
                    "Waiting for page"
                }
                .into(),
                left,
            )
        }
        "subscription" => {
            if narrow {
                ("Subscribed".into(), "Live updates".into())
            } else {
                simple("Subscribed")
            }
        }
        "protected" => {
            if narrow {
                ("Session".into(), "protected".into())
            } else {
                simple("Session protected")
            }
        }
        "connection" => simple("TCP active"),
        "checking" => simple("Checking TCP"),
        "review" => simple("Review settings"),
        "kept" => ("Kept connected".into(), "by you".into()),
        _ if r["connected"] == true => simple("Connected"),
        _ => simple(&format!("Idle {}s", r["idle"].as_u64().unwrap_or(0))),
    }
}

fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "geist-semibold".into(),
        FontData::from_static(include_bytes!("../ui/assets/Geist-SemiBold.ttf")).into(),
    );
    let mut names = fonts.families[&FontFamily::Proportional].clone();
    names.insert(0, "geist-semibold".into());
    fonts.font_data.insert(
        "geist".into(),
        FontData::from_static(include_bytes!("../ui/assets/Geist-Regular.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "geist".into());
    fonts
        .families
        .insert(FontFamily::Name("Chip".into()), names);
    ctx.set_fonts(fonts);
    let mut style = (*ctx.global_style()).clone();
    style.visuals = Visuals::dark();
    style.visuals.panel_fill = INK;
    style.visuals.override_text_color = Some(PAPER);
    style.visuals.extreme_bg_color = NAV;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(16.));
    style.text_styles.insert(TextStyle::Button, bold(16.));
    style.spacing.item_spacing = vec2(10., 10.);
    style.spacing.button_padding = vec2(13., 9.);
    style.visuals.widgets.inactive.bg_fill = TINT;
    style.visuals.widgets.inactive.weak_bg_fill = TINT;
    style.visuals.selection.bg_fill = Color32::from_rgb(14, 93, 104);
    ctx.set_global_style(style);
}
enum Event {
    Sample(V),
    Done(String, Result<V>),
}
// Require consecutive samples of the same live gateway. A replay, a missing
// heartbeat or an already sleeping server cannot trigger this suggestion.
fn observed_sleep(before: &V, after: &V) -> bool {
    before["rows"].as_array().is_some_and(|rows| {
        rows.iter().any(|old| {
            matches!(old["state"].as_str(), Some("awake" | "busy"))
                && old["mib"].as_f64().is_some_and(|m| m > 0.)
                && old["id"].as_u64().is_some()
                && after["rows"].as_array().is_some_and(|next| {
                    next.iter().any(|new| {
                        new["state"] == "asleep"
                            && new["mib"].as_f64() == Some(0.)
                            && ["id", "server", "client"]
                                .iter()
                                .all(|k| new[*k] == old[*k])
                    })
                })
        })
    })
}
fn star_preference() -> Result<std::path::PathBuf> {
    Ok(root()?.join("star-dismissed.json"))
}
#[test]
fn star_requires_observed_sleep() {
    let live =
        json!({"rows":[{"id":12,"state":"busy","mib":4.0,"server":"files","client":"editor"}]});
    let mut asleep = live.clone();
    asleep["rows"][0]["state"] = json!("asleep");
    asleep["rows"][0]["mib"] = json!(0);
    assert!(observed_sleep(&live, &asleep));
    assert!(!observed_sleep(&asleep, &asleep));
    assert!(!observed_sleep(&live, &json!({})));
    assert!(!observed_sleep(&json!({}), &asleep));
    asleep["rows"][0]["id"] = json!(13);
    assert!(!observed_sleep(&live, &asleep));
}
struct App {
    star_ready: bool,
    star_hidden: bool,
    sleep: TextureHandle,
    wake: TextureHandle,
    icon: TextureHandle,
    tab: usize,
    widget: bool,
    compact: bool,
    pinned: bool,
    demo: bool,
    filter: String,
    choice: usize,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    data: V,
    found: V,
    confirm: Option<V>,
    delay: usize,
    busy: bool,
    message: String,
    answer: V,
    plan: V,
    metrics: V,
    record: V,
    old: bool,
    playing: bool,
    elapsed: f64,
    time: Instant,
    pair: usize,
    more: bool,
}
impl App {
    fn new(ctx: &Context, demo: bool, compact: bool, widget: bool) -> Self {
        setup(ctx);
        let (tx, rx) = mpsc::channel();
        if !demo {
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let mut history = state::History::default();
                let mut cpu = controls::Cpu::default();
                let start = Instant::now();
                loop {
                    let mut v = state::snapshot();
                    v["cpu"] = json!(cpu.sample());
                    v["queue"] = queue::status();
                    if !widget {
                        history.observe(&mut v, start.elapsed().as_secs())
                    }
                    if tx.send(Event::Sample(v)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                    thread::sleep(Duration::from_secs(2));
                }
            });
        }
        Self {
            star_ready: false,
            star_hidden: demo || widget || star_preference().map_or(true, |p| p.exists()),
            sleep: load(ctx, include_bytes!("../ui/assets/idle.webp"), "Asleep"),
            wake: load(ctx, include_bytes!("../ui/assets/awake.webp"), "Awake"),
            icon: load(ctx, include_bytes!("../ui/assets/sleepyram.ico"), "Icon"),
            tab: 0,
            widget,
            compact,
            pinned: true,
            demo,
            filter: String::new(),
            choice: 0,
            tx,
            rx,
            data: if demo {
                state::fixture()
            } else {
                json!({"rows":[],"mode":"Off","health":"Checking"})
            },
            found: if demo {
                json!([{"agent":"Editor","server":"Files","mode":"direct","program":"files.exe"},{"agent":"Assistant","server":"Search","mode":"managed","program":"SleepyRAM.exe"}])
            } else {
                V::Null
            },
            confirm: None,
            delay: 600,
            busy: false,
            message: String::new(),
            answer: V::Null,
            plan: V::Null,
            metrics: V::Null,
            record: serde_json::from_str(include_str!("../ui/evidence.json")).unwrap(),
            old: false,
            playing: false,
            elapsed: 5.23,
            time: Instant::now(),
            pair: 0,
            more: false,
        }
    }
    fn chip(&self, p: &Painter, awake: bool, c: Pos2, size: f32) {
        let t = if awake { &self.wake } else { &self.sleep };
        let wh = t.resolution_vec2();
        let r = Rect::from_center_size(c, wh * (size / wh.max_elem()));
        p.image(t.id(), r, rect(0., 0., 1., 1.), Color32::WHITE);
    }
    fn run(&mut self, op: &str, ctx: &Context) {
        if self.demo {
            if matches!(op, "widget" | "dashboard") {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = background(&exe)
                        .args([
                            "--demo",
                            if op == "widget" {
                                "--widget"
                            } else {
                                "--dashboard"
                            },
                        ])
                        .spawn();
                }
            }
            return;
        }
        if self.busy && op != "queue-stop" {
            return;
        }
        self.message = if matches!(op, "focus:window" | "focus:game") {
            "Switch to the target window within five seconds.".into()
        } else {
            "Working…".into()
        };
        self.busy = true;
        let cmd = op.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let r = match cmd.as_str() {
                "inspect" => Ok(
                    json!({"processes":host::inspect(),"metrics":agent::capacity(),"io":crate::sensors::rates()}),
                ),
                "advisor" => advice::tool(None),
                "compare" => compare::pairs(5),
                "unload" => Ok(host::unload()),
                a if a.starts_with("audit:") => Ok(host::audit(std::path::Path::new(&a[6..]))),
                a if a.starts_with("review:") || a.starts_with("run:") || a == "queue-stop" => {
                    queue::action(a)
                }
                _ => controls::execute(&cmd),
            };
            let _ = tx.send(Event::Done(cmd, r));
            ctx.request_repaint();
        });
    }
    fn poll(&mut self) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                Event::Sample(v) => {
                    if !self.star_hidden && !self.star_ready {
                        self.star_ready = observed_sleep(&self.data, &v);
                    }
                    self.data = v;
                }
                Event::Done(cmd, r) => {
                    self.busy = false;
                    match r {
                        Err(e) => self.message = e,
                        Ok(v) => {
                            self.message = v["message"].as_str().unwrap_or("").to_owned();
                            if v["servers"].is_array() {
                                self.found = v["servers"].clone()
                            }
                            if cmd == "inspect" {
                                self.metrics = v.clone()
                            }
                            if cmd.starts_with("review:") {
                                self.plan = v.clone()
                            }
                            if cmd.starts_with("run:") {
                                self.plan = V::Null
                            }
                            if matches!(cmd.as_str(), "advisor" | "compare" | "unload") {
                                self.answer = v
                            }
                        }
                    }
                }
            }
        }
    }
    fn toggle(&mut self, ctx: &Context) {
        self.compact = !self.compact;
        ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(if self.compact {
            vec2(840., 665.)
        } else {
            vec2(1200., 810.)
        }));
    }
    fn activity(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let rows = self.data["rows"].as_array().cloned().unwrap_or_default();
        let n = rows.len();
        let sleep = rows.iter().filter(|r| r["state"] == "asleep").count();
        let awake = n - sleep;
        let busy = rows.iter().filter(|r| r["state"] == "busy").count();
        let mem = mb(rows.iter().filter_map(|r| r["mib"].as_f64()).sum::<f64>());
        let cpu = self.data["cpu"]
            .as_u64()
            .map(|n| format!("{n}%"))
            .unwrap_or_else(|| "…".into());
        let ram = self.data["free"]
            .as_f64()
            .map(|n| format!("{:.1} GB", gb(n)))
            .unwrap_or_else(|| "…".into());
        let health = self.data["health"].as_str().unwrap_or("Unknown").to_owned();
        let can = !self.demo && !self.busy && rows.iter().any(|r| r["eligible"] == true);
        if self.widget {
            p.rect_filled(rect(0., 0., w, 44.), 0., NAV);
            if btn(ui, 6., 5., 108., 33., "SleepyRAM", 3, true) {
                self.run("dashboard", &ctx)
            }
            text(
                &p,
                w * 0.49,
                14.,
                13.,
                ICE,
                if self.demo { "Demo" } else { "This PC" },
            );
            if btn(
                ui,
                w - 72.,
                6.,
                66.,
                31.,
                if self.pinned { "Unpin" } else { "Pin" },
                0,
                true,
            ) {
                self.pinned = !self.pinned;
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.pinned {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                }))
            }
            let q = (h - 88.) * 0.5;
            sky(&p, rect(0., 44., w, q), true);
            for (i, (s, k)) in [
                (sleep.to_string(), "Asleep"),
                (awake.to_string(), "Awake"),
                (cpu, "CPU"),
                (ram, "Free RAM"),
            ]
            .iter()
            .enumerate()
            {
                let x = w * 0.5 * (i % 2) as f32;
                let y = 44. + (i / 2) as f32 * q + q * 0.5;
                title(
                    &p,
                    x + 15.,
                    y - 31.,
                    if i < 2 { 36. } else { 25. },
                    [PAPER, ICE, MINT, MINT][i],
                    s,
                );
                title(&p, x + 16., y + 7., 15., DIM, k);
                if i < 2 {
                    self.chip(
                        &p,
                        i == 1,
                        pos2(x + w * 0.353, y),
                        f32::min(q * 0.95, w * 0.22),
                    )
                }
            }
            p.line_segment([pos2(w / 2., 44.), pos2(w / 2., h - 44.)], (1., LINE));
            line(&p, 0., 44. + q, w);
            p.rect_filled(rect(0., h - 44., w, 44.), 0., NAV);
            text(
                &p,
                12.,
                h - 30.,
                13.,
                DIM,
                if self.message.is_empty() {
                    format!("Regulator · {health}")
                } else {
                    self.message.chars().take(26).collect()
                },
            );
            if btn(ui, w - 95., h - 38., 88., 32., "Nap idle", 0, can) {
                self.run("nap", &ctx)
            }
            return;
        }
        let margin = 0.04 * w;
        if btn(
            ui,
            w - 242.,
            68.,
            116.,
            32.,
            if self.compact {
                "Wide view"
            } else {
                "2 × 2 view"
            },
            0,
            true,
        ) {
            self.toggle(&ctx)
        }
        if btn(ui, w - 123., 68., 100., 32., "Widget", 0, true) {
            self.run("widget", &ctx)
        }
        if self.compact {
            let q = (h - 182.) * 0.5;
            let split = w * 0.5;
            sky(&p, rect(0., 106., w, q), true);
            line(&p, 0., 106. + q, w);
            p.line_segment([pos2(split, 106.), pos2(split, h - 76.)], (1., LINE));
            for i in 0..2 {
                let x = i as f32 * split;
                let y = 106. + q * 0.5;
                self.chip(
                    &p,
                    i == 1,
                    pos2(x + split * 0.71, y),
                    f32::min(q * 0.79, split * 0.46),
                );
                title(
                    &p,
                    x + margin,
                    y - 77.,
                    68.,
                    if i == 0 { LAV } else { ICE },
                    if i == 0 { sleep } else { awake },
                );
                title(
                    &p,
                    x + margin,
                    y - 1.,
                    22.,
                    PAPER,
                    if i == 0 { "Asleep" } else { "Awake" },
                );
                let names = rows
                    .iter()
                    .filter(|r| (r["state"] == "asleep") == (i == 0))
                    .take(2)
                    .filter_map(|r| r["server"].as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                fit(
                    &p,
                    x + margin,
                    y + 39.,
                    split * 0.41,
                    DIM,
                    if names.is_empty() { "No tools" } else { &names },
                );
                let a = ui
                    .interact(
                        rect(x, 106., split, q),
                        Id::unique(("tools", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if a.clicked() {
                    self.choice = if i == 0 { 2 } else { 1 };
                    self.filter.clear();
                    self.toggle(&ctx)
                }
            }
            let y = 106. + q * 1.5 - 74.;
            let right = split + margin;
            let len = split - 2. * margin;
            title(&p, margin, y, 27., PAPER, "This PC");
            title(&p, right, y, 27., PAPER, "Auto");
            for (i, (k, v, frac)) in [
                ("CPU", cpu, self.data["cpu"].as_f64().unwrap_or(0.) / 100.),
                (
                    "Free RAM",
                    ram,
                    self.data["free"].as_f64().unwrap_or(0.)
                        / self.data["total"].as_f64().unwrap_or(1.),
                ),
            ]
            .iter()
            .enumerate()
            {
                let yy = y + 48. + i as f32 * 52.;
                text(&p, margin, yy, 16., DIM, k);
                p.text(
                    pos2(split - margin, yy),
                    Align2::RIGHT_TOP,
                    v,
                    bold(18.),
                    MINT,
                );
                p.rect_filled(rect(margin, yy + 29., len, 5.), 0., LINE);
                p.rect_filled(
                    rect(margin, yy + 29., len * frac.clamp(0., 1.) as f32, 5.),
                    0.,
                    if i == 0 { MINT } else { LAV },
                );
            }
            for (i, (name, value)) in [
                ("Saved", self.data["mode"].as_str().unwrap_or("Off")),
                ("Regulator", &health),
                (
                    "Focus",
                    if self.data["protected"] == true {
                        "Active"
                    } else {
                        "Inactive"
                    },
                ),
            ]
            .iter()
            .enumerate()
            {
                let yy = y + 47. + i as f32 * 37.;
                text(&p, right, yy, 16., DIM, name);
                p.text(
                    pos2(w - margin, yy),
                    Align2::RIGHT_TOP,
                    *value,
                    bold(18.),
                    if i == 1 && health != "Online" {
                        ICE
                    } else {
                        MINT
                    },
                );
            }
            if ui
                .interact(
                    rect(split, 106. + q, split, q),
                    Id::unique("auto"),
                    Sense::click(),
                )
                .clicked()
            {
                self.tab = 3
            }
            p.rect_filled(rect(0., h - 76., w, 76.), 0., NAV);
            if btn(
                ui,
                margin,
                h - 58.,
                170.,
                40.,
                if n == 0 {
                    "Connect tools"
                } else {
                    "Nap idle servers"
                },
                2,
                n == 0 || can,
            ) {
                if n == 0 {
                    self.tab = 1
                } else {
                    self.run("nap", &ctx)
                }
            }
            text(
                &p,
                margin + 190.,
                h - 45.,
                15.,
                DIM,
                format!("{busy} working   ·   {mem:.1} MB in use"),
            );
            return;
        }
        let top = 106.;
        let bh = (h * 0.314).clamp(196., 270.);
        sky(&p, rect(0., top, w, bh), false);
        let center = pos2(w * 0.805, top + bh * 0.5);
        for i in 0..2 {
            let pts = (0..=90)
                .map(|j| {
                    let a = j as f32 * std::f32::consts::TAU / 90.;
                    let x = a.cos() * w * 0.17;
                    center
                        + vec2(
                            x,
                            a.sin() * bh * 0.13 + x * (if i == 0 { 0.18 } else { -0.18 }),
                        )
                })
                .collect();
            p.add(Shape::line(
                pts,
                Stroke::new(1.0f32, Color32::from_white_alpha(74)),
            ));
        }
        self.chip(&p, busy > 0, center, bh * 0.80);
        title(
            &p,
            margin,
            top + bh * 0.15,
            (w * 0.048).min(60.),
            PAPER,
            if n == 0 {
                "No servers connected".into()
            } else {
                format!("{sleep} of {n} servers asleep")
            },
        );
        text(
            &p,
            margin,
            top + bh * 0.46,
            17.,
            DIM,
            if n == 0 {
                "Choose one trusted local MCP tool to get started.".into()
            } else {
                format!("{awake} awake   ·   {busy} working   ·   {mem:.1} MB in use")
            },
        );
        if btn(
            ui,
            margin,
            top + bh * 0.68,
            163.,
            42.,
            if n == 0 {
                "Connect tools"
            } else {
                "Nap idle servers"
            },
            2,
            n == 0 || can,
        ) {
            if n == 0 {
                self.tab = 1
            } else {
                self.run("nap", &ctx)
            }
        }
        text(
            &p,
            margin + 185.,
            top + bh * 0.68 + 13.,
            14.,
            DIM,
            if self.demo {
                "Demo only"
            } else if n == 0 {
                "Scan is read-only"
            } else {
                "Idle for at least a minute"
            },
        );
        let y = top + bh + 16.;
        for (i, s) in ["All", "Awake", "Asleep"].iter().enumerate() {
            if btn(
                ui,
                margin + 85. * i as f32,
                y,
                80.,
                35.,
                s,
                if self.choice == i { 1 } else { 3 },
                true,
            ) {
                self.choice = i;
            }
        }
        ui.put(
            rect(w - margin - 232., y, 232., 36.),
            TextEdit::singleline(&mut self.filter)
                .hint_text("Find server or agent")
                .margin(Margin::same(8)),
        );
        let x = |f: f32| margin + f * (w - 2. * margin);
        let compact = w < 1080.;
        for (f, name) in [
            (0., "Server"),
            (0.18, "Agent"),
            (0.35, "Last 60 seconds"),
            (0.57, "State"),
            (0.735, "RAM used"),
            (0.89, "Hold"),
        ] {
            title(
                &p,
                x(f),
                y + 57.,
                if compact { 13. } else { 15. },
                LAV,
                name,
            );
        }
        line(&p, margin, y + 86., w - 2. * margin);
        let area = rect(margin, y + 88., w - 2. * margin, h - y - 88.);
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                let query = self.filter.to_lowercase();
                let mut shown = 0;
                for r in &rows {
                    let s = r["state"].as_str().unwrap_or("");
                    let name = r["server"].as_str().unwrap_or("");
                    let client = r["client"].as_str().unwrap_or("");
                    if (self.choice != 0 && (self.choice == 2) != (s == "asleep"))
                        || !format!("{name} {client}").to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    shown += 1;
                    let row = ui.allocate_space(vec2(area.width() - 12., 47.)).1;
                    let y = row.top() + 13.;
                    let p = ui.painter().clone();
                    fit(&p, margin, y, x(0.175) - margin, PAPER, name);
                    fit(&p, x(0.18), y, x(0.35) - x(0.18), DIM, client);
                    let mut last: Option<(Pos2, usize, f32)> = None;
                    for a in r["trace"].as_array().into_iter().flatten() {
                        let t = a[0].as_f64().unwrap_or(0.) as f32;
                        let state = a[1].as_u64().unwrap_or(0) as usize;
                        let pt = pos2(x(0.35 + 0.19 * (1. - t / 60.)), y + 17. - 8. * state as f32);
                        if let Some((prev, l, sec)) = last {
                            if sec - t < 5. {
                                p.add(Shape::line(
                                    vec![prev, pos2(pt.x, prev.y), pt],
                                    (2., [LAV, MINT, ICE][l]),
                                ));
                            }
                        }
                        last = Some((pt, state, t));
                    }
                    if let Some((pt, l, _)) = last {
                        p.circle_filled(pt, 2.5, [LAV, MINT, ICE][l]);
                    }
                    let held = r["held"].as_u64().unwrap_or(0);
                    let (label, detail) = activity_reason(r, compact);
                    let multiline = !detail.is_empty();
                    if multiline {
                        text(&p, x(0.57), y + 12., 13., DIM, detail);
                    }
                    title(
                        &p,
                        x(0.57),
                        if multiline { y - 7. } else { y },
                        if compact { 14. } else { 16. },
                        match s {
                            "busy" => ICE,
                            "awake" => MINT,
                            _ => LAV,
                        },
                        label,
                    );
                    text(
                        &p,
                        x(0.735),
                        y,
                        14.,
                        DIM,
                        if s == "asleep" {
                            "—".into()
                        } else {
                            r["mib"]
                                .as_f64()
                                .map(|n| format!("{:.1} MB", mb(n)))
                                .unwrap_or_else(|| "—".into())
                        },
                    );
                    if s != "asleep" && r["timed"] == true && r["connected"] != true {
                        let rct = rect(x(0.88), y - 6., 72., 31.);
                        let b = ui.interact(
                            rct,
                            Id::unique(("hold", r["id"].as_u64())),
                            Sense::click(),
                        );
                        title(
                            &p,
                            rct.left() + 6.,
                            y,
                            14.,
                            MINT,
                            if held > 0 { "Release" } else { "15 min" },
                        );
                        if b.clicked() {
                            self.run(
                                &format!(
                                    "{}:{}",
                                    if held > 0 { "release" } else { "hold" },
                                    r["id"]
                                ),
                                &ctx,
                            )
                        }
                    }
                    line(&p, margin, row.bottom() + 4., area.width());
                }
                if shown == 0 {
                    ui.add_space(18.);
                    ui.label(if n == 0 {
                        "Open Connect tools, then restart your agent."
                    } else {
                        "No matches. Try All or clear the search."
                    });
                }
            });
        });
    }
    fn replay(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let p = ui.painter().clone();
        let margin = w * 0.045;
        let samples = &self.record[if self.old { "samples" } else { "latest" }];
        let start = samples[0]["time"].as_f64().unwrap();
        let mid = samples[1]["time"].as_f64().unwrap() - start;
        let end = samples[2]["time"].as_f64().unwrap() - start;
        if self.playing {
            self.elapsed = (self.elapsed + self.time.elapsed().as_secs_f64() * 2.).min(end);
            self.time = Instant::now();
            if self.elapsed >= end {
                self.playing = false
            }
            ui.ctx().request_repaint_after(Duration::from_millis(33))
        }
        let i = if self.elapsed >= end {
            2
        } else if self.elapsed >= mid {
            1
        } else {
            0
        };
        let bh = (w * 0.30).clamp(256., 340.);
        let offset = ui.cursor().top();
        let y = offset;
        sky(&p, rect(0., y, w, bh), false);
        let fs = (w * 0.057).clamp(42., 72.);
        title(&p, margin, y + 22., fs, PAPER, "One file.");
        title(&p, margin, y + 22. + fs, fs, MINT, "One wake-up.");
        let by = y + 35. + 2. * fs;
        text(
            &p,
            margin,
            by,
            16.,
            PAPER,
            "Only A wrote and read the test file.",
        );
        text(&p, margin, by + 23., 16., PAPER, "B and C stayed asleep.");
        text(
            &p,
            margin,
            by + 59.,
            14.,
            DIM,
            "Three synthetic servers  ·  Windows  ·  5 s timeout",
        );
        text(
            &p,
            margin,
            by + 82.,
            14.,
            MINT,
            if self.old {
                "Original Python gateway"
            } else {
                "Updated Python gateway"
            },
        );
        let center = pos2(w * 0.727, y + bh * 0.44);
        for tilt in [-0.22, 0.22] {
            p.add(Shape::line(
                (0..=96)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::TAU / 96.;
                        let dx = w * 0.235 * a.cos();
                        center + vec2(dx, bh * 0.153 * a.sin() + dx * tilt)
                    })
                    .collect(),
                (1., Color32::from_white_alpha(100)),
            ));
        }
        for (j, offset) in [-0.16, 0., 0.16].iter().enumerate() {
            let active = i == 1 && j == 1;
            let size = if j == 1 {
                (w * 0.17).min(185.)
            } else {
                (w * 0.095).min(111.)
            };
            let c = center + vec2(w * offset, if j == 1 { -13. } else { 37. });
            self.chip(&p, active, c, size);
            p.text(
                pos2(c.x, c.y + size / 2.),
                Align2::CENTER_TOP,
                ["Tool B", "Tool A", "Tool C"][j],
                bold(17.),
                PAPER,
            );
            p.text(
                pos2(c.x, c.y + size / 2. + 21.),
                Align2::CENTER_TOP,
                if active { "Awake" } else { "Asleep" },
                bold(14.),
                if active { ICE } else { LAV },
            );
        }
        let y = y + bh + 15.;
        title(
            &p,
            margin,
            y,
            22.,
            PAPER,
            [
                "All three tools were asleep.",
                "Tool A passed the file check.",
                "All three were asleep again.",
            ][i],
        );
        text(
            &p,
            margin,
            y + 32.,
            15.,
            DIM,
            format!(
                "Recorded at {:.2} s   ·   Replay at 2× speed",
                samples[i]["time"].as_f64().unwrap()
            ),
        );
        p.text(
            pos2(w - margin, y),
            Align2::RIGHT_TOP,
            format!("{:.1} MB", mb(samples[i]["memory"].as_f64().unwrap())),
            bold(29.),
            MINT,
        );
        p.text(
            pos2(w - margin, y + 34.),
            Align2::RIGHT_TOP,
            "Combined private memory",
            FontId::proportional(14.),
            DIM,
        );
        if btn(
            ui,
            margin,
            y + 73.,
            130.,
            39.,
            if self.playing {
                "Pause"
            } else if self.elapsed >= end {
                "Replay"
            } else {
                "Play test"
            },
            2,
            true,
        ) {
            if self.elapsed >= end {
                self.elapsed = 0.;
            }
            self.playing = !self.playing;
            self.time = Instant::now()
        }
        let x = margin + 187.;
        let len = w - margin - 49. - x;
        line(&p, x, y + 82., len);
        p.line_segment(
            [
                pos2(x, y + 82.),
                pos2(x + len * (self.elapsed / end) as f32, y + 82.),
            ],
            (3., ICE),
        );
        for (k, t) in [0., mid, end].iter().enumerate() {
            let cx = x + len * (*t / end) as f32;
            p.circle_filled(pos2(cx, y + 82.), 6., if i == k { ICE } else { LAV });
            if btn(
                ui,
                cx - 50.,
                y + 91.,
                100.,
                28.,
                ["Asleep", "Awake", "Asleep"][k],
                if k == i { 3 } else { 0 },
                true,
            ) {
                self.playing = false;
                self.elapsed = *t;
            }
        }
        let y = y + 134.;
        if btn(
            ui,
            margin,
            y,
            174.,
            32.,
            if self.old {
                "View update"
            } else {
                "View original"
            },
            1,
            true,
        ) {
            self.old = !self.old;
            self.playing = false;
            self.elapsed = if self.old { 4.28 } else { 5.23 };
            self.pair = 0;
        }
        text(
            &p,
            margin + 196.,
            y + 7.,
            15.,
            DIM,
            "Python gateway tests. These figures do not measure the Rust build.",
        );
        let y = y + 59.;
        title(
            &p,
            margin,
            y,
            29.,
            PAPER,
            if self.old {
                "Original vs. direct"
            } else {
                "Updated vs. original"
            },
        );
        for k in 0..6 {
            let label = if k == 0 {
                "Median".into()
            } else {
                k.to_string()
            };
            if btn(
                ui,
                w - margin - 309.
                    + if k == 0 {
                        0.
                    } else {
                        83. + (k - 1) as f32 * 45.
                    },
                y,
                if k == 0 { 80. } else { 40. },
                33.,
                &label,
                if self.pair == k { 1 } else { 3 },
                true,
            ) {
                self.pair = k
            }
        }
        let data = &self.record[if self.old { "runs" } else { "updates" }][self.pair];
        for col in 0..2 {
            let x = margin + w * 0.48 * col as f32;
            let ww = w * 0.43;
            title(
                &p,
                x,
                y + 60.,
                20.,
                MINT,
                if col == 0 {
                    "After idle"
                } else {
                    "While awake"
                },
            );
            let count = if self.old { 2 } else { 3 };
            for k in 0..count {
                let n = data[k + col * count].as_f64().unwrap();
                let yy = y + 101. + k as f32 * 34.;
                text(&p, x, yy, 15., PAPER, ["Direct", "Original", "Updated"][k]);
                let len = ww - 175.;
                p.rect_filled(rect(x + 74., yy + 5., len, 10.), 0., LINE);
                p.rect_filled(
                    rect(x + 74., yy + 5., len * n as f32 / 400., 10.),
                    0.,
                    [LAV, ICE, MINT][k],
                );
                p.text(
                    pos2(x + ww, yy),
                    Align2::RIGHT_TOP,
                    format!("{:.2} MB", mb(n)),
                    bold(15.),
                    PAPER,
                );
            }
        }
        let y = y + 217.;
        text(
            &p,
            margin,
            y,
            16.,
            DIM,
            if self.old {
                "Median re-wake took 251 ms. The slowest of 15 took 964 ms."
            } else {
                "Median re-wake took 235 ms, up from 205 ms. A warm echo fell from 3.98 to 2.92 ms."
            },
        );
        text(
            &p,
            margin,
            y + 25.,
            16.,
            DIM,
            "The separate real-server check showed no idle memory improvement.",
        );
        if btn(
            ui,
            margin,
            y + 59.,
            173.,
            34.,
            if self.more {
                "Hide method"
            } else {
                "How we tested"
            },
            1,
            true,
        ) {
            self.more = !self.more
        }
        if self.more {
            text(
                &p,
                margin,
                y + 109.,
                15.,
                PAPER,
                "Five paired trials. Each server allocated about 101 MB. Totals include gateways.",
            );
            text(
                &p,
                margin,
                y + 135.,
                15.,
                PAPER,
                "The test used a five-second timeout. Normal operation defaults to ten minutes.",
            );
        }
        ui.set_min_height((y - offset + if self.more { 185. } else { 130. }).max(h));
    }
    fn page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let ready = !self.demo && !self.busy;
        ui.spacing_mut().item_spacing = vec2(10., 12.);
        let heading = |ui: &mut Ui, s: &str| {
            ui.label(RichText::new(s).font(bold(39.)).color(PAPER));
        };
        let label = |ui: &mut Ui, s: &str| {
            ui.label(RichText::new(s).font(bold(22.)).color(MINT));
        };
        if self.tab == 1 {
            heading(ui, "Connect one tool.");
            ui.label("Scanning leaves every tool as it is. Choose Connect to review when a tool can safely sleep.");
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(ready, Button::new("Scan this PC")).clicked() {
                    self.run("scan", &ctx)
                }
                ui.label("Sleep after");
                for (v, s) in [
                    (60, "1 min"),
                    (300, "5 min"),
                    (600, "10 min"),
                    (1800, "30 min"),
                ] {
                    ui.selectable_value(&mut self.delay, v, s);
                }
            });
            ui.colored_label(
                ICE,
                if self.demo {
                    "Example tools only. Scanning and changes are disabled."
                } else {
                    "Scanning is read-only. Close your agent before changing a connection."
                },
            );
            let items = self.found.as_array().cloned().unwrap_or_default();
            if self.found.is_array() && items.is_empty() {
                ui.label(
                    "No supported entries found. Configure a local MCP server in your agent first.",
                );
            }
            for item in items {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let action = match item["mode"].as_str() {
                        Some("managed") => "Restore",
                        Some("migrate") => "Upgrade",
                        _ => "Connect",
                    };
                    if ui
                        .add_enabled(ready && item["reason"] == "", Button::new(action))
                        .clicked()
                    {
                        let mut request = item.clone();
                        request["choice"] = json!("");
                        self.confirm = Some(request)
                    }
                    label(ui, item["server"].as_str().unwrap_or("?"));
                    ui.label(format!(
                        "{}   ·   {}   ·   {}",
                        item["agent"].as_str().unwrap_or(""),
                        item["program"].as_str().unwrap_or(""),
                        item["scope"].as_str().unwrap_or("User")
                    ));
                    if let Some(reason) = item["reason"].as_str() {
                        ui.colored_label(ICE, reason);
                    }
                });
            }
        } else if self.tab == 3 {
            heading(ui, "Behind the scenes.");
            if self.star_ready && !self.star_hidden && !self.demo {
                ui.horizontal_wrapped(|ui| {
                    ui.label("A tool went to sleep. Finding SleepyRAM useful?");
                    let open = ui.link("Star on GitHub").clicked();
                    let hide = ui.button("Dismiss").clicked();
                    if open || hide {
                        if open
                            && !std::env::var_os("SystemRoot").is_some_and(|dir| {
                                std::process::Command::new(
                                    std::path::PathBuf::from(dir).join("explorer.exe"),
                                )
                                .arg("https://github.com/ZeroFoundryAI/SleepyRAM")
                                .spawn()
                                .is_ok()
                            })
                        {
                            self.message = "Could not open GitHub.".into();
                            return;
                        }
                        self.star_hidden = true;
                        if star_preference()
                            .and_then(|p| save(&p, &json!(true)))
                            .is_err()
                        {
                            self.message =
                                "Hidden for this session. Could not save your preference.".into();
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                for (k, key) in [
                    ("Saved Auto", "mode"),
                    ("Regulator", "health"),
                    ("Focus", "focus"),
                ] {
                    ui.label(k);
                    label(ui, self.data[key].as_str().unwrap_or("Off"));
                    ui.add_space(15.);
                }
            });
            if self.data["live"].is_object()
                && self.data["live"]["version"].as_str() != Some(env!("CARGO_PKG_VERSION"))
            {
                ui.colored_label(ICE, "An older controller is running. Stop Auto, wait for Offline, then start it here.");
            } else {
                ui.label(concat!(
                    "SleepyRAM ",
                    env!("CARGO_PKG_VERSION"),
                    "   ·   Gateways work independently of Auto."
                ));
            }
            ui.separator();
            label(ui, "Open SleepyRAM in");
            let view = self.data["view"].as_str().unwrap_or("wide").to_owned();
            ui.horizontal_wrapped(|ui| {
                for (key, name) in [("wide", "Wide"), ("compact", "2 × 2"), ("widget", "Widget")] {
                    if ui
                        .add_enabled(ready, Button::new(name).selected(view == key))
                        .clicked()
                    {
                        self.run(&format!("view:{key}"), &ctx)
                    }
                }
                if ui.button("Open widget").clicked() {
                    self.run("widget", &ctx)
                }
            });
            ui.separator();
            label(ui, "Auto");
            ui.label("Local Auto protects games and creative work, adjusts eligible workers and requests idle naps under memory pressure. Auto runs until stopped or signed out.");
            ui.horizontal_wrapped(|ui| {
                for (s, op) in [
                    ("Start local", "auto:local"),
                    ("Stop Auto", "auto:off"),
                    ("Auto + Codex", "auto:codex"),
                ] {
                    if ui.add_enabled(ready, Button::new(s)).clicked() {
                        if op == "auto:codex" {
                            self.confirm = Some(json!({"op":op}))
                        } else {
                            self.run(op, &ctx)
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let enabled = self.data["history_enabled"] == true;
                let (name, op) = if enabled {
                    ("Stop logging", "history:off")
                } else {
                    ("Enable logging", "history:on")
                };
                if ui.add_enabled(ready, Button::new(name)).clicked() {
                    self.run(op, &ctx)
                }
                if ui.add_enabled(ready, Button::new("Open logs")).clicked() {
                    self.run("open-history", &ctx)
                }
                if self.data["live"]["log_error"] == true {
                    ui.colored_label(ICE, "Could not write the local performance log.");
                } else if self.data["live"]["logging"] == true {
                    ui.label("Local totals every minute. Seven rotating daily files.");
                } else if enabled {
                    ui.label("Logging is ready. Start Local Auto to record.");
                } else {
                    ui.label("Optional local history. No app or tool names.");
                }
            });
            label(ui, "Protect your work");
            ui.label("For Window or Game, switch to your target within five seconds. Manual focus stays active until cleared.");
            ui.horizontal_wrapped(|ui| {
                for (s, op) in [
                    ("Manual", "focus:manual"),
                    ("Window", "focus:window"),
                    ("Game", "focus:game"),
                    ("Clear", "focus:off"),
                ] {
                    if ui.add_enabled(ready, Button::new(s)).clicked() {
                        self.run(op, &ctx)
                    }
                }
            });
            if self.data["live"].is_object() {
                let live = &self.data["live"];
                ui.label(format!(
                    "Foreground category   {}     ·     Priority adjustments   {}",
                    live["category"].as_str().unwrap_or("other"),
                    live["adjusted"]
                ));
                if live["frames"].is_object() {
                    ui.label(format!(
                        "{} FPS   ·   p99 {} ms",
                        live["frames"]["fps"], live["frames"]["p99"]
                    ));
                }
            }
            ui.separator();
            label(ui, "Job queue");
            ui.label("Only use trusted JSON plans. Commands run with your permissions and may change files or access the network.");
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(ready, Button::new("Review plan")).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file()
                    {
                        self.plan = V::Null;
                        if file.metadata().is_ok_and(|m| m.len() < 262144) {
                            if let Ok(src) = std::fs::read_to_string(file) {
                                self.run(&format!("review:{src}"), &ctx)
                            }
                        } else {
                            self.message = "Choose a plan under 256 KiB.".into()
                        }
                    }
                }
                if self.data["queue"]["active"] == true && ui.button("Stop queue").clicked() {
                    self.run("queue-stop", &ctx)
                }
                ui.label(self.data["queue"]["text"].as_str().unwrap_or(""));
            });
            if self.plan.is_object() {
                ui.monospace(serde_json::to_string_pretty(&self.plan["jobs"]).unwrap());
                if ui
                    .add_enabled(ready, Button::new("Run reviewed jobs"))
                    .clicked()
                {
                    self.run(
                        &format!("run:{}", self.plan["token"].as_str().unwrap()),
                        &ctx,
                    )
                }
            }
        } else {
            heading(ui, "On this PC");
            ui.label("Process names stay local. Inspect a folder to count entries without reading file contents.");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(ready, Button::new("Read resources"))
                    .clicked()
                {
                    self.run("inspect", &ctx)
                }
                if ui
                    .add_enabled(ready, Button::new("Inspect folder"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.run(&format!("audit:{}", path.display()), &ctx)
                    }
                }
                if ui
                    .add_enabled(ready, Button::new("/sleepyram"))
                    .on_hover_text("Prepare a resource check for your agent. Nothing is sent.")
                    .clicked()
                {
                    self.answer = V::Null;
                    self.run("advisor", &ctx);
                }
                if ui.add_enabled(ready, Button::new("Free VRAM")).clicked() {
                    self.confirm = Some(json!({"op":"unload"}));
                }
                if ui.add_enabled(ready, Button::new("Compare jobs")).clicked() {
                    self.run("compare", &ctx)
                }
            });
            if self.answer.is_object() {
                if let Some(rows) = self.answer["pairs"].as_array() {
                    label(ui, "Six verified vector jobs per batch");
                    for (i, r) in rows.iter().enumerate() {
                        ui.label(format!(
                            "Pair {}     Parallel {:.3} s     Bounded {:.3} s",
                            i + 1,
                            r["parallel"]["seconds"].as_f64().unwrap(),
                            r["bounded"]["seconds"].as_f64().unwrap()
                        ));
                    }
                } else if let Some(prompt) = self.answer["prompt"].as_str() {
                    label(ui, "Ask your agent");
                    ui.label("Choose /sleepyram in a connected agent for a fresh check, or copy this snapshot into any chat. Nothing is sent automatically.");
                    if ui.button("Copy for agent").clicked() {
                        ctx.copy_text(prompt.to_owned());
                        self.message = "Copied. Paste the request into your agent.".into();
                    }
                    ui.add(e::Label::new(prompt).wrap().selectable(true));
                } else {
                    ui.label(format!(
                        "Unload requests   {}     Free before   {}     After   {}",
                        self.answer["asked"],
                        memory_label(&self.answer["free_before_mib"]),
                        memory_label(&self.answer["free_after_mib"])
                    ));
                }
            }
            ui.separator();
            if self.metrics.is_object() {
                let m = &self.metrics["metrics"];
                label(
                    ui,
                    &format!(
                        "CPU {}%     RAM {} free     {} leases",
                        m["cpu"],
                        memory_label(&m["free"]),
                        m["leases"]
                    ),
                );
                let rates = &self.metrics["io"];
                let rate = |k: &str| {
                    rates[k]
                        .as_f64()
                        .map(|v| format!("{:.1}", mb(v)))
                        .unwrap_or_else(|| "—".into())
                };
                ui.label(format!(
                    "Disk read {} MB/s   ·   Write {} MB/s   ·   Network {} MB/s",
                    rate("read"),
                    rate("write"),
                    rate("network")
                ));
                let g = &m["gpu"];
                if g.is_object() {
                    ui.label(format!(
                        "GPU {}%   ·   VRAM {} free   ·   {} °C",
                        g["busy"],
                        memory_label(&g["free"]),
                        g["temp"]
                    ));
                }
                ui.label(
                    "Pin a trusted worker until it exits or you clear focus. Auto must be running.",
                );
                for row in self.metrics["processes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ready, Button::new("Pin")).clicked() {
                            self.run(&format!("focus:{}", row[1]), &ctx)
                        }
                        ui.label(format!(
                            "{}     {}     PID {}",
                            memory_label(&row[0]),
                            row[2].as_str().unwrap_or(""),
                            row[1]
                        ));
                    });
                }
            } else {
                ui.colored_label(
                    DIM,
                    "Choose Read resources to see CPU, RAM, GPU and local processes.",
                );
            }
        }
    }
    fn confirmation(&mut self, ctx: &Context) {
        if let Some(v) = self.confirm.clone() {
            let op = v["op"].as_str().unwrap_or("");
            let msg=match op{
 "unload"=>"Request model unload from Ollama and ComfyUI on this PC? This may interrupt local work.".to_string(),
 "auto:codex"=>"Automatic advice during sustained pressure uses the signed-in Codex CLI. It sends CPU, RAM, GPU and job estimates. Usage limits apply. No process names or file paths are included.".to_string(),
 _=>format!("{} {} in {}? Close the agent first. SleepyRAM backs up local settings before writing. Restart the agent after the change.",if v["mode"]=="managed"{"Restore the direct launch for"}else{"Connect"},v["server"].as_str().unwrap_or(""),v["agent"].as_str().unwrap_or(""))
 };
            e::Modal::new(Id::unique("Confirm")).show(ctx, |ui| {
                ui.set_width(405.);
                ui.heading("Review change");
                ui.label(msg);
                let mut choice = v["choice"].as_str().unwrap_or("").to_owned();
                let pick = v["mode"] == "direct" && op.is_empty();
                if pick {
                    ui.add_space(10.);
                    ui.strong("Can this tool restart without losing work?");
                    for (id, name, detail) in [
                        (
                            "automatic",
                            "Automatic",
                            "Sleep only if the tool declares it can restart safely.",
                        ),
                        (
                            "reviewed",
                            "On demand",
                            "I checked that restarting this tool is safe.",
                        ),
                        (
                            "connected",
                            "Keep connected",
                            "Keep this session open until the client disconnects.",
                        ),
                    ] {
                        ui.radio_value(&mut choice, id.to_owned(), name);
                        ui.label(detail);
                    }
                    ui.label("Unsure? Cancel to leave the tool unchanged.");
                    if let Some(dialog) = self.confirm.as_mut() {
                        dialog["choice"] = json!(choice);
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm = None
                    }
                    if ui
                        .add_enabled(!pick || !choice.is_empty(), Button::new("Confirm"))
                        .clicked()
                    {
                        self.confirm = None;
                        if op.is_empty() {
                            self.run(
                                &format!(
                                    "change:{}:{}:{choice}",
                                    v["token"].as_str().unwrap_or(""),
                                    self.delay
                                ),
                                ctx,
                            )
                        } else {
                            self.run(op, ctx)
                        }
                    }
                });
            });
        }
    }
    fn paint(&mut self, root: &mut Ui) {
        self.poll();
        CentralPanel::default()
            .frame(e::Frame::NONE.fill(INK))
            .show(root, |ui| {
                let w = ui.max_rect().width();
                let h = ui.max_rect().height();
                let p = ui.painter().clone();
                if self.widget {
                    self.activity(ui, w, h);
                    return;
                }
                p.rect_filled(rect(0., 0., w, 63.), 0., NAV);
                p.image(
                    self.icon.id(),
                    rect(18., 12., 39., 39.),
                    rect(0., 0., 1., 1.),
                    Color32::WHITE,
                );
                title(&p, 63., 18., 22., PAPER, "Sleepy");
                let a = p.layout_no_wrap("Sleepy".into(), bold(22.), PAPER).size().x;
                title(&p, 63. + a, 18., 22., MINT, "RAM");
                let narrow = w < 955.;
                let mut x = if narrow { 198. } else { w * 0.235 };
                for (i, s) in [
                    "Activity",
                    "Connect tools",
                    "Test results",
                    "Controls",
                    "This PC",
                ]
                .iter()
                .enumerate()
                {
                    let width = p.layout_no_wrap((*s).into(), bold(16.), PAPER).size().x
                        + if narrow { 20. } else { 30. };
                    if btn(
                        ui,
                        x,
                        11.,
                        width,
                        41.,
                        s,
                        if self.tab == i { 0 } else { 3 },
                        true,
                    ) {
                        self.tab = i;
                        self.playing = false;
                        self.message.clear();
                    }
                    if self.tab == i {
                        p.rect_filled(rect(x + 6., 60., width - 12., 3.), 0., MINT);
                    }
                    x += width;
                }
                p.text(
                    pos2(w - 17., 32.),
                    Align2::RIGHT_CENTER,
                    if self.tab == 2 {
                        "Replay"
                    } else if self.demo {
                        "Demo"
                    } else {
                        "Local"
                    },
                    bold(14.),
                    ICE,
                );
                line(&p, 0., 63., w);
                if self.tab == 0 {
                    self.activity(ui, w, h)
                } else {
                    let r = if self.tab == 2 {
                        rect(0., 64., w, h - 64.)
                    } else {
                        rect(w * 0.05, 84., w * 0.90, h - 100.)
                    };
                    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                        ScrollArea::vertical()
                            .id_salt(self.tab)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if self.tab == 2 {
                                    self.replay(ui, w, h - 64.)
                                } else {
                                    self.page(ui)
                                }
                            });
                    });
                }
                if !self.message.is_empty() {
                    let r = rect(0., h - 39., w, 39.);
                    p.rect_filled(r, 0., NAV);
                    text(&p, 18., h - 30., 15., ICE, &self.message);
                }
            });
        self.confirmation(root.ctx())
    }
}
pub fn launch(args: &[String]) -> crate::runtime::Result<()> {
    let has = |s: &str| args.iter().any(|v| v == s);
    let demo = has("--demo") || has("--self-test");
    let view = if args.is_empty() {
        controls::launch_view()
    } else {
        String::new()
    };
    let widget = has("--widget") || has("widget") || view == "widget";
    let compact = has("--grid") || view == "compact";
    let size = if widget {
        vec2(332., 302.)
    } else if compact {
        vec2(840., 665.)
    } else {
        vec2(1200., 810.)
    };
    if has("--self-test") {
        return offline(args, compact, widget, size);
    }
    let mut vp = ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size(if widget {
            vec2(300., 285.)
        } else {
            vec2(780., 550.)
        })
        .with_title(if widget {
            "SleepyRAM widget"
        } else {
            "SleepyRAM"
        });
    if widget {
        vp = vp.with_always_on_top()
    }
    let im = ::image::load_from_memory(include_bytes!("../ui/assets/sleepyram.ico"))
        .unwrap()
        .into_rgba8();
    vp = vp.with_icon(IconData {
        width: im.width(),
        height: im.height(),
        rgba: im.into_raw(),
    });
    let ctx = Context::default();
    software::run(App::new(&ctx, demo, compact, widget), ctx, vp)
}

// Replay the same egui painter in memory. No OS window or real configuration access.
fn offline(args: &[String], compact: bool, widget: bool, mut size: Vec2) -> Result<()> {
    let ctx = Context::default();
    let mut app = App::new(&ctx, true, compact, widget);
    let value = |k: &str| args.windows(2).find(|a| a[0] == k).map(|a| a[1].as_str());
    if let Some(s) = value("--tab") {
        app.tab = s.parse::<usize>().unwrap_or(0).min(4)
    }
    if args.iter().any(|a| a == "--small") {
        size = if widget {
            vec2(300., 285.)
        } else {
            vec2(780., 550.)
        }
    }
    app.elapsed = 5.23;
    let mut textures = std::collections::HashMap::new();
    for frame in 0..3 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(frame as f64 * 0.02),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ctx| app.paint(ctx));
        software::upload(&mut textures, &mut out.textures_delta)?;
        if frame == 2 {
            let shapes = ctx.tessellate(out.shapes, 1.);
            if shapes.is_empty()
                || app.data["rows"].as_array().unwrap().len() != 8
                || app.data["health"] != "Stale heartbeat"
            {
                return Err("Invalid fixture".into());
            }
            if let Some(path) = value("--png") {
                let target = std::path::Path::new(path);
                if target.exists() || !target.extension().is_some_and(|s| s == "png") {
                    return Err("Use a new PNG filename".into());
                }
                software::raster(&textures, shapes, size, 1.)
                    .save(target)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn click(app: &mut App, ctx: &Context, x: f32, y: f32) -> Vec<OutputCommand> {
        let mut commands = Vec::new();
        let pos = pos2(x, y);
        for state in [None, Some(true), Some(false)] {
            let mut input = RawInput {
                screen_rect: Some(rect(0., 0., 840., 665.)),
                ..Default::default()
            };
            input.events.push(e::Event::PointerMoved(pos));
            if let Some(pressed) = state {
                input.events.push(e::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
            }
            commands.extend(
                ctx.run_ui(input, |ctx| app.paint(ctx))
                    .platform_output
                    .commands,
            );
        }
        commands
    }
    #[test]
    fn advice_requires_a_separate_copy_click() {
        // No OS clipboard or live controller in this headless context.
        let ctx = Context::default();
        let mut app = App::new(&ctx, true, false, false);
        app.tab = 4;
        app.demo = false;
        let button = |app: &mut App, label: &str| {
            let input = RawInput {
                screen_rect: Some(rect(0., 0., 840., 665.)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ctx| app.paint(ctx));
            assert!(!out
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(_))));
            out.shapes
                .iter()
                .find_map(|item| match &item.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect(label)
        };
        let pos = button(&mut app, "/sleepyram");
        let actions = click(&mut app, &ctx, pos.x, pos.y);
        assert!(!actions
            .iter()
            .any(|c| matches!(c, OutputCommand::CopyText(_))));
        let start = Instant::now();
        while app.busy && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(20));
            app.poll();
        }
        let expected = app.answer["prompt"].as_str().unwrap().to_owned();
        let pos = button(&mut app, "Copy for agent");
        let commands = click(&mut app, &ctx, pos.x, pos.y);
        assert!(commands
            .iter()
            .any(|c| matches!(c, OutputCommand::CopyText(text) if text == &expected)));
    }
    #[test]
    fn decimal_memory_labels_do_not_relabel_binary_units() {
        assert_eq!(format!("{:.1}", mb(9.7)), "10.2");
        assert_eq!(format!("{:.1}", mb(9.8)), "10.3");
        assert_eq!(format!("{:.1}", gb(12.4)), "13.3");
        assert_eq!(memory_label(&json!(4077.02)), "4275 MB");
        assert_eq!(memory_label(&json!(247.26)), "259 MB");
        assert_eq!(memory_label(&json!(0)), "0 MB");
        assert_eq!(memory_label(&V::Null), "—");
    }
    #[test]
    fn activity_never_uses_server_text_as_a_reason() {
        let row =
            json!({"state":"awake", "connected":true,"awake_reason":"fake://private-fixture"});
        assert_eq!(activity_reason(&row, false).0, "Connected");
        let row = json!({"state":"awake", "connected":true,"awake_reason":"page","page_left":455});
        assert_eq!(activity_reason(&row, true).1, "8 min left");
        let ctx = Context::default();
        setup(&ctx);
        let _ = ctx.run_pass(RawInput::default(), |ctx| {
            for (compact, width) in [(true, 780.0f32), (false, 1080.0f32)] {
                for code in [
                    "request",
                    "starting",
                    "connection",
                    "checking",
                    "review",
                    "kept",
                    "protected",
                    "subscription",
                    "connected",
                    "page",
                    "idle",
                ] {
                    let row = json!({"state":"awake","awake_reason":code,"page_left":86400});
                    let (reason, detail) = activity_reason(&row, compact);
                    let p = ctx.debug_painter();
                    let available = width * 0.92 * (0.735 - 0.57) - 6.;
                    let title = p.layout_no_wrap(
                        reason.clone(),
                        bold(if compact { 14. } else { 16. }),
                        MINT,
                    );
                    let note = p.layout_no_wrap(detail, FontId::proportional(13.), DIM);
                    assert!(
                        title.size().x < available && note.size().x < available,
                        "{reason} at {width}"
                    );
                }
            }
        });
    }
    #[test]
    fn dashboard_labels_and_navigation_fit() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, true, false, false);
        app.metrics = json!({
            "metrics":{"cpu":28, "free":1024, "leases":0, "gpu":{"busy":2, "free":4096, "temp":38}},
            "io":{"read":9.7,"write":9.8,"network":0.0},
            "processes":[[1024, 1, "sample"]]
        });
        for (w, h) in [(780., 550.), (840., 665.), (955., 665.), (1200., 810.)] {
            for tab in 0..=4 {
                app.tab = tab;
                let out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(rect(0., 0., w, h)),
                        ..Default::default()
                    },
                    |ctx| app.paint(ctx),
                );
                let mut tabs = Vec::new();
                let mut labels = Vec::new();
                for shape in &out.shapes {
                    if let Shape::Text(text) = &shape.shape {
                        let caption = text.galley.text();
                        assert!(
                            !caption.contains("MiB") && !caption.contains("GiB"),
                            "{caption}"
                        );
                        labels.push(caption);
                        if matches!(
                            caption,
                            "Activity"
                                | "Connect tools"
                                | "Test results"
                                | "Controls"
                                | "This PC"
                                | "Demo"
                                | "Replay"
                        ) && text.pos.y < 60.
                        {
                            tabs.push(text.visual_bounding_rect());
                        }
                    }
                }
                assert_eq!(tabs.len(), 6, "width {w}, tab {tab}");
                assert!(tabs.windows(2).all(|pair| pair[0].right() < pair[1].left()));
                assert!(tabs.last().unwrap().right() < w);
                if tab == 4 {
                    assert!(labels.iter().any(|s| s.contains("1074 MB free")));
                    assert!(labels.iter().any(|s| s.contains("10.2 MB/s")));
                }
            }
        }
    }
    #[test]
    fn navigation() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, true, true, false);
        click(&mut app, &ctx, 144., 178.);
        assert!(!app.compact);
        assert_eq!(app.choice, 2);
        click(&mut app, &ctx, 449., 30.);
        assert_eq!(app.tab, 2);
        click(&mut app, &ctx, 103., 427.);
        assert!(app.playing);
        click(&mut app, &ctx, 538., 30.);
        assert_eq!(app.tab, 3);
        assert!(!app.playing);
        click(&mut app, &ctx, 330., 30.);
        assert_eq!(app.tab, 1);
        click(&mut app, &ctx, 234., 30.);
        assert_eq!(app.tab, 0);
        click(&mut app, &ctx, 650., 84.);
        assert!(app.compact);
    }
    #[test]
    fn widget_pin() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, true, false, true);
        click(&mut app, &ctx, 807., 22.);
        assert!(!app.pinned);
    }
}
