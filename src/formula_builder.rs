//! The formula builder: a formula made of steps (folds, rotations,
//! scalings, the Mandelbulb power …) put in order, each with its values,
//! written out as an ordinary Pascal (JIT) formula.  Nobody has to write
//! code: the builder writes it, keeps the distance estimate right (each
//! step that stretches space multiplies the running derivative `w`), and
//! keeps the steps in the file's description, so the formula opens in the
//! builder again.
//!
//! The idea of building a formula from blocks follows GMT's "Modular"
//! formula builder (Guy Zack, gmt-fractals.com), Mandelbulber's transform
//! formulas and Mandelbulb3D's own hybrid transforms; the slider notes in
//! code follow Fragmentarium (Mikael Hvidtfeldt Christensen).

use std::fmt::Write;

/// A step of the formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    BoxFold,
    SphereFold,
    Mirror,
    Kaleidoscope,
    Rotate,
    Scale,
    Shift,
    AddC,
    Bulb,
    Menger,
}

/// A value of a step: its key in the file, its label, range and default.
pub struct ParamDef {
    pub key: &'static str,
    /// its name in the code when pinned (English, the same in every
    /// language: a scene saved in one language opens in another)
    pub ident: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    /// whole numbers only (the kaleidoscope's wedges)
    pub whole: bool,
    pub default: f64,
}

