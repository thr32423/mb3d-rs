//! A navigation key held down in the Navigator, as a keyboard repeats it,
//! and a mouse look: how many of the steps get a picture, how long the
//! picture stands still at most, and how far the camera runs ahead of it.
//! `cargo run --release --example navhold -- FILE.m3p [REPEAT_MS] [SECONDS]`
//! (without a display)
use mb3d::vcl::Ev;
use std::time::{Duration, Instant};

const NAV: &str = "FNavigator";

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a parameter file");
    let every = Duration::from_millis(args.next().and_then(|a| a.parse().ok()).unwrap_or(33));
    let secs: f64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(3.0);
    let (mut ui, mut app) = mb3d::app::build(&[file]).unwrap().unwrap();
    for _ in 0..5 {
        app.process(&mut ui);
        std::thread::sleep(Duration::from_millis(50));
        mb3d::vcl::App::idle(&mut app, &mut ui);
    }
    app.eng.stop();
    ui.show(NAV);
    app.process(&mut ui);
    if ui.checked(NAV, "MainLookCBx") {
        ui.click(NAV, "MainLookCBx");
        app.process(&mut ui);
    }
    while app.navi.eng.running() {
        std::thread::sleep(Duration::from_millis(10));
    }
    mb3d::vcl::App::idle(&mut app, &mut ui);
    // 0: a mouse look (its moves as the mouse sends them), else a held key
    for (name, key, every) in [("walk (W)", 87u16, every), ("look (L)", 76, every), ("mouse look, 125 a second", 0, Duration::from_millis(8)), ("mouse look, 1000 a second", 0, Duration::from_millis(1))] {
        let ver0 = app.navi.eng.0.out.lock().unwrap().ver;
        let t0 = Instant::now();
        let (mut sent, mut taken, mut handler, mut pictures, mut last_ver) = (0u32, 0u32, Duration::ZERO, Vec::new(), ver0);
        let mut next = t0;
        // the steps the pictures have not shown yet, at their worst
        let (mut ahead, mut unseen) = (0u32, 0u32);
        // from a step to the first picture that shows it
        let (mut waiting, mut late): (Option<Instant>, Vec<f64>) = (None, Vec::new());
        while t0.elapsed().as_secs_f64() < secs {
            if Instant::now() >= next {
                next += every;
                let t = Instant::now();
                let before = (app.navi.scene.mid, app.navi.scene.vgrads);
                if key == 0 {
                    ui.post(NAV, NAV, "@MouseDelta", Ev::MouseDelta { dx: 1.0, dy: 0.0, shift: 0 });
                } else {
                    // (a held key: all but the first are its repeats)
                    ui.repeating = sent > 0;
                    ui.post(NAV, "", "FormKeyDown", Ev::KeyDown { key, shift: 0 });
                }
                app.process(&mut ui);
                ui.repeating = false;
                handler += t.elapsed();
                sent += 1;
                if before != (app.navi.scene.mid, app.navi.scene.vgrads) {
                    taken += 1;
                    unseen += 1;
                    ahead = ahead.max(unseen);
                    waiting = Some(t);
                }
            }
            let (ver, w, job) = {
                let o = app.navi.eng.0.out.lock().unwrap();
                (o.ver, o.w, o.pic_job)
            };
            if ver != last_ver {
                last_ver = ver;
                pictures.push((t0.elapsed().as_secs_f64(), w));
                if job == app.navi.eng.job() {
                    unseen = 0;
                    if let Some(t) = waiting.take() {
                        late.push(t.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        let mut gap = 0.0f64;
        let mut prev = 0.0;
        for (t, _) in &pictures {
            gap = gap.max(t - prev);
            prev = *t;
        }
        gap = gap.max(secs - prev);
        let widths: std::collections::BTreeMap<usize, usize> = pictures.iter().fold(Default::default(), |mut m, (_, w)| {
            *m.entry(*w).or_default() += 1;
            m
        });
        late.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "{name}: {sent} sent in {secs} s, {taken} taken, {:.2} ms each; {} pictures (by width {:?}), the picture stood still for {:.0} ms at most",
            handler.as_secs_f64() * 1000.0 / sent as f64,
            pictures.len(),
            widths,
            gap * 1000.0
        );
        if key != 0 {
            println!("  the camera at most {ahead} steps ahead of the picture");
        }
        if !late.is_empty() {
            println!("  {} steps got a picture of their own, {:.0} ms after the step (median; the slowest {:.0} ms)", late.len(), late[late.len() / 2], late[late.len() - 1]);
        }
        let t = Instant::now();
        while app.navi.eng.running() {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("  whole {:.0} ms after the last one", t.elapsed().as_secs_f64() * 1000.0);
    }
    app.navi.eng.stop();
}
