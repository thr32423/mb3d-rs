//! A Menger formula in Julia mode after the same scene in Julia off, in one
//! process (the program): the compiled loop kept for Julia off must not be
//! taken for Julia on (reported by Geoffrey N. Barnes). Its own test file:
//! MB3D_JIT is read once per process.

use mb3d::scene::Scene;

#[test]
fn julia_on_after_julia_off_adds_the_constant() {
    // the compiled loop kept whatever its timing
    std::env::set_var("MB3D_JIT", "force");
    mb3d::formulas::add_formula_dir(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/formulas")));
    let mut off = Scene::preset("MengerHyper").unwrap();
    off.width = 64;
    off.height = 48;
    off.z_start = -4.0;
    off.zoom = 0.5;
    off.threads = 1;
    let mut on = off.clone();
    on.julia = true;
    on.julia_c = [0.4, 0.3, 0.2, 0.0];
    let r_off = mb3d::render(&off, &|_, _| {}).unwrap();
    let r_on = mb3d::render(&on, &|_, _| {}).unwrap();
    assert_ne!(r_off.rgb, r_on.rgb, "Julia on after Julia off gives the Julia off picture");
    // and Julia off again: its compiled loop, the same picture
    let r_off2 = mb3d::render(&off, &|_, _| {}).unwrap();
    assert_eq!(r_off.rgb, r_off2.rgb);
}

/// The compiled loop of a Menger formula in Julia mode gives the numbers of
/// the formulas called one by one, to the bit (until 0.3.28 such a scene had
/// no compiled loop and was up to 3.5 times slower).
#[cfg(jit)]
#[test]
fn the_compiled_loop_adds_the_constant_too() {
    use mb3d::calc::{CalcParams, Marcher};
    std::env::set_var("MB3D_JIT", "force");
    mb3d::formulas::add_formula_dir(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/formulas")));
    let mut sc = Scene::preset("MengerHyper").unwrap();
    sc.julia = true;
    sc.julia_c = [0.4, 0.3, 0.2, 0.0];
    let with = CalcParams::new(&sc).unwrap();
    assert!(with.slots.iter().any(|s| s.julia_add));
    assert_eq!(with.machine.as_ref().unwrap().jits.len(), 1, "no compiled loop");
    let mut without = CalcParams::new(&sc).unwrap();
    without.machine.as_mut().unwrap().jits.clear();
    let (mut a, mut b) = (Marcher::new(&with, 1), Marcher::new(&without, 1));
    let mut rng = 5u64;
    for _ in 0..5000 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let c = [11, 16, 21].map(|k| ((rng >> k) & 0xFFFFF) as f64 / 1048576.0 * 4.0 - 2.0);
        assert_eq!(a.de_at_point(c, false).to_bits(), b.de_at_point(c, false).to_bits(), "{c:?}");
        assert_eq!(a.iterations_at(c), b.iterations_at(c), "{c:?}");
    }
}
