//! MutaGen (mutagen/MutaGen.pas, MutaGenGUI.pas): random variations of a
//! parameter set.  A generation is a family tree of 15 parameter sets: the
//! parent (1), its two children (1.1, 1.2), four grandchildren and eight
//! great-grandchildren, each a mutation of its parent.  A mutation is a
//! random choice of operations: add, replace or remove a hybrid formula,
//! change formula options, switch julia mode and its constant, change the
//! iteration counts.  Each child is "probed" first: up to 9 candidates are
//! rendered as tiny images, and the one that shows the most structure
//! (edge coverage) while differing enough from the parent is kept.  Picking
//! a set and mutating again breeds the next generation.

use crate::formulas::Formula;
use crate::scene::{FormulaEntry, Scene};
use std::sync::OnceLock;

/// `TMutationConfig` with MB3D's defaults.
#[derive(Clone, Debug)]
pub struct MutationConfig {
    pub formula_weight: f64,
    pub params_weight: f64,
    pub params_strength: f64,
    pub julia_weight: f64,
    pub julia_strength: f64,
    pub iterations_weight: f64,
    pub iterations_strength: f64,
    /// not in MB3D (0 by default, as there): the looks of a variation, see
    /// [`mutate_looks`].  The surface colours,
    pub colours_weight: f64,
    pub colours_strength: f64,
    /// the lights and the ambient light,
    pub lights_weight: f64,
    pub lights_strength: f64,
    /// the fog and the background colours
    pub fog_weight: f64,
    pub fog_strength: f64,
    pub probing: bool,
    pub probe_width: usize,
    pub probe_height: usize,
    pub probe_max: usize,
    pub probe_min_coverage: f64,
}

impl Default for MutationConfig {
    fn default() -> Self {
        MutationConfig {
            formula_weight: 0.75,
            params_weight: 1.0,
            params_strength: 1.0,
            julia_weight: 0.5,
            julia_strength: 1.0,
            iterations_weight: 0.5,
            iterations_strength: 1.0,
            colours_weight: 0.0,
            colours_strength: 1.0,
            lights_weight: 0.0,
            lights_strength: 1.0,
            fog_weight: 0.0,
            fog_strength: 1.0,
            probing: true,
            probe_width: 40,
            probe_height: 32,
            probe_max: 9,
            probe_min_coverage: 0.32,
        }
    }
}

/// A small random generator (MB3D uses Delphi's `Random`).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }

    /// Seeded from the clock.
    pub fn from_time() -> Rng {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Rng::new(t)
    }

    /// 0 <= x < 1
    pub fn f64(&mut self) -> f64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// `NextRandomInt`: 0 <= i < max
    pub fn int(&mut self, max: usize) -> usize {
        ((max as f64 * self.f64()) as usize).min(max.saturating_sub(1))
    }
}

/// Formula families (`TFormulaCategory`), from the DE option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    D3,
    D3a,
    D4,
    D4a,
    Ads,
    Difs,
    DifsA,
}

/// `TFormulaNamesLoader.AddFormulaName`
pub fn category_of_de(de: i32) -> Category {
    match de {
        2 | 11 => Category::D3a,
        4 => Category::D4,
        5 | 6 => Category::D4a,
        -1 | -2 => Category::Ads,
        20 => Category::Difs,
        21 | 22 => Category::DifsA,
        _ => Category::D3,
    }
}

/// All formulas with their categories: the built-in ones and the `.m3f`
/// files of the formula folders (`TFormulaNamesLoader.LoadFormulas`).
pub fn formula_names() -> &'static [(String, Category)] {
    static N: OnceLock<Vec<(String, Category)>> = OnceLock::new();
    N.get_or_init(|| {
        let mut v: Vec<(String, Category)> = Formula::all_names()
            .iter()
            .map(|n| {
                let f = Formula::default_for(n).unwrap();
                (n.to_string(), category_of_de(f.de_option()))
            })
            .collect();
        for name in crate::formulas::list_custom() {
            if let Ok(def) = crate::formulas::load_custom(&name) {
                // [SOURCE] formulas cannot run here
                if !def.code.is_empty() || def.jit.is_some() {
                    v.push((name, category_of_de(def.de_option)));
                }
            }
        }
        v
    })
}

fn names_of(cat: Category) -> Vec<&'static str> {
    formula_names().iter().filter(|(_, c)| *c == cat).map(|(n, _)| n.as_str()).collect()
}

fn category_of_name(name: &str) -> Category {
    formula_names().iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c).unwrap_or(Category::D3)
}

fn is_empty(s: &Scene, i: usize) -> bool {
    s.formulas.get(i).is_none_or(|f| f.iterations == 0)
}

fn non_empty(s: &Scene) -> Vec<usize> {
    (0..s.formulas.len().min(6)).filter(|&i| !is_empty(s, i)).collect()
}

/// `SetFormulaName`: a formula with its default options in slot `i`
/// (at least one iteration); false if the name cannot be loaded.
fn set_formula(s: &mut Scene, i: usize, name: &str) -> bool {
    let Ok(f) = crate::formulas::lookup(name) else { return false };
    while s.formulas.len() <= i {
        s.formulas.push(FormulaEntry { formula: Formula::default_for("Integer Power").unwrap(), iterations: 0 });
    }
    let its = s.formulas[i].iterations.max(1);
    s.formulas[i] = FormulaEntry { formula: f, iterations: its };
    true
}