const fn p(key: &'static str, ident: &'static str, label: &'static str, min: f64, max: f64, default: f64) -> ParamDef {
    ParamDef { key, ident, label, min, max, whole: false, default }
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::BoxFold,
        Kind::SphereFold,
        Kind::Mirror,
        Kind::Kaleidoscope,
        Kind::Rotate,
        Kind::Scale,
        Kind::Shift,
        Kind::AddC,
        Kind::Bulb,
        Kind::Menger,
    ];

    /// The key in the file.
    pub fn key(self) -> &'static str {
        match self {
            Kind::BoxFold => "box_fold",
            Kind::SphereFold => "sphere_fold",
            Kind::Mirror => "mirror",
            Kind::Kaleidoscope => "kaleidoscope",
            Kind::Rotate => "rotate",
            Kind::Scale => "scale",
            Kind::Shift => "shift",
            Kind::AddC => "add_c",
            Kind::Bulb => "bulb_power",
            Kind::Menger => "menger",
        }
    }

    pub fn from_key(k: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|s| s.key() == k)
    }

    /// The label of its name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::BoxFold => "@MB:BoxFold",
            Kind::SphereFold => "@MB:SphereFold",
            Kind::Mirror => "@MB:Mirror",
            Kind::Kaleidoscope => "@MB:KaleidoscopeFold",
            Kind::Rotate => "@MB:Rotate",
            Kind::Scale => "@MB:Scale2",
            Kind::Shift => "@MB:Shift",
            Kind::AddC => "@MB:AddTheStartingPoint",
            Kind::Bulb => "@MB:MandelbulbPower",
            Kind::Menger => "@MB:MengerStep",
        }
    }

    /// Its name in the code's comments (English).
    pub fn code_name(self) -> &'static str {
        match self {
            Kind::BoxFold => "box fold",
            Kind::SphereFold => "sphere fold",
            Kind::Mirror => "mirror",
            Kind::Kaleidoscope => "kaleidoscope fold",
            Kind::Rotate => "rotate",
            Kind::Scale => "scale",
            Kind::Shift => "shift",
            Kind::AddC => "add the starting point",
            Kind::Bulb => "Mandelbulb power",
            Kind::Menger => "Menger step",
        }
    }

    /// The label of what it does, in plain words.
    pub fn help(self) -> &'static str {
        match self {
            Kind::BoxFold => "@MB:FoldsSpaceBackIntoABox",
            Kind::SphereFold => "@MB:TurnsSpaceInsideOutNearThe",
            Kind::Mirror => "@MB:MirrorsTheNegativeSideOfEach",
            Kind::Kaleidoscope => "@MB:FoldsSpaceIntoEqualWedgesAround",
            Kind::Rotate => "@MB:TurnsSpaceALittleEveryRound",
            Kind::Scale => "@MB:MakesEverythingBiggerEachRoundAround",
            Kind::Shift => "@MB:MovesSpaceByAFixedAmount",
            Kind::AddC => "@MB:AddsThePointYouStartedFrom",
            Kind::Bulb => "@MB:TheMandelbulbStepTurnsAndStretches",
            Kind::Menger => "@MB:TheMengerSpongeStepCutsSquare",
        }
    }

    pub fn params(self) -> &'static [ParamDef] {
        const BOX: [ParamDef; 1] = [p("size", "Box_size", "@MB:BoxSize", 0.1, 3.0, 1.0)];
        const SPHERE: [ParamDef; 2] = [
            p("inner", "Inner_radius", "@MB:InnerRadius2", 0.05, 1.5, 0.5),
            p("outer", "Outer_radius", "@MB:OuterRadius2", 0.5, 3.0, 1.0),
        ];
        const KALEIDO: [ParamDef; 1] = [ParamDef { key: "wedges", ident: "Wedges", label: "@MB:Wedges", min: 2.0, max: 12.0, whole: true, default: 6.0 }];
        const ROT: [ParamDef; 3] = [
            p("x", "Angle_X", "@MB:AroundXDegrees", -180.0, 180.0, 0.0),
            p("y", "Angle_Y", "@MB:AroundYDegrees", -180.0, 180.0, 0.0),
            p("z", "Angle_Z", "@MB:AroundZDegrees", -180.0, 180.0, 15.0),
        ];
        const SCALE: [ParamDef; 1] = [p("scale", "Scale", "@MB:Scale2", -3.0, 4.0, 2.0)];
        const SHIFT: [ParamDef; 3] = [
            p("x", "Shift_X", "@MB:X", -2.0, 2.0, 0.0),
            p("y", "Shift_Y", "@MB:Y", -2.0, 2.0, 0.0),
            p("z", "Shift_Z", "@MB:Z", -2.0, 2.0, 0.5),
        ];
        const ADDC: [ParamDef; 1] = [p("amount", "C_amount", "@MB:Amount2", 0.0, 2.0, 1.0)];
        const BULB: [ParamDef; 1] = [p("power", "Power", "@MB:Power", 2.0, 12.0, 8.0)];
        const MENGER: [ParamDef; 1] = [p("scale", "Menger_scale", "@MB:Scale2", 2.0, 4.0, 3.0)];
        match self {
            Kind::BoxFold => &BOX,
            Kind::SphereFold => &SPHERE,
            Kind::Mirror => &[],
            Kind::Kaleidoscope => &KALEIDO,
            Kind::Rotate => &ROT,
            Kind::Scale => &SCALE,
            Kind::Shift => &SHIFT,
            Kind::AddC => &ADDC,
            Kind::Bulb => &BULB,
            Kind::Menger => &MENGER,
        }
    }
}

/// A step in the chain with its values.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: Kind,
    pub on: bool,
    /// runs every `every` rounds …
    pub every: u32,
    /// … from round `from` on (the first round is 1)
    pub from: u32,
    pub values: Vec<f64>,
    /// a value made a named parameter of the formula (shown in the
    /// Formula window, animatable)
    pub pinned: Vec<bool>,
}

impl Step {
    pub fn new(kind: Kind) -> Step {
        let ps = kind.params();
        Step { kind, on: true, every: 1, from: 1, values: ps.iter().map(|p| p.default).collect(), pinned: vec![false; ps.len()] }
    }

    fn with(kind: Kind, values: &[f64]) -> Step {
        let mut s = Step::new(kind);
        s.values.copy_from_slice(values);
        s
    }

    /// Clamped to the ranges (whole numbers where asked).
    pub fn set(&mut self, i: usize, v: f64) {
        let Some(d) = self.kind.params().get(i) else { return };
        let v = if v.is_finite() { v.clamp(d.min, d.max) } else { d.default };
        // whole numbers, or thousandths (a slider's 43.19999999999999 is 43.2)
        self.values[i] = if d.whole { v.round() } else { (v * 1000.0).round() / 1000.0 };
    }
}

/// The examples to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    AmazingBox,
    Mandelbulb,
    Menger,
    Empty,
}

