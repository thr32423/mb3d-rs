//! The Formula builder window: a formula put together from steps (folds,
//! rotations, scalings …) with sliders, a preview drawn a moment after each
//! change, and the code it makes (`crate::formula_builder`).
//!
//! The preview is calculated on a thread of its own, on the CPU (as
//! MutaGen's previews: a new formula each time, a card shader would be
//! compiled for every change), and cancelled when a newer change comes.

use super::Mb3d;
use crate::formula_builder::{Chain, Kind, Start, Step};
use crate::sync::Locked;
use crate::vcl::bitmap::Bitmap;
use crate::vcl::lang::{tr, trf};
use crate::vcl::{Event, Ui};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const F: &str = "FormulaBuilderFrm";
/// The values of a step the window shows (the most any step has).
const ROWS: usize = 3;
/// The track bars' steps.
const TRACK: f64 = 1000.0;
/// Changes are drawn after this quiet time (a slider being dragged).
const QUIET: Duration = Duration::from_millis(250);

type Picture = Result<(Vec<u8>, usize, usize), String>;

struct Job {
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Picture>>>,
}

pub struct State {
    chain: Chain,
    /// the step shown below the list
    sel: Option<usize>,
    start: Start,
    iterations: i32,
    /// the zoom slider, 0..100 (50: the example's view)
    zoom: i64,
    /// the controls are being filled (their change events do nothing)
    filling: bool,
    /// a change waits to be drawn, since
    changed: Option<Instant>,
    job: Option<Job>,
    first_show: bool,
    open: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            chain: Start::AmazingBox.chain(),
            sel: Some(0),
            start: Start::AmazingBox,
            iterations: 12,
            zoom: 50,
            filling: false,
            changed: None,
            job: None,
            first_show: true,
            open: false,
        }
    }
}

/// Opens the window; with the steps of a formula made by the builder
/// (the formula selected in the Formula window), else as it was left.
pub fn open(app: &mut Mb3d, ui: &mut Ui, formula: Option<&str>) {
    if let Some(name) = formula {
        let text = crate::formulas::custom_path(name).and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned());
        if let Some(chain) = text.as_deref().and_then(Chain::from_m3f_text) {
            app.builder.chain = chain;
            app.builder.sel = if app.builder.chain.steps.is_empty() { None } else { Some(0) };
            app.builder.first_show = false;
            ui.show(F);
            ui.set_text(F, "NameEdit", name);
            fill(app, ui);
            changed(app);
            return;
        }
    }
    ui.show(F);
}

fn kind_items() -> Vec<String> {
    Kind::ALL.iter().map(|k| tr(k.name())).collect()
}

fn step_line(i: usize, s: &Step) -> String {
    let mut t = format!("{}. {}", i + 1, tr(s.kind.name()));
    if s.every > 1 || s.from > 1 {
        t.push_str(&format!("  ({})", trf("@MB:EverySRoundsFromRoundS", &[&s.every, &s.from])));
    }
    if !s.on {
        t.push(' ');
        t.push_str(&tr("@MB:Off2"));
    }
    t
}

/// A value shown in an edit field.
fn value_text(v: f64, whole: bool) -> String {
    if whole {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.3}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
    }
}

/// Everything into the controls.
fn fill(app: &mut Mb3d, ui: &mut Ui) {
    app.builder.filling = true;
    let st = &app.builder;
    let lines: Vec<String> = st.chain.steps.iter().enumerate().map(|(i, s)| step_line(i, s)).collect();
    ui.set_items(F, "ChainList", lines);
    ui.set_item_index(F, "ChainList", st.sel.map_or(-1, |i| i as i32));
    ui.set_text(F, "ItersEdit", &st.iterations.to_string());
    ui.set_position(F, "ItersTrack", st.iterations as i64);
    ui.set_position(F, "ZoomTrack", st.zoom);
    fill_step(app, ui);
    show_code(app, ui);
    app.builder.filling = false;
}

