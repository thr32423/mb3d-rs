//! The Navigator's camera under a stream of input, with the whole program,
//! without windows on the screen (its own test process, as
//! navigator_hold.rs): the picture keeps coming while keys and mouse moves
//! arrive faster than it can be calculated, a held key's steps wait for
//! their pictures, and the first move does not jump to the automatic zoom.
//! (PatCook1's report, discussions 61 to 63, 2026-12.)

#![cfg(feature = "gui")]

use mb3d::vcl::Ev;
use std::time::{Duration, Instant};

const F: &str = "FNavigator";

fn pictures(app: &mb3d::app::Mb3d) -> u64 {
    app.navi.eng.0.out.lock().unwrap().ver
}

fn key(ui: &mut mb3d::vcl::Ui, app: &mut mb3d::app::Mb3d, key: u16, shift: u8, repeat: bool) {
    ui.repeating = repeat;
    ui.post(F, "", "FormKeyDown", Ev::KeyDown { key, shift });
    app.process(ui);
    ui.repeating = false;
}

fn rest(app: &mb3d::app::Mb3d) {
    let t = Instant::now();
    while app.navi.eng.running() {
        assert!(t.elapsed().as_secs() < 600, "the picture at rest does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_camera_answers_a_stream_of_input() {
    let (mut ui, mut app) = mb3d::app::build(&[]).unwrap().unwrap();
    ui.show(F);
    app.process(&mut ui);
    if ui.checked(F, "MainLookCBx") {
        ui.click(F, "MainLookCBx");
        app.process(&mut ui);
    }
    rest(&app);

    // ---- the first move: no jump to the automatic zoom.  The view taken
    // from the main window has the main window's zoom; the automatic zoom
    // (from the distance to the surface) starts from it and comes to its
    // own over the next moves.  (Shift: fine steps, the distance to the
    // surface hardly changes.)
    let (z0, m0) = (app.navi.scene.zoom, app.navi.zoom_mul);
    assert!(m0 > 0.0 && m0.is_finite());
    key(&mut ui, &mut app, 87, mb3d::vcl::form::SS_SHIFT, false);
    let z1 = app.navi.scene.zoom;
    let (jump, whole) = ((z1 / z0).ln().abs(), m0.ln().abs());
    assert!(jump <= whole * 0.3 + 0.05, "the first move changed the zoom by a factor of {:.3} (the automatic zoom is {:.3} away)", z1 / z0, 1.0 / m0);
    for _ in 0..60 {
        key(&mut ui, &mut app, 87, mb3d::vcl::form::SS_SHIFT, false);
    }
    assert_eq!(app.navi.zoom_mul, 1.0, "after many moves the zoom is the automatic one");
    // (fixed zoom switched off again: the same)
    // (F6 switches "Fixed zoom")
    key(&mut ui, &mut app, 117, 0, false);
    assert!(ui.checked(F, "CheckBox1"));
    app.navi.scene.zoom *= 3.0;
    key(&mut ui, &mut app, 117, 0, false);
    assert!(!ui.checked(F, "CheckBox1"));
    assert!((app.navi.zoom_mul - 3.0).abs() < 0.3, "the zoom goes on from where fixed zoom left it: {}", app.navi.zoom_mul);
    let z0 = app.navi.scene.zoom;
    key(&mut ui, &mut app, 87, mb3d::vcl::form::SS_SHIFT, false);
    assert!(app.navi.scene.zoom / z0 > 0.7, "no jump when fixed zoom goes off: {}", app.navi.scene.zoom / z0);
    rest(&app);

    // ---- keys pressed and mouse moves faster than a picture takes: the
    // pictures keep coming.  (Every input started the picture again, so
    // none was finished until the input paused.)
    for mouse in [false, true] {
        let p0 = pictures(&app);
        let t = Instant::now();
        let mut sent = 0;
        while pictures(&app) < p0 + 4 {
            assert!(t.elapsed().as_secs() < 300, "{sent} inputs and no pictures (mouse: {mouse})");
            if mouse {
                ui.post(F, F, "@MouseDelta", Ev::MouseDelta { dx: 1.0, dy: 0.5, shift: 0 });
                app.process(&mut ui);
            } else {
                key(&mut ui, &mut app, 76, 0, false);
            }
            sent += 1;
            std::thread::sleep(Duration::from_micros(300));
        }
        // (the input really was faster than the pictures)
        assert!(sent >= 8, "only {sent} inputs for 4 pictures");
        rest(&app);
    }

    // ---- a held key: its repeats wait for the picture of the last step,
    // so the camera is never more than a step ahead of what is shown; a
    // press of its own always steps.
    let view = |app: &mb3d::app::Mb3d| app.navi.scene.vgrads;
    let p0 = pictures(&app);
    let (mut steps, mut unseen, mut ahead) = (0u32, 0u32, 0u32);
    let t = Instant::now();
    while pictures(&app) < p0 + 6 {
        assert!(t.elapsed().as_secs() < 300, "a held key: no pictures");
        // (the picture shows the camera where it is)
        if app.navi.eng.caught_up() {
            unseen = 0;
        }
        let v = view(&app);
        key(&mut ui, &mut app, 76, 0, steps > 0);
        if v != view(&app) {
            steps += 1;
            unseen += 1;
            ahead = ahead.max(unseen);
        }
        std::thread::sleep(Duration::from_micros(300));
    }
    assert!(steps >= 3, "the held key went on stepping: {steps}");
    // (2: a picture may arrive between this test's look and its key)
    assert!(ahead <= 2, "the camera ran {ahead} steps ahead of the picture");
    // a press while the picture is behind
    let v = view(&app);
    key(&mut ui, &mut app, 76, 0, false);
    let v1 = view(&app);
    assert_ne!(v, v1, "a press steps");
    key(&mut ui, &mut app, 76, 0, false);
    assert_ne!(v1, view(&app), "a press right after it steps too");
    key(&mut ui, &mut app, 76, 0, true);
    let v2 = view(&app);
    key(&mut ui, &mut app, 76, 0, true);
    assert_eq!(v2, view(&app), "a repeat before the picture waits");
    app.navi.eng.stop();
}