impl Start {
    pub const ALL: [Start; 4] = [Start::AmazingBox, Start::Mandelbulb, Start::Menger, Start::Empty];

    pub fn name(self) -> &'static str {
        match self {
            Start::AmazingBox => "@MB:AmazingBox",
            Start::Mandelbulb => "@MB:Mandelbulb",
            Start::Menger => "@MB:MengerSponge",
            Start::Empty => "@MB:Empty",
        }
    }

    pub fn chain(self) -> Chain {
        let steps = match self {
            Start::AmazingBox => vec![
                Step::with(Kind::BoxFold, &[1.0]),
                Step::with(Kind::SphereFold, &[0.5, 1.0]),
                Step::with(Kind::Scale, &[2.0]),
                Step::with(Kind::AddC, &[1.0]),
            ],
            Start::Mandelbulb => vec![Step::with(Kind::Bulb, &[8.0]), Step::with(Kind::AddC, &[1.0])],
            Start::Menger => vec![Step::new(Kind::Mirror), Step::with(Kind::Menger, &[3.0])],
            Start::Empty => Vec::new(),
        };
        Chain { steps }
    }
}

/// The formula: its steps, top to bottom, run once per round.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chain {
    pub steps: Vec<Step>,
}

/// The first line of the steps in a formula file's description.
const MARK: &str = "FORMULA BUILDER 1";

