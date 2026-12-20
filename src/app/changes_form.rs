//! The "What changed" window (`ChangesFrm`, this program's own, the
//! Internal tab): the settings of all the windows that differ from the
//! parameters as they were opened (or from the program's start, or from a
//! press of "Compare from now"), in the keys of the scene text
//! ([`crate::scene_diff`]), and each line taken back alone: its value as
//! it was goes into the windows' fields, as if typed there (lights and
//! colours repaint at once, the rest waits for Calculate 3D).  The idea of
//! such a list is Mandelcloud's (its Cockpit).

use super::scene_log::Since;
use super::{Mb3d, Ui};
use crate::scene_diff::Change;
use crate::vcl::lang::{tr, trf};
use crate::vcl::Event;
use std::time::{Duration, Instant};

const F: &str = "ChangesFrm";
/// The list is made again at most so often while the window shows.
const RELOAD: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct State {
    /// the listed changes
    list: Vec<Change>,
    loaded: Option<Instant>,
}

pub fn open(app: &mut Mb3d, ui: &mut Ui) {
    reload(app, ui);
    ui.show(F);
}

/// The list from the windows' fields as they are now.
fn reload(app: &mut Mb3d, ui: &mut Ui) {
    if !ui.has_form(F) {
        return;
    }
    app.changes.loaded = Some(Instant::now());
    let now = super::scene_log::forms_scene(app, ui);
    let list = match super::scene_log::opened_scene(app) {
        Some(b) => crate::scene_diff::change_list(b, &now),
        None => Vec::new(),
    };
    let since = match super::scene_log::since(app) {
        Since::Start => tr("@MB:ChangedSinceTheProgramStarted"),
        Since::File(name) => trf("@MB:ChangedSinceWasOpened", &[name]),
        Since::Now => tr("@MB:ChangedSince"),
    };
    ui.set_caption(F, "SinceLabel", &since);
    if list != app.changes.list || ui.c(F, "ChangeList").items.is_empty() {
        // (the line selected stays selected when it is still there)
        let sel = selected(app, ui).map(|c| c.text.clone());
        let items: Vec<String> = if list.is_empty() { vec![tr("@MB:NothingChanged")] } else { list.iter().map(|c| c.text.clone()).collect() };
        ui.set_items(F, "ChangeList", items);
        let at = sel.and_then(|t| list.iter().position(|c| c.text == t));
        ui.set_item_index(F, "ChangeList", at.map_or(-1, |i| i as i32));
        app.changes.list = list;
    }
    enable(app, ui);
}

fn selected<'a>(app: &'a Mb3d, ui: &Ui) -> Option<&'a Change> {
    let i = ui.item_index(F, "ChangeList");
    if i < 0 { None } else { app.changes.list.get(i as usize) }
}

/// The buttons, and the note under the list for a line that does not
/// stand alone.
fn enable(app: &mut Mb3d, ui: &mut Ui) {
    let sel = selected(app, ui).map(|c| c.undo.is_some());
    ui.set_enabled(F, "UndoBtn", sel == Some(true));
    ui.set_enabled(F, "UndoAllBtn", !app.changes.list.is_empty());
    ui.set_enabled(F, "NowBtn", !app.changes.list.is_empty());
    ui.set_caption(F, "NoteLabel", &if sel == Some(false) { tr("@MB:ThisLineCannotBeTakenBack") } else { String::new() });
}

/// The fields of the windows from `after` (they give `before` now), as
/// the user's own change.
fn put(app: &mut Mb3d, ui: &mut Ui, before: &crate::scene::Scene, after: &crate::scene::Scene) {
    super::remote::fields_only(app, ui, before, after);
    super::scene_log::touched(app);
    reload(app, ui);
}

fn undo_one(app: &mut Mb3d, ui: &mut Ui) {
    let Some(lines) = selected(app, ui).and_then(|c| c.undo.clone()) else { return };
    let before = super::scene_log::forms_scene(app, ui);
    match before.clone().apply(&lines) {
        Ok(after) => put(app, ui, &before, &after),
        Err(e) => app.notify(ui, &e),
    }
}

fn undo_all(app: &mut Mb3d, ui: &mut Ui) {
    let Some(after) = super::scene_log::opened_scene(app).cloned() else { return };
    let before = super::scene_log::forms_scene(app, ui);
    put(app, ui, &before, &after);
}

pub fn event(app: &mut Mb3d, ui: &mut Ui, e: &Event) {
    match e.handler.as_str() {
        "FormShow" => reload(app, ui),
        "ChangeListClick" => enable(app, ui),
        "UndoBtnClick" => undo_one(app, ui),
        "UndoAllBtnClick" => undo_all(app, ui),
        "NowBtnClick" => {
            super::scene_log::compare_from_now(app, ui);
            reload(app, ui);
        }
        "CloseBtnClick" => ui.hide(F),
        _ => {}
    }
}

/// The idle work: the list follows the windows while it shows.
pub fn idle(app: &mut Mb3d, ui: &mut Ui) {
    if ui.has_form(F) && ui.showing(F) && app.changes.loaded.is_none_or(|t| t.elapsed() >= RELOAD) {
        reload(app, ui);
    }
}