/// The selected step's values into the lower part.
fn fill_step(app: &mut Mb3d, ui: &mut Ui) {
    let was = std::mem::replace(&mut app.builder.filling, true);
    let st = &app.builder;
    let step = st.sel.and_then(|i| st.chain.steps.get(i)).cloned();
    let n = st.chain.steps.len();
    ui.set_enabled(F, "UpBtn", st.sel.is_some_and(|i| i > 0));
    ui.set_enabled(F, "DownBtn", st.sel.is_some_and(|i| i + 1 < n));
    ui.set_enabled(F, "RemoveBtn", step.is_some());
    ui.set_enabled(F, "OnCheck", step.is_some());
    ui.set_checked(F, "OnCheck", step.as_ref().is_some_and(|s| s.on));
    ui.set_caption(F, "StepNameLbl", &step.as_ref().map(|s| tr(s.kind.name())).unwrap_or_default());
    ui.set_caption(F, "StepHelpLbl", &step.as_ref().map(|s| tr(s.kind.help())).unwrap_or_default());
    let params = step.as_ref().map_or(&[][..], |s| s.kind.params());
    for r in 0..ROWS {
        let k = r + 1;
        let vis = r < params.len();
        for c in ["ParLbl", "ParEdit", "ParTrack", "ParPin"] {
            ui.set_visible(F, &format!("{c}{k}"), vis);
        }
        if let (true, Some(s)) = (vis, step.as_ref()) {
            let d = &params[r];
            ui.set_caption(F, &format!("ParLbl{k}"), &tr(d.label));
            ui.set_text(F, &format!("ParEdit{k}"), &value_text(s.values[r], d.whole));
            ui.set_position(F, &format!("ParTrack{k}"), ((s.values[r] - d.min) / (d.max - d.min) * TRACK).round() as i64);
            ui.set_checked(F, &format!("ParPin{k}"), s.pinned[r]);
        }
    }
    for c in ["EveryLbl", "EveryEdit", "FromLbl", "FromEdit"] {
        ui.set_visible(F, c, step.is_some());
    }
    if let Some(s) = &step {
        ui.set_text(F, "EveryEdit", &s.every.to_string());
        ui.set_text(F, "FromEdit", &s.from.to_string());
    }
    app.builder.filling = was;
}

fn show_code(app: &mut Mb3d, ui: &mut Ui) {
    let code = app.builder.chain.code();
    ui.set_text(F, "CodeMemo", &code);
}

/// The chain changed: its list line, the code, and a new preview soon.
fn changed(app: &mut Mb3d) {
    app.builder.changed = Some(Instant::now());
    if let Some(j) = &app.builder.job {
        j.cancel.store(true, Ordering::Relaxed);
    }
}

fn refresh_line(app: &mut Mb3d, ui: &mut Ui) {
    if let Some(i) = app.builder.sel {
        if let Some(s) = app.builder.chain.steps.get(i) {
            let line = step_line(i, s);
            let c = ui.cm(F, "ChainList");
            if let Some(l) = c.items.get_mut(i) {
                *l = line;
            }
        }
    }
    show_code(app, ui);
}

/// The formula's name from the name field: letters, digits and `_`,
/// starting with "JIT" (none: a name of its own).
fn name(ui: &Ui) -> String {
    let n: String = ui.text(F, "NameEdit").trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    // JIT formulas' names start with "JIT" (the JIT editor's rule)
    if n.is_empty() {
        "JIT_MyFormula".into()
    } else if n.starts_with("JIT") {
        n
    } else {
        format!("JIT_{n}")
    }
}

/// The scene the preview is drawn with: the example's view (a box or a
/// bulb), the formula in slot 1, the window's iterations and zoom.
fn preview_scene(app: &Mb3d, ui: &Ui) -> Result<crate::scene::Scene, String> {
    let st = &app.builder;
    let def = crate::m3f::M3f::parse(&name(ui), &st.chain.m3f_text())?;
    let boxy = st.chain.steps.iter().any(|s| s.on && matches!(s.kind, Kind::BoxFold | Kind::SphereFold));
    let mut sc = crate::scene::Scene::preset(if boxy { "Amazing Box" } else { "Integer Power" })?;
    let f = crate::formulas::Formula::Custom(Box::new(crate::custom::CustomFormula::new(Arc::new(def))));
    sc.formulas = vec![crate::scene::FormulaEntry { formula: f, iterations: 1 }];
    sc.iterations = st.iterations;
    // the slider: a quarter to four times the example's zoom
    sc.zoom *= 4f64.powf((st.zoom - 50) as f64 / 50.0);
    sc.width = 320;
    sc.height = 320;
    Ok(sc)
}

