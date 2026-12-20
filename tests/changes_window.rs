//! The "What changed" window with the whole program, without windows on
//! the screen (its own test process, as tests/mutagen_window.rs).

#![cfg(feature = "gui")]

use mb3d::vcl::{App, Ev};

const F: &str = "ChangesFrm";
const MAIN: &str = "Mand3DForm";

fn settle(app: &mut mb3d::app::Mb3d, ui: &mut mb3d::vcl::Ui) {
    for _ in 0..2400 {
        App::idle(app, ui);
        app.process(ui);
        if !app.eng.running() && !app.main.calculating {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    // (the list is made again at most every 400 ms)
    std::thread::sleep(std::time::Duration::from_millis(450));
    App::idle(app, ui);
    app.process(ui);
}

fn lines(ui: &mut mb3d::vcl::Ui) -> Vec<String> {
    ui.c(F, "ChangeList").items.clone()
}

#[test]
fn the_changes_since_the_file_was_opened_are_listed_and_taken_back() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/quaternion_julia.m3s").to_string();
    let (mut ui, mut app) = mb3d::app::build(&[file]).unwrap().unwrap();
    let (ui, app) = (&mut ui, &mut app);
    settle(app, ui);
    ui.post(MAIN, "ChangesBtn", "ChangesBtnClick", Ev::Click);
    settle(app, ui);
    assert!(ui.showing(F));
    // nothing changed yet: one line saying so, nothing to undo
    assert_eq!(lines(ui).len(), 1, "{:?}", lines(ui));
    assert!(!ui.enabled(F, "UndoAllBtn") && !ui.enabled(F, "UndoBtn"));
    assert!(ui.caption(F, "SinceLabel").contains("quaternion_julia.m3s"), "{}", ui.caption(F, "SinceLabel"));
    // two fields changed in the windows (as typed there)
    let before = mb3d::app::scene_log::forms_scene(app, ui);
    let after = before.clone().apply("de_stop = 2.5\nraystep = 0.3").unwrap();
    mb3d::app::remote::fields_only(app, ui, &before, &after);
    settle(app, ui);
    let l = lines(ui);
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l.iter().any(|t| t.starts_with("de_stop = 2.5 (was ")) && l.iter().any(|t| t.starts_with("raystep = 0.3 (was ")), "{l:?}");
    // a calculation does not make them the new start
    ui.click(MAIN, "Button2");
    settle(app, ui);
    assert_eq!(lines(ui), l);
    // one taken back alone: its field has the file's value again
    let at = l.iter().position(|t| t.starts_with("de_stop")).unwrap() as i32;
    ui.set_item_index(F, "ChangeList", at);
    ui.post(F, "ChangeList", "ChangeListClick", Ev::Click);
    app.process(ui);
    assert!(ui.enabled(F, "UndoBtn"));
    ui.click(F, "UndoBtn");
    settle(app, ui);
    let l = lines(ui);
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].starts_with("raystep = 0.3"), "{l:?}");
    assert_eq!(mb3d::app::scene_log::forms_scene(app, ui).de_stop, before.de_stop);
    // "Compare from now": the list is empty, a later change is listed
    ui.click(F, "NowBtn");
    settle(app, ui);
    assert!(!ui.enabled(F, "UndoAllBtn"));
    let now = mb3d::app::scene_log::forms_scene(app, ui);
    mb3d::app::remote::fields_only(app, ui, &now, &now.clone().apply("de_stop = 3").unwrap());
    settle(app, ui);
    assert!(lines(ui)[0].starts_with("de_stop = 3 (was "), "{:?}", lines(ui));
    // all taken back
    ui.click(F, "UndoAllBtn");
    settle(app, ui);
    assert!(!ui.enabled(F, "UndoAllBtn"), "{:?}", lines(ui));
    assert_eq!(mb3d::app::scene_log::forms_scene(app, ui).de_stop, now.de_stop);
}
