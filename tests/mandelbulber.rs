//! Mandelbulber settings files opened as scenes: the camera, the formulas
//! and the notes about what was not carried over.

use mb3d::mandelbulber::import;
use mb3d::math::{dot, len, normalize, sub};

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("tests/data/{name}")).unwrap()
}

fn option(f: &mb3d::formulas::Formula, key: &str) -> f64 {
    let k = key.to_ascii_lowercase();
    f.options().iter().find(|(n, _)| n.to_ascii_lowercase().contains(&k)).map(|(_, v)| *v).unwrap_or_else(|| panic!("no option {key} in {:?}", f.options()))
}

#[test]
fn mandelbox_file_becomes_an_amazing_box_scene() {
    mb3d::formulas::add_formula_dir("M3Formulas-rs".into());
    let im = import(&text("mandelbox.fract")).unwrap();
    let sc = &im.scene;
    assert_eq!((sc.width, sc.height, sc.iterations), (400, 300, 30));
    assert_eq!(sc.formulas.len(), 1);
    let f = &sc.formulas[0].formula;
    assert_eq!(f.name(), "Amazing Box");
    assert_eq!(option(f, "Scale"), -1.5);
    assert_eq!(option(f, "Fold"), 1.1);
    assert_eq!(option(f, "Min R"), 0.6);
    // detail level 2 is a DE stop of 0.5, DE factor 0.8 a ray step of 0.4
    assert!((sc.de_stop - 0.5).abs() < 1e-9 && (sc.z_step_div - 0.4).abs() < 1e-9);
    assert_eq!(sc.lighting.amb_top, [0x20, 0x40, 0x80]);
    assert_eq!(sc.lighting.amb_bottom, [255, 255, 255]);
    assert!(im.notes[0].contains("1 formula carried over"), "{:?}", im.notes);

    // the camera: the eye where Mandelbulber's camera was, looking at the
    // target, the top vector up
    let eye = mb3d::splat::eye(sc).unwrap();
    let want = [3.0, -6.0, 2.0];
    let off = len(&sub(eye, want));
    assert!(off < 0.02, "eye {eye:?} is {off} from {want:?}");
    let (_, dir) = mb3d::splat::start_plane(sc).unwrap();
    let to_target = normalize(sub([0.0; 3], want));
    assert!(dot(&dir, &to_target) > 0.9999, "view direction {dir:?} vs {to_target:?}");
    let up = [-sc.vgrads[1][0], -sc.vgrads[1][1], -sc.vgrads[1][2]];
    assert!(dot(&up, &[-0.1277753, 0.2555506, 0.958314]) > 0.9999, "up {up:?}");
    // the vertical field of view from the horizontal 90 degrees at 4:3
    assert!((sc.fov_y - 2.0f64 * (45.0f64.to_radians().tan() * 0.75).atan().to_degrees()).abs() < 1e-6);

    // the box is in the picture
    let mut small = sc.clone();
    small.width = 96;
    small.height = 72;
    let r = mb3d::render(&small, &|_, _| {}).unwrap();
    let c = r.coverage();
    assert!(c > 0.05 && c < 0.95, "coverage {c}");
}