/// A number for the code: always with a decimal point.
fn num(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

impl Chain {
    /// Whether the formula has a Mandelbulb power step that is on: its
    /// distance is then estimated by the program (numerically), not by the
    /// running derivative.
    pub fn has_bulb(&self) -> bool {
        self.steps.iter().any(|s| s.on && s.kind == Kind::Bulb)
    }

    /// The names of the pinned values, per step and value (unique in the
    /// formula: `Scale`, `Scale_2` …).
    pub fn param_names(&self) -> Vec<Vec<Option<String>>> {
        let mut used: Vec<String> = Vec::new();
        self.steps
            .iter()
            .map(|s| {
                s.kind
                    .params()
                    .iter()
                    .zip(&s.pinned)
                    .map(|(d, &pin)| {
                        if !pin || !s.on {
                            return None;
                        }
                        let base = d.ident.to_string();
                        let mut name = base.clone();
                        let mut k = 2;
                        while used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
                            name = format!("{base}_{k}");
                            k += 1;
                        }
                        used.push(name.clone());
                        Some(name)
                    })
                    .collect()
            })
            .collect()
    }

    /// The Pascal procedure (what the JIT editor's Code tab shows).
    pub fn code(&self) -> String {
        let names = self.param_names();
        let mut c = String::new();
        // the pinned values: named parameters, with their slider notes
        for (s, names) in self.steps.iter().zip(&names) {
            for (i, n) in names.iter().enumerate() {
                if let Some(n) = n {
                    let d = &s.kind.params()[i];
                    let _ = writeln!(c, "  // {n} slider[{}, {}, {}]", num(d.min), num(s.values[i]), num(d.max));
                }
            }
        }
        for (s, names) in self.steps.iter().zip(&names) {
            if !s.on {
                continue;
            }
            let v = |i: usize| -> String {
                match &names[i] {
                    Some(n) => n.clone(),
                    // a negative number in brackets: `x * (-1.7)`, as
                    // Pascal compilers want it after an operator
                    None if s.values[i] < 0.0 => format!("({})", num(s.values[i])),
                    None => num(s.values[i]),
                }
            };
            // (an axis of a rotation at 0 that is not pinned turns nothing)
            let used = |i: usize| names[i].is_some() || s.values[i] != 0.0;
            let body = step_code(s.kind, &v, &used);
            let timed = s.every > 1 || s.from > 1;
            if timed {
                let cond = match (s.from > 1, s.every > 1) {
                    (true, true) => format!("(n >= {f}) and ((n - {f}) mod {e} = 0)", f = s.from, e = s.every),
                    (true, false) => format!("n >= {}", s.from),
                    _ => format!("(n - 1) mod {} = 0", s.every),
                };
                let _ = writeln!(c, "  if {cond} then\n  begin");
                for l in body.lines() {
                    let _ = writeln!(c, "  {l}");
                }
                c.push_str("  end;\n");
            } else {
                c.push_str(&body);
            }
        }
        c.push_str("end;\n");
        // the declarations of the helper variables the steps use (only those)
        let words: std::collections::HashSet<&str> = c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).collect();
        let vars: Vec<&str> = ["r", "r2", "m", "t", "u", "a", "seg", "th", "ph"].into_iter().filter(|v| words.contains(v)).collect();
        let round = words.contains("n");
        let mut head = String::from("procedure MyFormula(var x, y, z, w: Double; PIteration3D: TPIteration3D);\n");
        if !vars.is_empty() || round {
            head.push_str("var\n");
            if !vars.is_empty() {
                let _ = writeln!(head, "  {}: Double;", vars.join(", "));
            }
            if round {
                head.push_str("  n: Integer;\n");
            }
        }
        head.push_str("begin\n");
        if round {
            head.push_str("  n := PIteration3D^.ItResultI + 1;  // the round\n");
        }
        head + &c
    }

    /// The whole formula file (`.m3f`): options, named parameters, the code,
    /// and the steps in the description.
    pub fn m3f_text(&self) -> String {
        let names = self.param_names();
        let mut t = String::new();
        t.push_str("[OPTIONS]\r\n.Version = 9\r\n");
        if self.has_bulb() {
            // the program estimates the distance from the smooth iteration
            // count; the power for it is the first bulb's
            let pw = self.steps.iter().find(|s| s.on && s.kind == Kind::Bulb).map_or(8.0, |s| s.values[0]);
            let _ = write!(t, ".DEscale = 1\r\n.SIpower = {}\r\n.RStop = 16\r\n", num(pw.max(2.0)));
        } else {
            // analytic: the running derivative in w, the distance |v| / |w|
            // (DE option 2, as MB3D's ABoxMod formulas; option 11 would take
            // the first option for the box's scale)
            t.push_str(".DEoption = 2\r\n.DEscale = 1\r\n.ADEscale = 1\r\n.SIpower = 2\r\n.RStop = 1024\r\n");
        }
        for (s, names) in self.steps.iter().zip(&names) {
            for (i, n) in names.iter().enumerate() {
                if let Some(n) = n {
                    let _ = write!(t, ".Double {n} = {}\r\n", num(s.values[i]));
                }
            }
        }
        t.push_str("[SOURCE]\r\n");
        t.push_str(&self.code().replace('\n', "\r\n"));
        t.push_str("[END]\r\n");
        t.push_str("Made with the formula builder of mb3d-rs: open it there to change it\r\n");
        t.push_str("(Formula window, JIT button, Formula builder...).\r\n\r\n");
        t.push_str(&self.steps_text().replace('\n', "\r\n"));
        t
    }

    /// The steps as text (kept in the description of the file).
    pub fn steps_text(&self) -> String {
        let mut t = format!("{MARK}\n");
        for s in &self.steps {
            let _ = write!(t, "{} on={} every={} from={}", s.kind.key(), s.on as u8, s.every, s.from);
            for (i, d) in s.kind.params().iter().enumerate() {
                let _ = write!(t, " {}={}{}", d.key, num(s.values[i]), if s.pinned[i] { "*" } else { "" });
            }
            t.push('\n');
        }
        t.push_str("END BUILDER\n");
        t
    }

    /// The steps of a formula file made by the builder (None: not one).
    pub fn from_m3f_text(text: &str) -> Option<Chain> {
        let mut lines = text.lines().map(str::trim).skip_while(|l| *l != MARK);
        lines.next()?;
        let mut steps = Vec::new();
        for l in lines {
            if l == "END BUILDER" {
                return Some(Chain { steps });
            }
            let mut words = l.split_whitespace();
            let Some(kind) = words.next().and_then(Kind::from_key) else { continue };
            let mut s = Step::new(kind);
            for w in words {
                let Some((k, v)) = w.split_once('=') else { continue };
                let (v, pin) = match v.strip_suffix('*') {
                    Some(v) => (v, true),
                    None => (v, false),
                };
                let Ok(x) = v.parse::<f64>() else { continue };
                match k {
                    "on" => s.on = x != 0.0,
                    "every" => s.every = (x as u32).clamp(1, 99),
                    "from" => s.from = (x as u32).clamp(1, 999),
                    _ => {
                        if let Some(i) = kind.params().iter().position(|d| d.key == k) {
                            s.set(i, x);
                            s.pinned[i] = pin;
                        }
                    }
                }
            }
            steps.push(s);
        }
        None
    }
}