fn start_preview(app: &mut Mb3d, ui: &mut Ui) {
    if app.builder.chain.steps.iter().all(|s| !s.on) {
        ui.cm(F, "PreviewImg").picture = Some(Bitmap::new(308, 308, 0xFF00_0000));
        ui.set_caption(F, "StatusLbl", &tr("@MB:AddAStepToSeeA"));
        return;
    }
    let sc = match preview_scene(app, ui) {
        Ok(s) => s,
        Err(e) => {
            ui.set_caption(F, "StatusLbl", &e);
            return;
        }
    };
    ui.set_caption(F, "StatusLbl", &tr("@MB:Drawing"));
    let cancel = Arc::new(AtomicBool::new(false));
    let result = Arc::new(Mutex::new(None));
    app.builder.job = Some(Job { cancel: cancel.clone(), result: result.clone() });
    let threads = crate::render::thread_count(&sc);
    let waker = ui.waker();
    std::thread::spawn(move || {
        let stop = || cancel.load(Ordering::Relaxed);
        let r = crate::mutagen::preview_cancellable(&sc, 308, 308, false, threads, &stop);
        if !stop() {
            *result.locked() = Some(r);
        }
        super::util::wake(&waker);
    });
}

/// The finished preview into the window; a waiting change started.
pub fn idle(app: &mut Mb3d, ui: &mut Ui) {
    if !app.builder.open || !ui.has_form(F) {
        return;
    }
    let done = app.builder.job.as_ref().and_then(|j| j.result.locked().take());
    if let Some(r) = done {
        app.builder.job = None;
        match r {
            Ok((rgb, w, h)) => {
                let mut b = Bitmap::new(w, h, 0xFF00_0000);
                for (k, px) in b.px.iter_mut().enumerate() {
                    let o = k * 3;
                    *px = 0xFF00_0000 | (rgb[o] as u32) << 16 | (rgb[o + 1] as u32) << 8 | rgb[o + 2] as u32;
                }
                ui.cm(F, "PreviewImg").picture = Some(b);
                let n = app.builder.chain.steps.iter().filter(|s| s.on).count();
                ui.set_caption(F, "StatusLbl", &trf("@MB:CompiledSSteps", &[&n]));
            }
            Err(e) => ui.set_caption(F, "StatusLbl", &e),
        }
    }
    let busy = app.builder.job.as_ref().is_some_and(|j| !j.cancel.load(Ordering::Relaxed));
    if let Some(t) = app.builder.changed {
        if t.elapsed() >= QUIET && !busy {
            app.builder.changed = None;
            start_preview(app, ui);
        } else {
            // come back when the quiet time is over
            let waker = ui.waker();
            let left = QUIET.saturating_sub(t.elapsed()) + Duration::from_millis(10);
            std::thread::spawn(move || {
                std::thread::sleep(left);
                super::util::wake(&waker);
            });
        }
    }
}

fn select(app: &mut Mb3d, ui: &mut Ui, i: Option<usize>) {
    app.builder.sel = i;
    ui.set_item_index(F, "ChainList", i.map_or(-1, |i| i as i32));
    fill_step(app, ui);
}

/// Saves the formula into the program's formula folder: (name, path).
fn save(app: &mut Mb3d, ui: &mut Ui) -> Result<(String, std::path::PathBuf), String> {
    let n = name(ui);
    if crate::formulas::Formula::default_for(&n).is_some() {
        return Err(trf("@MB:TheFileM3fAlreadyExistsDo", &[&n]));
    }
    let dir = app.ini.dir(super::ini::DIR_FORMULAS);
    let path = dir.join(format!("{n}.m3f"));
    // a formula of that name that the builder did not make is kept
    if let Ok(old) = std::fs::read(&path) {
        if Chain::from_m3f_text(&String::from_utf8_lossy(&old)).is_none() {
            return Err(trf("@MB:TheFileM3fAlreadyExistsDo", &[&n]));
        }
    }
    let text = app.builder.chain.m3f_text();
    crate::m3f::M3f::parse(&n, &text)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::formulas::forget_custom(&n);
    if ui.has_form(super::formula_form::F) {
        super::formula_form::load_formula_names(app, ui);
    }
    Ok((n, path))
}

