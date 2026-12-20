//! Version 45 parameter conversion. tools/test_cli_exports.sh checks the
//! byte-for-byte copying and combined export paths through the CLI.
use mb3d::m3p::{raw_from_bytes, raw_to_text, write};

#[test]
fn eight_slot_conversion() {
    let scene = mb3d::Scene::parse("width = 32\nheight = 24\n[formula]\nname = Integer Power").unwrap();
    let mut raw = write(&scene);
    raw[0] = 45;
    raw.splice(406..406, [0; 8]);
    raw.resize(2360, 0);
    // Two active slots, 1 and 8, repeating from slot 8.
    raw[853] = 0x77;
    raw.copy_within(856..1044, 2172);
    raw[2172] = 3;
    let (params, _) = raw_from_bytes(raw.clone(), false).unwrap();
    let text = raw_to_text(&params, "eight slots");
    let (back, _) = raw_from_bytes(text.into_bytes(), false).unwrap();
    for data in [params, back] {
        let sc = mb3d::m3p::parse(&data).unwrap().scene;
        assert_eq!(sc.formulas.len(), 2);
        assert_eq!(sc.formulas[0].iterations, 1);
        assert_eq!(sc.formulas[1].iterations, 3);
        assert_eq!(sc.repeat_from, 1);
    }
    // A conversion that would lose a formula must fail.
    for i in 1..7 {
        raw.copy_within(856..1044, 856 + i * 188);
    }
    assert!(raw_from_bytes(raw, false).is_err());
}