/// A slider note in code: a comment `// Name slider[min, default, max]`
/// (as Fragmentarium's annotations) makes the named parameter Name of the
/// formula, with that default.  The notes of `code`: (name, min, default,
/// max).
pub fn slider_notes(code: &str) -> Vec<(String, f64, f64, f64)> {
    let mut out: Vec<(String, f64, f64, f64)> = Vec::new();
    for line in code.lines() {
        let Some(i) = line.find("//") else { continue };
        let rest = line[i + 2..].trim();
        let Some(k) = rest.find("slider[") else { continue };
        let name = rest[..k].trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let Some(inner) = rest[k + 7..].split(']').next() else { continue };
        let n: Vec<f64> = inner.split(',').filter_map(|t| t.trim().parse::<f64>().ok()).collect();
        if n.len() != 3 || !n.iter().all(|v| v.is_finite()) || out.iter().any(|o| o.0.eq_ignore_ascii_case(name)) {
            continue;
        }
        out.push((name.to_string(), n[0], n[1], n[2]));
    }
    out
}

/// The code of one step (indented two spaces, a line each).
fn step_code(kind: Kind, v: &dyn Fn(usize) -> String, used: &dyn Fn(usize) -> bool) -> String {
    let mut c = format!("  // {}\n", kind.code_name());
    let mut l = |s: String| {
        c.push_str("  ");
        c.push_str(&s);
        c.push('\n');
    };
    match kind {
        Kind::BoxFold => {
            let s = v(0);
            for a in ["x", "y", "z"] {
                l(format!("{a} := abs({a} + {s}) - abs({a} - {s}) - {a};"));
            }
        }
        Kind::SphereFold => {
            // MB3D's ball fold: inside the inner radius scaled by
            // (outer/inner)^2, between them inverted, outside as it is
            let (i, o) = (v(0), v(1));
            l("r2 := x*x + y*y + z*z;".into());
            l(format!("if r2 < {i}*{i} then m := ({o}*{o}) / ({i}*{i})"));
            l(format!("else if r2 < {o}*{o} then m := ({o}*{o}) / r2"));
            l("else m := 1;".into());
            l("x := x*m; y := y*m; z := z*m; w := w*m;".into());
        }
        Kind::Mirror => l("x := abs(x); y := abs(y); z := abs(z);".into()),
        Kind::Kaleidoscope => {
            // the angle around z into the wedge [-seg/2, seg/2], mirrored
            let n = v(0);
            l("r := sqrt(x*x + y*y);".into());
            l("a := arctan2(y, x);".into());
            l(format!("seg := 6.283185307179586 / {n};"));
            l("a := a - seg * floor(a / seg + 0.5);".into());
            l("a := abs(a);".into());
            l("x := r * cos(a); y := r * sin(a);".into());
        }
        Kind::Rotate => {
            for (k, (a, b)) in [("y", "z"), ("z", "x"), ("x", "y")].iter().enumerate() {
                if !used(k) {
                    continue;
                }
                let ang = v(k);
                l(format!("// around {}", ["x", "y", "z"][k]));
                l(format!("t := cos({ang} * 0.017453292519943295); u := sin({ang} * 0.017453292519943295);"));
                l(format!("m := {a} * t - {b} * u; {b} := {a} * u + {b} * t; {a} := m;"));
            }
        }
        Kind::Scale => {
            let s = v(0);
            l(format!("x := x * {s}; y := y * {s}; z := z * {s};"));
            l(format!("w := w * abs({s});"));
        }
        Kind::Shift => l(format!("x := x + {}; y := y + {}; z := z + {};", v(0), v(1), v(2))),
        Kind::AddC => {
            let a = v(0);
            l(format!("x := x + {a} * PIteration3D^.J1;"));
            l(format!("y := y + {a} * PIteration3D^.J2;"));
            l(format!("z := z + {a} * PIteration3D^.J3;"));
        }
        Kind::Bulb => {
            // the classic Mandelbulb (White / Nylander) power step
            let p = v(0);
            l("r := sqrt(x*x + y*y + z*z);".into());
            l("if r > 1e-30 then".into());
            l("begin".into());
            l(format!("  th := arccos(max(-1, min(1, z / r))) * {p};"));
            l(format!("  ph := arctan2(y, x) * {p};"));
            l(format!("  w := w * {p} * power(r, {p} - 1);"));
            l(format!("  r := power(r, {p});"));
            l("  x := r * sin(th) * cos(ph);".into());
            l("  y := r * sin(th) * sin(ph);".into());
            l("  z := r * cos(th);".into());
            l("end;".into());
        }
        Kind::Menger => {
            // sorted so that x >= y >= z (the mirror step before it folds
            // the signs), then the sponge's scaling about the corner
            let s = v(0);
            l("if x < y then begin t := x; x := y; y := t; end;".into());
            l("if x < z then begin t := x; x := z; z := t; end;".into());
            l("if y < z then begin t := y; y := z; z := t; end;".into());
            l(format!("x := {s} * x - ({s} - 1);"));
            l(format!("y := {s} * y - ({s} - 1);"));
            l(format!("z := {s} * z;"));
            l(format!("if z > 0.5 * ({s} - 1) then z := z - ({s} - 1);"));
            l(format!("w := w * {s};"));
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Negative numbers in brackets, and only the helper variables in use
    /// declared (the code also suits the original MB3D's compiler).
    #[test]
    fn code_is_tidy() {
        let mut c = Chain { steps: vec![Step::new(Kind::BoxFold), Step::new(Kind::Scale), Step::new(Kind::AddC)] };
        c.steps[1].set(0, -1.7);
        let code = c.code();
        assert!(code.contains("x := x * (-1.7);"), "{code}");
        assert!(!code.contains("var\n") && !code.contains("ItResultI"), "{code}");
        c.steps.insert(1, Step::new(Kind::SphereFold));
        c.steps[2].every = 2;
        let code = c.code();
        assert!(code.contains("var\n  r2, m: Double;\n  n: Integer;\n"), "{code}");
        crate::m3f::M3f::parse("JIT_Tidy", &c.m3f_text()).unwrap();
    }

    fn all_steps() -> Chain {
        let mut steps: Vec<Step> = Kind::ALL.iter().map(|&k| Step::new(k)).collect();
        steps[4].every = 2;
        steps[5].from = 3;
        steps[6].every = 3;
        steps[6].from = 2;
        steps[0].pinned[0] = true;
        steps[5].pinned[0] = true;
        steps[9].pinned[0] = true;
        Chain { steps }
    }

    /// Every step, timed and pinned, compiles as a Pascal formula, and the
    /// pinned values are its named parameters (two "Scale"s told apart).
    #[test]
    fn every_step_compiles() {
        let c = all_steps();
        let text = c.m3f_text();
        let def = crate::m3f::M3f::parse("JIT_BuilderTest", &text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert!(def.jit.is_some());
        let names: Vec<&str> = def.options.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Box_size", "Scale", "Menger_scale"]);
        // a bulb in it: the numerical distance estimate
        assert_eq!(def.de_option, 0);
        let mut no_bulb = c.clone();
        no_bulb.steps.retain(|s| s.kind != Kind::Bulb);
        let d = crate::m3f::M3f::parse("JIT_BuilderTest2", &no_bulb.m3f_text()).unwrap();
        assert_eq!(d.de_option, 2);
    }

    /// The steps come back from the file as they were.
    #[test]
    fn steps_round_trip() {
        let c = all_steps();
        assert_eq!(Chain::from_m3f_text(&c.m3f_text()), Some(c));
        assert_eq!(Chain::from_m3f_text("[SOURCE]\nprocedure x;\n[END]\n"), None);
        assert_eq!(Chain::from_m3f_text(&Start::Empty.chain().m3f_text()), Some(Chain::default()));
    }

    /// The builder's Amazing Box is the built-in one: the same point after
    /// a round, and the same running derivative.
    #[test]
    fn amazing_box_matches_the_builtin() {
        use crate::formulas::Formula;
        use crate::iteration::Iteration;
        let def = crate::m3f::M3f::parse("JIT_BuilderBox", &Start::AmazingBox.chain().m3f_text()).unwrap();
        let builtin = Formula::default_for("Amazing Box").unwrap();
        let Formula::AmazingBox { scale, min_r, fold } = builtin else { panic!("not the box") };
        assert_eq!((scale, min_r, fold), (2.0, 0.5, 1.0), "the defaults the start example copies");
        for p in [[0.3, -0.7, 1.9], [0.05, 0.1, -0.2], [1.5, 2.5, -0.4], [0.6, 0.6, 0.6], [-0.9, 0.4, 0.2]] {
            let j = [0.25, -0.5, 0.75, 0.0];
            let mut it = Iteration { v: [p[0], p[1], p[2], 1.7], j, ..Default::default() };
            def.jit.as_ref().unwrap().run(&mut it, &def, &def.defaults());
            let (mut v, mut jj) = ([p[0], p[1], p[2], 1.7], j);
            builtin.iterate(&mut v, &mut jj, 0.0, true);
            for k in 0..4 {
                assert!((it.v[k] - v[k]).abs() < 1e-12, "{p:?}: {:?} vs {v:?}", it.v);
            }
        }
    }

    /// A step that runs every 2 rounds from round 3 runs in rounds 3, 5, 7.
    #[test]
    fn timed_steps_run_in_their_rounds() {
        use crate::iteration::Iteration;
        let mut s = Step::with(Kind::Shift, &[1.0, 0.0, 0.0]);
        s.every = 2;
        s.from = 3;
        let def = crate::m3f::M3f::parse("JIT_BuilderTimed", &Chain { steps: vec![s] }.m3f_text()).unwrap();
        let ran: Vec<bool> = (0..8)
            .map(|done| {
                let mut it = Iteration { it_result: done, ..Default::default() };
                def.jit.as_ref().unwrap().run(&mut it, &def, &def.defaults());
                it.v[0] == 1.0
            })
            .collect();
        assert_eq!(ran, [false, false, true, false, true, false, true, false]);
    }

    /// Every step also compiles to machine code (Cranelift) and for the
    /// graphics card (WGSL): a built formula is not left to the slow path.
    #[test]
    fn every_step_compiles_for_cpu_and_card() {
        let def = crate::m3f::M3f::parse("JIT_BuilderFast", &all_steps().m3f_text()).unwrap();
        let prog = def.jit.clone().unwrap();
        #[cfg(jit)]
        assert!(crate::jit_pascal::cached(&prog, &def, &def.defaults()).is_some(), "Cranelift");
        #[cfg(feature = "gpu")]
        for dbl in [false, true] {
            if let Err(e) = crate::jit_wgsl::emit(&prog, &def, &def.defaults(), "builder", dbl, &Default::default()) {
                panic!("WGSL ({dbl}): {e}");
            }
        }
        let _ = prog;
    }

    /// Slider notes are read from code; the builder writes them for its
    /// pinned values.
    #[test]
    fn slider_notes_are_read() {
        let code = "begin\n  // Twist slider[-1, 0.25, 1]\n  x := x; // Spike  slider[0,2,5] the spikes\n  // not a note: slider[1,2]\n  // 9bad slider[0,1,2]\nend;";
        assert_eq!(slider_notes(code), [("Twist".to_string(), -1.0, 0.25, 1.0), ("Spike".to_string(), 0.0, 2.0, 5.0)]);
        let notes = slider_notes(&all_steps().code());
        let names: Vec<&str> = notes.iter().map(|n| n.0.as_str()).collect();
        assert_eq!(names, ["Box_size", "Scale", "Menger_scale"]);
        assert_eq!(notes[0], ("Box_size".to_string(), 0.1, 1.0, 3.0));
    }
}