pub fn event(app: &mut Mb3d, ui: &mut Ui, e: &Event) {
    let h = e.handler.as_str();
    if app.builder.filling && h != "FormShow" && h != "FormHide" {
        return;
    }
    let k = |ui: &Ui| (ui.tag(F, &e.sender) as usize).clamp(1, ROWS) - 1;
    match h {
        "FormShow" => {
            app.builder.open = true;
            ui.set_items(F, "KindList", kind_items());
            if ui.item_index(F, "KindList") < 0 {
                ui.set_item_index(F, "KindList", 0);
            }
            ui.set_caption(F, "KindHelp", &tr(Kind::ALL[ui.item_index(F, "KindList").max(0) as usize].help()));
            if app.builder.first_show {
                app.builder.first_show = false;
                ui.set_item_index(F, "StartCmb", 0);
            }
            fill(app, ui);
            changed(app);
        }
        "FormHide" => {
            app.builder.open = false;
            if let Some(j) = app.builder.job.take() {
                j.cancel.store(true, Ordering::Relaxed);
            }
            app.builder.changed = None;
        }
        "KindListClick" => {
            let i = ui.item_index(F, "KindList").max(0) as usize;
            ui.set_caption(F, "KindHelp", &tr(Kind::ALL[i.min(Kind::ALL.len() - 1)].help()));
        }
        "AddBtnClick" => {
            let i = ui.item_index(F, "KindList");
            if let Some(&kind) = (i >= 0).then(|| Kind::ALL.get(i as usize)).flatten() {
                // after the selected step, else at the end
                let at = app.builder.sel.map_or(app.builder.chain.steps.len(), |s| s + 1).min(app.builder.chain.steps.len());
                app.builder.chain.steps.insert(at, Step::new(kind));
                app.builder.sel = Some(at);
                fill(app, ui);
                changed(app);
            }
        }
        "StartCmbChange" => {
            let i = ui.item_index(F, "StartCmb").max(0) as usize;
            let s = Start::ALL[i.min(Start::ALL.len() - 1)];
            app.builder.start = s;
            app.builder.chain = s.chain();
            app.builder.sel = if app.builder.chain.steps.is_empty() { None } else { Some(0) };
            app.builder.zoom = 50;
            fill(app, ui);
            changed(app);
        }
        "ChainListClick" => {
            let i = ui.item_index(F, "ChainList");
            select(app, ui, (i >= 0).then_some(i as usize));
        }
        "UpBtnClick" | "DownBtnClick" => {
            if let Some(i) = app.builder.sel {
                let j = if h == "UpBtnClick" { i.checked_sub(1) } else { Some(i + 1).filter(|&j| j < app.builder.chain.steps.len()) };
                if let Some(j) = j {
                    app.builder.chain.steps.swap(i, j);
                    app.builder.sel = Some(j);
                    fill(app, ui);
                    changed(app);
                }
            }
        }
        "RemoveBtnClick" => {
            if let Some(i) = app.builder.sel.filter(|&i| i < app.builder.chain.steps.len()) {
                app.builder.chain.steps.remove(i);
                let n = app.builder.chain.steps.len();
                app.builder.sel = if n == 0 { None } else { Some(i.min(n - 1)) };
                fill(app, ui);
                changed(app);
            }
        }
        "OnCheckClick" => {
            let on = ui.checked(F, "OnCheck");
            if let Some(s) = app.builder.sel.and_then(|i| app.builder.chain.steps.get_mut(i)) {
                s.on = on;
                refresh_line(app, ui);
                changed(app);
            }
        }
        "ParTrackChange" => {
            let r = k(ui);
            let pos = ui.position(F, &e.sender) as f64 / TRACK;
            if let Some(s) = app.builder.sel.and_then(|i| app.builder.chain.steps.get_mut(i)) {
                if let Some(d) = s.kind.params().get(r) {
                    s.set(r, d.min + pos * (d.max - d.min));
                    let t = value_text(s.values[r], d.whole);
                    app.builder.filling = true;
                    ui.set_text(F, &format!("ParEdit{}", r + 1), &t);
                    app.builder.filling = false;
                    refresh_line(app, ui);
                    changed(app);
                }
            }
        }
        "ParEditChange" => {
            let r = k(ui);
            let Some(v) = super::util::parse_float(ui.text(F, &e.sender).trim()) else { return };
            if let Some(s) = app.builder.sel.and_then(|i| app.builder.chain.steps.get_mut(i)) {
                if let Some(d) = s.kind.params().get(r) {
                    s.set(r, v);
                    let p = ((s.values[r] - d.min) / (d.max - d.min) * TRACK).round() as i64;
                    app.builder.filling = true;
                    ui.set_position(F, &format!("ParTrack{}", r + 1), p);
                    app.builder.filling = false;
                    refresh_line(app, ui);
                    changed(app);
                }
            }
        }
        "ParPinClick" => {
            let r = k(ui);
            let on = ui.checked(F, &e.sender);
            if let Some(s) = app.builder.sel.and_then(|i| app.builder.chain.steps.get_mut(i)) {
                if r < s.pinned.len() {
                    s.pinned[r] = on;
                    show_code(app, ui);
                }
            }
        }
        "TimingChange" => {
            let every = ui.text(F, "EveryEdit").trim().parse::<u32>().ok();
            let from = ui.text(F, "FromEdit").trim().parse::<u32>().ok();
            if let Some(s) = app.builder.sel.and_then(|i| app.builder.chain.steps.get_mut(i)) {
                if let Some(v) = every {
                    s.every = v.clamp(1, 99);
                }
                if let Some(v) = from {
                    s.from = v.clamp(1, 999);
                }
                refresh_line(app, ui);
                changed(app);
            }
        }
        "ZoomTrackChange" => {
            app.builder.zoom = ui.position(F, "ZoomTrack").clamp(0, 100);
            changed(app);
        }
        "ItersTrackChange" => {
            app.builder.iterations = ui.position(F, "ItersTrack").clamp(2, 60) as i32;
            app.builder.filling = true;
            ui.set_text(F, "ItersEdit", &app.builder.iterations.to_string());
            app.builder.filling = false;
            changed(app);
        }
        "ItersEditChange" => {
            if let Ok(v) = ui.text(F, "ItersEdit").trim().parse::<i32>() {
                app.builder.iterations = v.clamp(1, 250);
                app.builder.filling = true;
                ui.set_position(F, "ItersTrack", app.builder.iterations.clamp(2, 60) as i64);
                app.builder.filling = false;
                changed(app);
            }
        }
        "NameEditChange" => {}
        "SaveBtnClick" => match save(app, ui) {
            Ok((n, p)) => app.notify(ui, &trf("@MB:TheFormulaSWasSavedIn", &[&n, &p.display()])),
            Err(e) => ui.show_message(&e),
        },
        "UseBtnClick" => match save(app, ui) {
            Ok((n, _)) => match crate::formulas::lookup(&n) {
                Ok(f) => {
                    // into slot 1 of the main window's parameters, with the
                    // window's iterations
                    app.make_scene(ui);
                    let entry = crate::scene::FormulaEntry { formula: f, iterations: 1 };
                    if app.scene.formulas.is_empty() {
                        app.scene.formulas.push(entry);
                    } else {
                        app.scene.formulas[0] = entry;
                    }
                    app.scene.iterations = app.builder.iterations;
                    // the preview's view (the main window's camera may be
                    // inside the new formula's object)
                    if ui.checked(F, "ViewCheck") {
                        if let Ok(p) = preview_scene(app, ui) {
                            let sc = &mut app.scene;
                            (sc.mid, sc.z_start, sc.z_end, sc.zoom, sc.vgrads, sc.fov_y) = (p.mid, p.z_start, p.z_end, p.zoom, p.vgrads, p.fov_y);
                            sc.lighting.color_start = p.lighting.color_start;
                            sc.lighting.color_end = p.lighting.color_end;
                        }
                    }
                    // the bailout of the formulas in use (calc_rstop, as
                    // choosing a formula in the Formula window)
                    app.scene.rstop = None;
                    app.scene.rstop = Some(app.scene.effective_rstop().max(2.0));
                    app.scene_to_forms(ui);
                    app.message(ui, &tr("@MB:ParametersLoadedPressCalculate3DTo"));
                }
                Err(e) => ui.show_message(&e),
            },
            Err(e) => ui.show_message(&e),
        },
        "CodeBtnClick" => {
            let n = name(ui);
            let text = app.builder.chain.m3f_text();
            super::jit_form::open_text(app, ui, &n, &text);
        }
        _ => {}
    }
}