#[test]
fn hybrid_slots_julia_and_notes() {
    mb3d::formulas::add_formula_dir("M3Formulas-rs".into());
    let im = import(&text("hybrid_julia.fract")).unwrap();
    let sc = &im.scene;
    let names: Vec<(String, i32)> = sc.formulas.iter().map(|f| (f.formula.name(), f.iterations)).collect();
    // the transform 1004 has no counterpart
    assert_eq!(names[0], ("Amazing Box".to_string(), 2), "{names:?}");
    assert_eq!(names[1], ("Integer Power".to_string(), 1), "{names:?}");
    assert_eq!(option(&sc.formulas[1].formula, "Power"), 2.0);
    assert!(sc.julia && sc.julia_c == [-1.0, 0.0, 0.0, 0.0]);
    assert!(im.notes.iter().any(|n| n.contains("a transform") && n.contains("left out")), "{:?}", im.notes);
    // Menger3 is a formula file of the MB3D bundle, not of this repository:
    // where it is installed it gets the scale of the file, elsewhere the
    // notes say that it is missing and the slot is left out
    if mb3d::formulas::lookup("Menger3").is_ok() {
        assert_eq!(names.len(), 3, "{names:?}");
        assert_eq!(names[2].0, "Menger3");
        assert_eq!(option(&sc.formulas[2].formula, "Scale"), 2.5);
        assert!(im.notes[0].contains("3 formulas carried over, 1 left out"), "{:?}", im.notes);
    } else {
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(im.notes.iter().any(|n| n.contains("Menger3") && n.contains("not installed")), "{:?}", im.notes);
        assert!(im.notes[0].contains("2 formulas carried over, 2 left out"), "{:?}", im.notes);
    }
}

#[test]
fn opens_through_the_scene_loaders() {
    let (sc, notes) = mb3d::animfile::scene_from_bytes("a.fract", text("mandelbox.fract").into_bytes()).unwrap();
    assert_eq!(sc.formulas[0].formula.name(), "Amazing Box");
    assert!(!notes.is_empty());
    // by the header alone, whatever the name
    let (sc2, _) = mb3d::animfile::scene_from_bytes("pasted.txt", text("mandelbox.fract").into_bytes()).unwrap();
    assert_eq!(sc2.zoom, sc.zoom);
}

#[test]
fn a_file_of_unknown_formulas_is_refused() {
    let e = import("# Mandelbulber settings file\n[main_parameters]\nformula_1 4;\n").unwrap_err();
    assert!(e.contains("none of the file's formulas"), "{e}");
}

/// A file of Mandelbulber 2.35: the objects as a tree of nodes.
fn tree(main: &str, fractals: &str) -> String {
    format!("# Mandelbulber settings file\n# version 2.35\n# only modified parameters\n[main_parameters]\n{main}\n{fractals}")
}

fn names(sc: &mb3d::scene::Scene) -> Vec<(String, i32)> {
    sc.formulas.iter().map(|f| (f.formula.name(), f.iterations)).collect()
}

#[test]
fn object_tree_hybrid() {
    // the order of the group's children decides, not their numbers
    let im = import(&tree(
        "node_0001_definition hybrid 1,1,10,0,100;\nnode_0002_definition bulb, 2,2,1,1,2,7;\nnode_0003_definition mandelbox 1,3,1,1,1,3;\n\
         node_0001_formula_maxiter 12;\nnode_0001_julia_mode true;\nnode_0001_julia_c -1 0,5 0;",
        "[fractal_1]\nformula 8;\nformula_iterations 2;\nmandelbox_scale -1,5;\n[fractal_2]\nformula 3;\n",
    ))
    .unwrap();
    let sc = &im.scene;
    assert_eq!(names(sc), [("Amazing Box".to_string(), 2), ("Integer Power".to_string(), 1)]);
    assert_eq!(option(&sc.formulas[0].formula, "Scale"), -1.5);
    assert_eq!(sc.iterations, 12);
    assert!(sc.julia && sc.julia_c == [-1.0, 0.5, 0.0, 0.0], "{:?}", sc.julia_c);
    assert!(sc.decomb.is_none());
    assert!(im.notes[0].contains("2 formulas carried over"), "{:?}", im.notes);
}

