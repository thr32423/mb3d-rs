//! The formula builder's formulas, calculated (`formula_builder`).

use mb3d::formula_builder::{Chain, Kind, Start, Step};
use mb3d::formulas::Formula;
use mb3d::scene::{FormulaEntry, Scene};
use std::sync::Arc;

/// A small picture of `f` in the view of the preset `view`; written to
/// `$MB3D_BUILDER_PICS/<tag>.png` when that is set.
fn picture(f: Formula, view: &str, tag: &str) -> Vec<u8> {
    let mut sc = Scene::preset(view).unwrap();
    sc.formulas = vec![FormulaEntry { formula: f, iterations: 1 }];
    sc.iterations = 12;
    sc.width = 160;
    sc.height = 160;
    let (rgb, w, h) = mb3d::mutagen::preview_cancellable(&sc, 160, 160, false, 4, &|| false).unwrap();
    if let Ok(d) = std::env::var("MB3D_BUILDER_PICS") {
        mb3d::png::write_rgb(&format!("{d}/{tag}.png"), w, h, &rgb).unwrap();
    }
    rgb
}

fn built(c: &Chain, name: &str) -> Formula {
    let def = mb3d::m3f::M3f::parse(name, &c.m3f_text()).unwrap();
    Formula::Custom(Box::new(mb3d::custom::CustomFormula::new(Arc::new(def))))
}

/// The share of pixels that differ from the corner's colour (the sky).
fn coverage(rgb: &[u8]) -> f64 {
    let bg = &rgb[..3];
    let n = rgb.chunks(3).filter(|p| p.iter().zip(bg).any(|(a, b)| a.abs_diff(*b) > 24)).count();
    n as f64 / (rgb.len() / 3) as f64
}

/// The builder's Amazing Box looks as the built-in one: its distance
/// estimate (the derivative in w, DE option 2) is right.  DE option 11
/// took the first option for the scale and gave dust.
#[test]
fn amazing_box_picture_matches_the_builtin() {
    let ours = picture(built(&Start::AmazingBox.chain(), "JIT_BuilderPicBox"), "Amazing Box", "box_builder");
    let theirs = picture(Formula::default_for("Amazing Box").unwrap(), "Amazing Box", "box_builtin");
    let diff: u64 = ours.iter().zip(&theirs).map(|(a, b)| a.abs_diff(*b) as u64).sum();
    let mean = diff as f64 / ours.len() as f64;
    // (4.3 of 255 when written: shading details; the dust was far off)
    assert!(mean < 8.0, "mean difference {mean}");
}

/// The other examples and a chain of every step make a picture (an object
/// in sight, not empty sky and not a filled frame).
#[test]
fn examples_make_pictures() {
    let mut all = Chain { steps: Kind::ALL.iter().filter(|k| **k != Kind::Bulb).map(|&k| Step::new(k)).collect() };
    all.steps.retain(|s| s.kind != Kind::Menger);
    for (c, view, tag) in [
        (Start::Mandelbulb.chain(), "Integer Power", "bulb"),
        (Start::Menger.chain(), "Integer Power", "menger"),
        (all, "Amazing Box", "all_steps"),
    ] {
        let cov = coverage(&picture(built(&c, &format!("JIT_BuilderPic_{tag}")), view, tag));
        assert!((0.03..0.97).contains(&cov), "{tag}: coverage {cov}");
    }
}