/// `Clear` of a formula slot.
fn clear_formula(s: &mut Scene, i: usize) {
    if let Some(f) = s.formulas.get_mut(i) {
        f.iterations = 0;
    }
    while s.formulas.len() > 1 && s.formulas.last().is_some_and(|f| f.iterations == 0) {
        s.formulas.pop();
    }
}

fn is_int_type(t: u8) -> bool {
    matches!(t, 2 | 10 | 20)
}

/// `RandomizeParamValue`
fn randomize_value(old: f64, integer: bool, strength: f64, rng: &mut Rng) -> f64 {
    let delta = if integer {
        let d = (1.0 + rng.f64() * 1.5) * strength;
        if rng.f64() > 0.5 {
            -d
        } else {
            d
        }
    } else if old.abs() > 1e-12 {
        let mag = (old * 0.1).abs().log10();
        (mag + (0.5 + rng.f64())).exp() * (0.5 - rng.f64()) * strength
    } else {
        (0.5 - rng.f64()) * strength
    };
    let v = old + delta;
    if integer {
        v.round()
    } else {
        v
    }
}

/// The range an integer option's name states, as formula authors write
/// it: `Mode (0..2)`, `0...3`, `0 to 3`, `0-1`, `(0,1)`, `(1 or 2)`,
/// `max 1000`, `<32`, `Integer 2+`; `None` for a name without one
/// (`Rotation 1 power`, `Index1`, `DoorPeriod (0 OFF)`).
fn name_range(name: &str) -> Option<(Option<f64>, Option<f64>)> {
    let c: Vec<char> = name.chars().collect();
    let word = |i: usize| c.get(i).is_some_and(|ch| ch.is_alphanumeric() || *ch == '_');
    // the whole numbers of the name (not part of a word as in Rot2, 1st, 3D)
    let mut nums: Vec<(usize, usize, f64)> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_ascii_digit() && (i == 0 || !word(i - 1)) {
            let mut j = i;
            while j < c.len() && c[j].is_ascii_digit() {
                j += 1;
            }
            if !word(j) {
                // a minus sign, unless it joins two numbers (0-1)
                let neg = i > 0 && c[i - 1] == '-' && (i < 2 || !c[i - 2].is_ascii_digit() && !c[i - 2].is_whitespace());
                let start = if neg { i - 1 } else { i };
                let v: f64 = c[i..j].iter().collect::<String>().parse().unwrap_or(0.0);
                nums.push((start, j, if neg { -v } else { v }));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let text = |a: usize, b: usize| c[a..b].iter().collect::<String>().trim().to_lowercase();
    for w in nums.windows(2) {
        let ((_, e, a), (s, _, b)) = (w[0], w[1]);
        if matches!(text(e, s).as_str(), ".." | "..." | "to" | "-" | "–" | "," | "or") {
            return Some((Some(a.min(b)), Some(a.max(b))));
        }
    }
    for &(s, e, v) in &nums {
        let before = text(0, s);
        if before.ends_with("max") {
            return Some((None, Some(v)));
        }
        if before.ends_with('<') {
            return Some((None, Some(v - 1.0)));
        }
        if c.get(e) == Some(&'+') {
            return Some((Some(v), None));
        }
    }
    None
}

/// A changed integer kept within the range its option's name states, when
/// the old value was within it (a value set outside on purpose stays free).
fn keep_in_name_range(name: &str, old: f64, v: f64) -> f64 {
    let Some((lo, hi)) = name_range(name) else { return v };
    let (lo, hi) = (lo.unwrap_or(f64::NEG_INFINITY), hi.unwrap_or(f64::INFINITY));
    if (lo..=hi).contains(&old) { v.clamp(lo, hi) } else { v }
}

/// `TModifySingleParamMutation`
fn modify_params(s: &mut Scene, strength: f64, rng: &mut Rng) {
    let with_params: Vec<usize> = non_empty(s).into_iter().filter(|&i| !s.formulas[i].formula.options().is_empty()).collect();
    if with_params.is_empty() {
        return;
    }
    let i = with_params[rng.int(with_params.len())];
    let f = &mut s.formulas[i].formula;
    let n = f.options().len();
    let types = f.option_types();
    // one change, more for more options and higher strengths
    let mut changes = 1;
    for (k, th) in [(2, 0.25), (3, 0.5), (4, 0.75), (5, 1.0), (6, 1.25), (7, 1.5), (8, 1.75)] {
        if n > k && strength > th {
            changes += 1;
        }
    }
    for _ in 0..changes {
        let p = rng.int(n);
        let opts = f.options();
        let integer = types.get(p).is_some_and(|&t| is_int_type(t));
        let mut v = randomize_value(opts[p].1, integer, strength, rng);
        // MB3D left an integer anywhere (a mode of 0..3 at 7, a power of
        // 2+ at 0): the formulas' own ranges, from their names
        if integer {
            v = keep_in_name_range(&opts[p].0, opts[p].1, v);
        }
        set_option_at(f, p, v);
    }
}

fn set_option_at(f: &mut Formula, p: usize, v: f64) {
    match f {
        Formula::Custom(c) => {
            if let Some(x) = c.values.get_mut(p) {
                *x = v;
            }
        }
        _ => {
            if let Some((name, _)) = f.options().into_iter().nth(p) {
                let _ = f.set_option(&name, v);
            }
        }
    }
}

fn has_category(s: &Scene, cats: &[Category]) -> bool {
    non_empty(s).iter().any(|&i| cats.contains(&category_of_name(&s.formulas[i].formula.name())))
}

/// `GuessFormulaCategory`
fn guess_category(i: usize, s: &Scene, rng: &mut Rng) -> Category {
    // MB3D picks with NextRandomInt(High(...)), so the last entry never comes
    let pick = |cats: &[Category], rng: &mut Rng| cats[rng.int(cats.len() - 1)];
    if has_category(s, &[Category::Difs, Category::DifsA]) {
        if i > 0 {
            pick(&[Category::Difs, Category::DifsA], rng)
        } else {
            Category::Difs
        }
    } else if has_category(s, &[Category::D4, Category::D4a]) {
        if i > 0 {
            pick(&[Category::D4, Category::D4a], rng)
        } else {
            Category::D4
        }
    } else if has_category(s, &[Category::D3, Category::D3a, Category::Ads]) && i > 0 {
        pick(&[Category::D3, Category::Ads, Category::D3a], rng)
    } else {
        Category::D3
    }
}

/// `TAddFormulaMutation`: a formula in the first empty slot.
fn add_formula(s: &mut Scene, rng: &mut Rng) {
    if let Some(i) = (0..6).find(|&i| is_empty(s, i)) {
        let names = names_of(guess_category(i, s, rng));
        if !names.is_empty() {
            for _ in 0..25 {
                let n = names[rng.int(names.len())];
                if !n.starts_with('_') {
                    set_formula(s, i, n);
                    break;
                }
            }
        }
    }
}

/// `TReplaceFormulaMutation`: the first formula by another of its family.
fn replace_formula(s: &mut Scene, rng: &mut Rng) {
    if let Some(&i) = non_empty(s).first() {
        let old = s.formulas[i].formula.name();
        let names = names_of(category_of_name(&old));
        if names.is_empty() {
            return;
        }
        for _ in 0..24 {
            let n = names[rng.int(names.len())];
            if !n.eq_ignore_ascii_case(&old) && n.starts_with('_') == old.starts_with('_') {
                set_formula(s, i, n);
                break;
            }
        }
    }
}

/// `TRemoveFormulaMutation`: only with more than 3 or 4 formulas; helper
/// formulas (`_name`) and the "add" families go first.
fn remove_formula(s: &mut Scene, rng: &mut Rng) {
    let n = non_empty(s).len();
    if !(n > 4 || (n > 3 && rng.f64() > 0.5)) {
        return;
    }
    use Category::*;
    for pass in 0..2 {
        for cat in [DifsA, D4a, D3a, Ads, Difs, D4, D3] {
            let mut idx: Vec<usize> = non_empty(s).into_iter().filter(|&i| category_of_name(&s.formulas[i].formula.name()) == cat).collect();
            if pass == 0 {
                idx.retain(|&i| s.formulas[i].formula.name().starts_with('_'));
            }
            if !idx.is_empty() {
                let i = idx[rng.int(idx.len())];
                clear_formula(s, i);
                return;
            }
        }
    }
}

/// `TModifyJuliaModeMutation`
fn modify_julia(s: &mut Scene, strength: f64, rng: &mut Rng) {
    const SCALE: f64 = 1.5;
    s.julia = rng.f64() > 0.25;
    if s.julia {
        let r = |rng: &mut Rng| strength * (0.5 - rng.f64()) * SCALE;
        for (k, th) in [(0, 0.5), (1, 0.5), (2, 0.5), (3, 0.75)] {
            if rng.f64() > th {
                s.julia_c[k] = r(rng);
            }
        }
        if s.julia_c[..3].iter().all(|v| v.abs() < 1e-12) {
            let k = if rng.f64() > 0.5 {
                if rng.f64() > 0.5 {
                    0
                } else {
                    2
                }
            } else if rng.f64() > 0.5 {
                1
            } else {
                3
            };
            s.julia_c[k] = r(rng);
        }
    } else {
        s.julia_c = [0.0; 4];
    }
}

/// `TModifyIterationCountMutation`
fn modify_iterations(s: &mut Scene, strength: f64, rng: &mut Rng) {
    let idx = non_empty(s);
    if idx.len() < 2 {
        return;
    }
    let passes = 1 + (strength > 0.5) as usize + (strength > 1.0) as usize + (strength > 1.5) as usize;
    for &i in &idx {
        s.formulas[i].iterations = 1;
    }
    for _ in 0..passes {
        let i = idx[rng.int(idx.len())];
        s.formulas[i].iterations = 1 + rng.int((2.0 + 2.0 * strength).round() as usize) as i32;
    }
}

/// `TMutaGenFrm.MutateParams` with `TMutationCreator.CreateMutations`.
pub fn mutate(cfg: &MutationConfig, s: &Scene, rng: &mut Rng) -> Scene {
    let mut r = s.clone();
    r.light_blend = None;
    if cfg.formula_weight > rng.f64() {
        add_formula(&mut r, rng);
        replace_formula(&mut r, rng);
        remove_formula(&mut r, rng);
    }
    if cfg.params_weight > rng.f64() {
        modify_params(&mut r, cfg.params_strength, rng);
    }
    if cfg.julia_weight > rng.f64() {
        modify_julia(&mut r, cfg.julia_strength, rng);
    }
    if cfg.iterations_weight > rng.f64() {
        modify_iterations(&mut r, cfg.iterations_strength, rng);
    }
    r
}

impl MutationConfig {
    /// A mutation can change the shape (MB3D's kinds of mutation).
    fn changes_shape(&self) -> bool {
        self.formula_weight > 0.0 || self.params_weight > 0.0 || self.julia_weight > 0.0 || self.iterations_weight > 0.0
    }
}

/// A colour with its hue turned by `turn` degrees, its saturation
/// multiplied by `sat` and its brightness by `val` (black and grey keep
/// having no colour).
fn recolour(c: [u8; 3], turn: f64, sat: f64, val: f64) -> [u8; 3] {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= 0.0 { 0.0 } else { (d / max * sat).clamp(0.0, 1.0) };
    let v = (max * val).clamp(0.0, 1.0);
    let h = (h + turn).rem_euclid(360.0) / 60.0;
    let (c, x) = (v * s, v * s * (1.0 - (h.rem_euclid(2.0) - 1.0).abs()));
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|u| ((u + v - c) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// -1 <= x < 1
fn spread(rng: &mut Rng) -> f64 {
    1.0 - 2.0 * rng.f64()
}

/// The surface colours (not in MB3D): the palette's hues turned together
/// (up to a third of the colour circle at strength 1) and each a little by
/// itself, more or less saturated, sometimes the colours passed along the
/// palette; the interior colours turn with them.
fn modify_colours(s: &mut Scene, strength: f64, rng: &mut Rng) {
    let l = &mut s.lighting;
    let turn = 120.0 * strength * spread(rng);
    let sat = (0.35 * strength * spread(rng)).exp();
    for c in l.palette.iter_mut() {
        let own = turn + 15.0 * strength * spread(rng);
        c.diffuse = recolour(c.diffuse, own, sat, 1.0);
        c.specular = recolour(c.specular, own, sat, 1.0);
    }
    for c in l.interior.iter_mut() {
        c.1 = recolour(c.1, turn, sat, 1.0);
    }
    if rng.f64() < 0.3 * strength.min(2.0) {
        // (the positions stay: the colours move along them)
        let k = 1 + rng.int(l.palette.len() - 1);
        let cols: Vec<([u8; 3], [u8; 3])> = l.palette.iter().map(|c| (c.diffuse, c.specular)).collect();
        for (i, c) in l.palette.iter_mut().enumerate() {
            (c.diffuse, c.specular) = cols[(i + k) % cols.len()];
        }
    }
}

/// The lights (not in MB3D): every light that is on turns (up to about 35
/// degrees at strength 1; a positional light and a light map stay where
/// they are), gets brighter or darker and changes its hue a little; the
/// ambient colours change their hue with them.
fn modify_lights(s: &mut Scene, strength: f64, rng: &mut Rng) {
    let l = &mut s.lighting;
    for light in l.lights.iter_mut().filter(|x| x.on) {
        if !light.positional && light.map == 0 {
            light.x_angle += 0.6 * strength * spread(rng);
            light.y_angle = (light.y_angle + 0.4 * strength * spread(rng)).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        }
        light.amplitude = (light.amplitude as f64 * (0.3 * strength * spread(rng)).exp()) as f32;
        light.color = recolour(light.color, 40.0 * strength * spread(rng), 1.0, 1.0);
    }
    let turn = 40.0 * strength * spread(rng);
    l.amb_top = recolour(l.amb_top, turn, 1.0, 1.0);
    l.amb_bottom = recolour(l.amb_bottom, turn, 1.0, 1.0);
}

/// The fog and the background (not in MB3D): the background (depth fog)
/// colours and the dynamic fog's colours turn their hue and get brighter
/// or darker, the amounts of both fogs go up or down (a dynamic fog that
/// is off stays off).
fn modify_fog(s: &mut Scene, strength: f64, rng: &mut Rng) {
    let l = &mut s.lighting;
    let (turn, val) = (120.0 * strength * spread(rng), (0.3 * strength * spread(rng)).exp());
    l.depth_col = recolour(l.depth_col, turn, 1.0, val);
    l.depth_col2 = recolour(l.depth_col2, turn, 1.0, val);
    let (turn, val) = (120.0 * strength * spread(rng), (0.3 * strength * spread(rng)).exp());
    l.dyn_fog_col = recolour(l.dyn_fog_col, turn, 1.0, val);
    l.dyn_fog_col2 = recolour(l.dyn_fog_col2, turn, 1.0, val);
    // (the Lighting window's sliders: depth fog 0..240, dynamic fog 0..159
    // with 53 = off)
    l.depth_fog = (l.depth_fog as f64 + 25.0 * strength * spread(rng)).clamp(0.0, 240.0).round() as f32;
    if l.dyn_fog != 53.0 {
        let v = (l.dyn_fog as f64 + 15.0 * strength * spread(rng)).clamp(0.0, 159.0).round();
        l.dyn_fog = if v == 53.0 { 54.0 } else { v as f32 };
    }
}

/// The looks of a variation (not in MB3D, which varies the shape only):
/// the surface colours, the lights, the fog and background, each with its
/// weight and strength as the shape's mutations.  A weight of 0 takes no
/// random number, so the shapes of a seed stay the same without them.
pub fn mutate_looks(cfg: &MutationConfig, s: &mut Scene, rng: &mut Rng) {
    if cfg.colours_weight > 0.0 && cfg.colours_weight > rng.f64() {
        modify_colours(s, cfg.colours_strength, rng);
    }
    if cfg.lights_weight > 0.0 && cfg.lights_weight > rng.f64() {
        modify_lights(s, cfg.lights_strength, rng);
    }
    if cfg.fog_weight > 0.0 && cfg.fog_weight > rng.f64() {
        modify_fog(s, cfg.fog_strength, rng);
    }
}

/// `TPreviewRenderer.RenderPreview`: an image of at most `w` x `h` pixels
/// (aspect kept, DE stop scaled), without volumetric light; `blank`
/// removes background picture, depth and fog colours (probing images).
pub fn preview(s: &Scene, w: usize, h: usize, blank: bool, threads: usize) -> Result<(Vec<u8>, usize, usize), String> {
    preview_cancellable(s, w, h, blank, threads, &|| false)
}

/// [`preview`] that stops (`Err("cancelled")`) as soon as `cancel`
/// returns true: a file preview nobody waits for any more.
pub fn preview_cancellable(s: &Scene, w: usize, h: usize, blank: bool, threads: usize, cancel: &(dyn Fn() -> bool + Sync)) -> Result<(Vec<u8>, usize, usize), String> {
    let mut p = s.clone();
    p.tiling = None;
    p.calc_rect = None;
    p.light_blend = None;
    p.vol_light = None;
    p.z_step_div = 0.5;
    p.raystep_limiter = 1.0;
    if threads > 0 {
        p.threads = threads;
    }
    if blank {
        let l = &mut p.lighting;
        l.bg_image.clear();
        l.depth_col = [0; 3];
        l.depth_col2 = [0; 3];
        l.dyn_fog_col = [0; 3];
        l.dyn_fog_col2 = [0; 3];
    }
    let d = (h as f64 / p.height.max(1) as f64).min(w as f64 / p.width.max(1) as f64);
    let (pw, ph) = (((p.width as f64 * d).round() as i32).max(2), ((p.height as f64 * d).round() as i32).max(2));
    let f = pw as f64 / p.width.max(1) as f64;
    p.width = pw;
    p.height = ph;
    p.de_stop = (p.de_stop * f).max(0.001);
    if let Some(dof) = p.dof.as_mut() {
        dof.clip_r = (dof.clip_r * f as f32).max(0.1);
    }
    // on the CPU: the mutations bring ever new formula combinations, and
    // compiling a shader for each takes seconds for a tiny image
    #[cfg(feature = "gpu")]
    let was = crate::gpu::cpu_in_thread(true);
    let r = crate::render::calculate_cancellable(&p, &|_, _| {}, cancel).and_then(|(cp, g)| crate::render::paint_cancellable(&p, &cp, &g, cancel));
    #[cfg(feature = "gpu")]
    crate::gpu::cpu_in_thread(was);
    Ok((r?, pw as usize, ph as usize))
}

/// `CalcFilteredCoverage`: share of pixels with a strong horizontal edge
/// (Sobel filter, luminance > 20); 0 without an image (a failed preview).
pub fn filtered_coverage(rgb: &[u8], w: usize, h: usize) -> f64 {
    if w < 3 || h < 3 || rgb.len() < w * h * 3 {
        return 0.0;
    }
    let px = |x: usize, y: usize, c: usize| rgb[(y * w + x) * 3 + c] as f64;
    let mut n = 0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let f = |c| -px(x - 1, y - 1, c) + px(x + 1, y - 1, c) - 2.0 * px(x - 1, y, c) + 2.0 * px(x + 1, y, c) - px(x - 1, y + 1, c) + px(x + 1, y + 1, c);
            if 0.299 * f(0) + 0.587 * f(1) + 0.114 * f(2) > 20.0 {
                n += 1;
            }
        }
    }
    n as f64 / ((h - 2) * (w - 2)) as f64
}

/// `CalcDiffCoverage`: share of pixels that differ from the other image.
pub fn diff_coverage(a: &[u8], b: &[u8]) -> f64 {
    let t = [5.0 * 0.299, 5.0 * 0.587, 5.0 * 0.114];
    let n = a.len().min(b.len()) / 3;
    if n == 0 {
        return 1.0;
    }
    let mut c = 0;
    for i in 0..n {
        if (0..3).any(|k| (a[i * 3 + k] as f64 - b[i * 3 + k] as f64).abs() > t[k]) {
            c += 1;
        }
    }
    c as f64 / n as f64
}

/// A parameter set of a generation with its probing image.
#[derive(Clone, Debug)]
pub struct Member {
    pub scene: Scene,
    pub probe: Vec<u8>,
    pub coverage: f64,
}

/// The family tree: label and parent index (`CreatePanelList`), in the order
/// MB3D calculates them.
pub const TREE: [(&str, Option<usize>); 15] = [
    ("1", None),
    ("1.1", Some(0)),
    ("1.2", Some(0)),
    ("1.1.1", Some(1)),
    ("1.2.1", Some(2)),
    ("1.1.2", Some(1)),
    ("1.2.2", Some(2)),
    ("1.1.1.1", Some(3)),
    ("1.1.2.1", Some(5)),
    ("1.2.1.1", Some(4)),
    ("1.2.2.1", Some(6)),
    ("1.1.1.2", Some(3)),
    ("1.1.2.2", Some(5)),
    ("1.2.1.2", Some(4)),
    ("1.2.2.2", Some(6)),
];

/// `CreateMutation` for one child: probes up to `probe_max` mutations of the
/// parent and keeps the one with the most structure among those that
/// differ enough from the parent.
pub fn breed(cfg: &MutationConfig, parent: &Member, rng: &mut Rng, threads: usize) -> Result<Member, String> {
    if !cfg.probing {
        let mut s = mutate(cfg, &parent.scene, rng);
        mutate_looks(cfg, &mut s, rng);
        return Ok(Member { scene: s, probe: Vec::new(), coverage: 0.0 });
    }
    if !cfg.changes_shape() {
        // only the looks vary: the probing judges shapes (its pictures
        // have no fog or background), nine equal ones would be made
        let mut m = Member { scene: mutate(cfg, &parent.scene, rng), probe: parent.probe.clone(), coverage: parent.coverage };
        mutate_looks(cfg, &mut m.scene, rng);
        return Ok(m);
    }
    let mut valid: Vec<Member> = Vec::new();
    let mut invalid: Vec<Member> = Vec::new();
    for _ in 0..cfg.probe_max.max(1) {
        let s = mutate(cfg, &parent.scene, rng);
        // a mutation that cannot be calculated counts as empty
        let (img, _, _) = preview(&s, cfg.probe_width, cfg.probe_height, true, threads)
            .unwrap_or_else(|_| (vec![0; parent.probe.len()], 0, 0));
        let (pw, ph) = probe_size(&s, cfg);
        let coverage = filtered_coverage(&img, pw, ph);
        let diff = diff_coverage(&img, &parent.probe);
        let m = Member { scene: s, probe: img, coverage };
        // AddProbedParam compares the difference with the coverage minimum
        if diff >= cfg.probe_min_coverage {
            valid.push(m);
        } else {
            invalid.push(m);
        }
        if valid.iter().any(|m| m.coverage >= cfg.probe_min_coverage) {
            break;
        }
    }
    let best = |v: Vec<Member>| v.into_iter().max_by(|a, b| a.coverage.partial_cmp(&b.coverage).unwrap_or(std::cmp::Ordering::Equal));
    // the looks after the probing chose the shape (it judges shapes)
    let mut m = best(valid).or_else(|| best(invalid)).ok_or_else(|| "no mutation".to_string())?;
    mutate_looks(cfg, &mut m.scene, rng);
    Ok(m)
}

fn probe_size(s: &Scene, cfg: &MutationConfig) -> (usize, usize) {
    let d = (cfg.probe_height as f64 / s.height.max(1) as f64).min(cfg.probe_width as f64 / s.width.max(1) as f64);
    (((s.width as f64 * d).round() as usize).max(2), ((s.height as f64 * d).round() as usize).max(2))
}

/// The parent of a generation (`CreateInitialSet`).
pub fn root(cfg: &MutationConfig, s: &Scene, threads: usize) -> Member {
    let probe = if cfg.probing {
        preview(s, cfg.probe_width, cfg.probe_height, true, threads).map(|r| r.0).unwrap_or_default()
    } else {
        Vec::new()
    };
    let (pw, ph) = probe_size(s, cfg);
    let coverage = filtered_coverage(&probe, pw, ph);
    Member { scene: s.clone(), probe, coverage }
}

/// A whole generation (15 members, `TREE` order); `progress(done, 15)`
/// after each member, `cancel` checked between them.
pub fn generation(
    cfg: &MutationConfig,
    parent: &Scene,
    rng: &mut Rng,
    threads: usize,
    progress: &mut dyn FnMut(usize, &Member),
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<Member>, String> {
    let mut out: Vec<Member> = Vec::with_capacity(TREE.len());
    for (i, (_, p)) in TREE.iter().enumerate() {
        if cancel() {
            return Err("cancelled".into());
        }
        let m = match p {
            None => root(cfg, parent, threads),
            Some(p) => breed(cfg, &out[*p], rng, threads)?,
        };
        progress(i + 1, &m);
        out.push(m);
    }
    Ok(out)
}

/// Centres of the members in MB3D's window (`CreatePanelList`), in cells of
/// a 5 x 4 grid.
pub const LAYOUT: [(f64, f64); 15] = [
    (0.0, -1.0),
    (-0.5, 0.0),
    (0.5, 0.0),
    (-1.5, -0.5),
    (1.5, -0.5),
    (-1.5, 0.5),
    (1.5, 0.5),
    (-2.0, -1.5),
    (-2.0, 1.5),
    (1.0, -1.5),
    (1.0, 1.5),
    (-1.0, -1.5),
    (-1.0, 1.5),
    (2.0, -1.5),
    (2.0, 1.5),
];

/// The generation as one picture in MB3D's layout, with lines from the
/// parents to their children.  `imgs`: RGB previews (all `w` x `h`).
pub fn contact_sheet(imgs: &[Vec<u8>], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (cw, ch) = ((w as f64 / 0.9).ceil() as usize, (h as f64 / 0.8).ceil() as usize);
    let (sw, sh) = (cw * 5, ch * 4);
    let mut out = vec![0x26u8; sw * sh * 3];
    let centre = |i: usize| (((LAYOUT[i].0 + 2.5) * cw as f64) as i64, ((LAYOUT[i].1 + 2.0) * ch as f64) as i64);
    let put = |out: &mut Vec<u8>, x: i64, y: i64, c: [u8; 3]| {
        if x >= 0 && y >= 0 && (x as usize) < sw && (y as usize) < sh {
            let o = (y as usize * sw + x as usize) * 3;
            out[o..o + 3].copy_from_slice(&c);
        }
    };
    for (i, (_, p)) in TREE.iter().enumerate() {
        if let Some(p) = p {
            let (a, b) = (centre(*p), centre(i));
            let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
            for k in 0..=n {
                let x = a.0 + (b.0 - a.0) * k / n;
                let y = a.1 + (b.1 - a.1) * k / n;
                put(&mut out, x, y, [0xE0, 0xA2, 0x4A]);
            }
        }
    }
    for (i, img) in imgs.iter().enumerate().take(15) {
        let (cx, cy) = centre(i);
        let (x0, y0) = (cx - w as i64 / 2, cy - h as i64 / 2);
        for y in 0..h {
            for x in 0..w {
                let o = (y * w + x) * 3;
                if o + 3 <= img.len() {
                    put(&mut out, x0 + x as i64, y0 + y as i64, [img[o], img[o + 1], img[o + 2]]);
                }
            }
        }
    }
    (out, sw, sh)
}

/// A short description of a member's formulas (`CreateParamsCaption`).
pub fn caption(s: &Scene) -> String {
    let f: Vec<String> = non_empty(s).iter().map(|&i| format!("{} x{}", s.formulas[i].formula.name(), s.formulas[i].iterations)).collect();
    let mut c = f.join(" + ");
    if s.julia {
        c.push_str(&format!(" | julia {:.2} {:.2} {:.2}", s.julia_c[0], s.julia_c[1], s.julia_c[2]));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_keep_grey_and_turn_back() {
        assert_eq!(recolour([200, 200, 200], 90.0, 2.0, 1.0), [200, 200, 200]);
        assert_eq!(recolour([0, 0, 0], 90.0, 2.0, 2.0), [0, 0, 0]);
        assert_eq!(recolour([255, 0, 0], 120.0, 1.0, 1.0), [0, 255, 0]);
        assert_eq!(recolour([255, 0, 0], -120.0, 1.0, 1.0), [0, 0, 255]);
        for c in [[10, 200, 90], [255, 128, 0], [3, 3, 250], [77, 12, 140]] {
            let back = recolour(recolour(c, 77.0, 1.0, 1.0), -77.0, 1.0, 1.0);
            assert!(c.iter().zip(&back).all(|(a, b)| a.abs_diff(*b) <= 2), "{c:?} {back:?}");
        }
    }

    #[test]
    fn the_looks_vary_only_when_asked_and_leave_the_shape() {
        let s = Scene::preset("Amazing Box").unwrap();
        let shape = |s: &Scene| {
            let mut t = s.clone();
            t.lighting = Scene::preset("Amazing Box").unwrap().lighting;
            t.to_text()
        };
        // weights of 0 (MB3D): the same variation as before, no random
        // number taken
        let cfg = MutationConfig { probing: false, ..Default::default() };
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        let plain = breed(&cfg, &Member { scene: s.clone(), probe: Vec::new(), coverage: 0.0 }, &mut a, 1).unwrap();
        assert_eq!(plain.scene.to_text(), mutate(&cfg, &s, &mut b).to_text());
        assert_eq!(a.f64(), b.f64());
        // only the looks: the shape stays, each area changes its own values
        let none = MutationConfig { formula_weight: 0.0, params_weight: 0.0, julia_weight: 0.0, iterations_weight: 0.0, probing: false, ..Default::default() };
        let parent = Member { scene: s.clone(), probe: Vec::new(), coverage: 0.0 };
        let l0 = &s.lighting;
        let pal = |l: &crate::lighting::Lighting| l.palette.iter().map(|c| (c.diffuse, c.specular)).collect::<Vec<_>>();
        let lights = |l: &crate::lighting::Lighting| l.lights.iter().map(|x| (x.x_angle, x.y_angle, x.amplitude, x.color)).collect::<Vec<_>>();
        let fog = |l: &crate::lighting::Lighting| (l.depth_col, l.depth_col2, l.dyn_fog_col, l.dyn_fog_col2, l.depth_fog, l.dyn_fog);
        let m = breed(&MutationConfig { colours_weight: 1.0, ..none.clone() }, &parent, &mut Rng::new(3), 1).unwrap();
        assert_eq!(shape(&m.scene), shape(&s));
        assert!(pal(&m.scene.lighting) != pal(l0) && lights(&m.scene.lighting) == lights(l0) && fog(&m.scene.lighting) == fog(l0));
        let m = breed(&MutationConfig { lights_weight: 1.0, ..none.clone() }, &parent, &mut Rng::new(3), 1).unwrap();
        assert_eq!(shape(&m.scene), shape(&s));
        assert!(pal(&m.scene.lighting) == pal(l0) && lights(&m.scene.lighting) != lights(l0) && fog(&m.scene.lighting) == fog(l0));
        let m = breed(&MutationConfig { fog_weight: 1.0, ..none.clone() }, &parent, &mut Rng::new(3), 1).unwrap();
        assert_eq!(shape(&m.scene), shape(&s));
        assert!(pal(&m.scene.lighting) == pal(l0) && lights(&m.scene.lighting) == lights(l0) && fog(&m.scene.lighting) != fog(l0));
        // with the probing and no shape mutation: no probe pictures made,
        // the parent's kept
        let probed = Member { scene: s.clone(), probe: vec![1, 2, 3], coverage: 0.5 };
        let m = breed(&MutationConfig { colours_weight: 1.0, probing: true, ..none }, &probed, &mut Rng::new(3), 1).unwrap();
        assert_eq!((m.probe, m.coverage), (vec![1, 2, 3], 0.5));
        assert!(pal(&m.scene.lighting) != pal(l0));
    }

    #[test]
    fn integer_ranges_from_the_option_names() {
        let both = |a: f64, b: f64| Some((Some(a), Some(b)));
        // the forms of the shipped formulas' integer options
        for (name, want) in [
            ("Modes (0 to 3)", both(0.0, 3.0)),
            ("Map channel (0..2)", both(0.0, 2.0)),
            ("AbsX/Do1stSwap 0...3", both(0.0, 3.0)),
            ("Mode 0-1", both(0.0, 1.0)),
            ("Rot2 style (0 - 7)", both(0.0, 7.0)),
            ("Th(args 0-23)", both(0.0, 23.0)),
            ("Flip XZ (0,1)", both(0.0, 1.0)),
            ("FoldMode (1 or 2)", both(1.0, 2.0)),
            ("Integer power 2..9", both(2.0, 9.0)),
            ("Offset (-2..2)", both(-2.0, 2.0)),
            ("#Iterations (max 1000)", Some((None, Some(1000.0)))),
            ("MaxIter (<32)", Some((None, Some(31.0)))),
            ("Sharpness (Integer 2+)", Some((Some(2.0), None))),
            ("Sh. of BallFold (Int 3+)", Some((Some(3.0), None))),
            ("Rotation 1 power", None),
            ("Enable rotation 2", None),
            ("Index1", None),
            ("C-Fold 1st half", None),
            ("DoorPeriod (0 OFF)", None),
            ("Exp3D %", None),
            ("T1_Count", None),
        ] {
            assert_eq!(name_range(name), want, "{name}");
        }
        assert_eq!(keep_in_name_range("Modes (0 to 3)", 3.0, 5.0), 3.0);
        assert_eq!(keep_in_name_range("Sharpness (Integer 2+)", 2.0, -1.0), 2.0);
        // set outside on purpose: left free
        assert_eq!(keep_in_name_range("Modes (0 to 3)", 7.0, 9.0), 9.0);
        assert_eq!(keep_in_name_range("Rotation 1 power", 2.0, -40.0), -40.0);
    }

    #[test]
    fn coverage_of_a_failed_preview() {
        assert_eq!(filtered_coverage(&[], 40, 32), 0.0);
        // a scene the renderer refuses still gives a root member
        let mut s = Scene::preset("Amazing Box").unwrap();
        s.formulas.clear();
        let cfg = MutationConfig { probe_width: 16, probe_height: 12, ..Default::default() };
        assert_eq!(root(&cfg, &s, 1).coverage, 0.0);
    }

    #[test]
    fn rng_range() {
        let mut r = Rng::new(7);
        for _ in 0..1000 {
            let x = r.f64();
            assert!((0.0..1.0).contains(&x));
            assert!(r.int(5) < 5);
        }
    }

    #[test]
    fn mutations_change_something() {
        let s = Scene::preset("Amazing Box").unwrap();
        let cfg = MutationConfig::default();
        let mut rng = Rng::new(42);
        let mut changed = 0;
        for _ in 0..30 {
            let m = mutate(&cfg, &s, &mut rng);
            assert!(!non_empty(&m).is_empty());
            if caption(&m) != caption(&s) || m.formulas[0].formula.options() != s.formulas[0].formula.options() {
                changed += 1;
            }
        }
        assert!(changed > 15, "{changed}");
    }

    #[test]
    fn coverage_measures() {
        let w = 10;
        let flat = vec![100u8; w * w * 3];
        assert_eq!(filtered_coverage(&flat, w, w), 0.0);
        let mut stripes = flat.clone();
        for y in 0..w {
            for x in 0..w {
                // dark-to-bright edges (the filter is one-sided, like MB3D's)
                if x % 4 >= 2 {
                    stripes[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[255, 255, 255]);
                }
            }
        }
        assert!(filtered_coverage(&stripes, w, w) > 0.2, "{}", filtered_coverage(&stripes, w, w));
        assert_eq!(diff_coverage(&flat, &flat), 0.0);
        assert!((diff_coverage(&flat, &stripes) - 0.5).abs() < 0.11);
    }

    #[test]
    fn a_generation() {
        let mut s = Scene::preset("Integer Power").unwrap();
        s.width = 80;
        s.height = 60;
        let cfg = MutationConfig { probe_max: 3, ..Default::default() };
        let mut rng = Rng::new(3);
        let mut n = 0;
        let g = generation(&cfg, &s, &mut rng, 2, &mut |_, _| n += 1, &|| false).unwrap();
        assert_eq!(g.len(), 15);
        assert_eq!(n, 15);
        assert_eq!(caption(&g[0].scene), caption(&s));
        assert!(g.iter().all(|m| m.probe.len() == g[0].probe.len()));
    }
}