#[test]
fn object_tree_boolean_objects() {
    // a hybrid of two formulas less a bulb; a switched off object, one in a
    // switched off group and a primitive do not count
    let im = import(&tree(
        "node_0001_definition sub,1,13,0,100,1;\nnode_0002_definition hybrid,2,10,1,101,2;\nnode_0003_definition a,3,1,2,1,3;\nnode_0004_definition b,4,1,2,2,4;\n\
         node_0005_definition c,5,1,1,3,5;\nnode_0006_definition d,6,1,1,4,6;\nnode_0006_enabled false;\n\
         node_0007_definition off,7,11,0,102,7;\nnode_0007_enabled false;\nnode_0008_definition e,8,1,7,4,8;\nnode_0009_definition water #1,9,2,0,200,9;",
        "[fractal_1]\nformula 8;\n[fractal_2]\nformula 3;\n[fractal_3]\nformula 2;\npower 5;\n[fractal_4]\nformula 21;\n",
    ))
    .unwrap();
    let sc = &im.scene;
    assert_eq!(names(sc).len(), 3, "{:?}", names(sc));
    let d = sc.decomb.as_ref().unwrap();
    assert_eq!((d.kind, d.end1, d.start2, d.end2, d.repeat2), (3, 1, 2, 2, 2));
    assert!(im.notes.iter().any(|n| n.contains("1 primitive object was left out")), "{:?}", im.notes);
}

#[test]
fn object_tree_without_a_counterpart_is_refused() {
    // the first versions of this import showed a Mandelbulb for it
    let e = import(&tree("node_0002_definition Eiffie Car,2,1,0,1,0;", "[fractal_1]\nformula 277;\n")).unwrap_err();
    assert!(e.contains("none of the file's formulas"), "{e}");
    // everything switched off, and a group that is its own parent
    let e = import(&tree("node_0001_definition a,1,1,0,1,0;\nnode_0001_enabled false;", "")).unwrap_err();
    assert!(e.contains("no fractal that is switched on"), "{e}");
    assert!(import(&tree("node_0001_definition a,1,10,1,1,0;\nnode_0002_definition b,2,1,1,1,0;", "")).is_err());
    // the default formula of the first fractal is a Mandelbulb
    let im = import(&tree("node_0001_definition mandelbulb 1,1,1,0,1,0;", "")).unwrap();
    assert_eq!(names(&im.scene), [("Real Power".to_string(), 1)]);
}

#[test]
fn pseudo_kleinian_trig_keeps_its_values() {
    mb3d::formulas::add_formula_dir("M3Formulas-rs".into());
    let im = import(&tree(
        "node_0001_definition pseudo_kleinian_trig 1,1,1,0,1,0;\nnode_0001_formula_maxiter 36;",
        "[fractal_1]\nformula 283;\ntransf_function_enabledAz_false true;\ntransf_offsetA_000 0.2 0 -0.05;\ntransf_scale_1 1.2;\ntransf_scaleF_1 0.7;\n",
    ))
    .unwrap();
    let f = &im.scene.formulas[0].formula;
    assert_eq!((f.name().as_str(), im.scene.iterations), ("PseudoKleinianTrig", 36));
    let want = [("Abs X", 0.0), ("Abs Z", 1.0), ("Offset X", 0.2), ("Offset Z", -0.05), ("Scale", 1.2), ("Stretch", 0.7), ("Regulator", 0.0), ("C mul", 0.0)];
    for (k, v) in want {
        assert_eq!(option(f, k), v, "{k}");
    }
    // a point in the open, whose orbit stays bounded, is not solid: only
    // the distance makes the surface
    let mut sc = im.scene;
    for (k, v) in [("offset X", 0.103333), ("offset Z", -0.025), ("scale", 1.1111), ("stretch", 0.8116), ("regulator", 1.0)] {
        sc.formulas[0].formula.set_option(k, v).unwrap();
    }
    let p = mb3d::calc::CalcParams::new(&sc).unwrap();
    let mut m = mb3d::calc::Marcher::new(&p, 1);
    let c = [-1.5165, 3.87216, -0.15757];
    let de = m.de_at_point(c, false) * p.step_width;
    assert!((de - 0.3331).abs() < 1e-3, "{de}");
    assert!(m.iterations_at(c) < sc.iterations);
}
