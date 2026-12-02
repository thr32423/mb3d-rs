//! Mesh export (BulbTracer2: ObjectScanner2.pas, BulbTracer2.pas,
//! VertexList.pas, MeshWriter.pas): the distance estimate is sampled on a
//! grid, each grid point gets the weight `1 - sharpness * DE`, and marching
//! cubes builds the surface where the weight is 0.  The triangles are
//! written as OBJ or PLY (as MB3D), binary STL or USDZ, optionally with
//! the palette colours of the surface.
//!
//! Like BulbTracer2, the grid covers a cube of 100 units around the scene
//! middle, `2.2 / (zoom * scale)` scene units wide, turned by its own three
//! angles (not the camera), and the mesh is centred and scaled to size 1.

use crate::sync::Locked;
use crate::calc::{CalcParams, Marcher};
use crate::math::{normalise_matrix_to, Mat3, Vec3};
use crate::mclut::{AMBIGUOUS_CASES, FACES_AMBIGUOUS, FACES_STANDARD};
use crate::scene::Scene;
use std::collections::{HashMap, HashSet};
use std::io::Write;

/// `ZSlices`: the grid space is 0..100 in each direction.
const GRID: f64 = 100.0;

/// The settings of a mesh export (`TBTracer2Header`, the parts used here).
#[derive(Clone, Debug)]
pub struct MeshParams {
    /// Position of the cube in scene units (`XOff`, `YOff`, `ZOff`)
    pub offset: [f64; 3],
    /// Size: the cube is 2.2 / (zoom * scale) wide (`Scale`, default 0.5)
    pub scale: f64,
    /// Rotation of the cube in degrees (`XAngle`, `YAngle`, `ZAngle`)
    pub angles: [f64; 3],
    /// The cube's axes in the scene (rows: its x, y and z, right-handed)
    /// instead of the angles (not in MB3D)
    pub axes: Option<Mat3>,
    /// `SurfaceDetail` ("surface sharpness"): the surface lies where the DE
    /// is 1 / sharpness steps
    pub sharpness: f64,
    /// Grid steps in each direction (`VResolution`)
    pub resolution: usize,
    /// Vertex colours from the palette (`WithColors`)
    pub colors: bool,
    /// The colours are taken on the surface under each vertex, as a
    /// picture's are, instead of between the grid points around it (which
    /// lie off the surface, where the colouring values are others: MB3D's
    /// way, paler and without the picture's pattern)
    pub surface_colors: bool,
    /// Only this part of the cube (grid units 0..100, `TraceXMin` ..)
    pub bounds: [[f64; 2]; 3],
    /// Close the mesh at the bounds (`CloseMesh`)
    pub close: bool,
    /// Taubin smoothing passes afterwards (not used by MB3D's export)
    pub smooth: u32,
    /// drop the pieces (connected parts) smaller than this share of the
    /// largest piece's triangles, in percent; 0 keeps every piece (not
    /// in MB3D: the flying parts the users remove in MeshLab)
    pub islands: f64,
    /// reduce the mesh to this share of its vertices, in percent, by
    /// vertex clustering; 100 (or 0) keeps it as traced (not in MB3D)
    pub decimate: f64,
    /// fewer triangles where the surface is flat: edges collapse while
    /// the surface moves less than about this many grid cells; 0 keeps
    /// every triangle (not in MB3D)
    pub simplify: f64,
}

impl Default for MeshParams {
    fn default() -> Self {
        MeshParams {
            offset: [0.0; 3],
            scale: 0.5,
            angles: [0.0; 3],
            axes: None,
            sharpness: 0.5,
            resolution: 128,
            colors: false,
            surface_colors: false,
            bounds: [[0.0, GRID]; 3],
            close: false,
            smooth: 0,
            islands: 0.0,
            decimate: 100.0,
            simplify: 0.0,
        }
    }
}

/// A triangle mesh.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// per vertex: red, green, blue (0..1) and the palette position
    pub colors: Option<Vec<[f32; 4]>>,
    /// per vertex: how open the surface is around it (0 in a deep
    /// crevice, 1 in the open: the light the room gives it), with
    /// `surface_colors`
    pub shade: Option<Vec<f32>>,
}

/// One grid sample: weight and colour.
#[derive(Clone, Copy, Default)]
struct Sample {
    w: f32,
    col: [f32; 4],
}

/// The sampling of the grid (`TObjectScanner2.Init`, `CalculateDistance`).
pub struct Sampler {
    p: CalcParams,
    lv: Option<crate::lighting::LightVals>,
    /// rows: scene vector per grid unit in x, y, z
    m: Mat3,
    origin: Vec3,
    /// a grid unit in scene units
    unit: f64,
    /// colours at the grid points (not with `surface_colors`)
    grid_colors: bool,
    /// how near the surface its colour is taken (steps): where the
    /// rays of the scene's picture stop
    color_stop: f64,
}

impl Sampler {
    pub fn new(sc: &Scene, mp: &MeshParams) -> Result<Sampler, String> {
        // VHeader: CalcImageSize makes it ZSlices x ZSlices pixels
        let mut s = sc.clone();
        // (the fractal alone, without the ground plane)
        s.ground = None;
        s.width = GRID as i32;
        s.height = GRID as i32;
        s.tiling = None;
        s.calc_rect = None;
        s.light_blend = None;
        // CalcDE returns at least DEstop / 4: inside points get the weight
        // 1 - sharpness * DEstop / 4.  With a high sharpness nothing would be
        // inside (MB3D then finds no surface); the DE stop is lowered so
        // that inside points keep the weight 0.5.
        if let Some(d) = de_stop_for(sc, mp) {
            s.de_stop = d;
        }
        let p = CalcParams::new(&s)?;
        let d = 2.2 / (sc.zoom * mp.scale.max(1e-12) * (GRID - 1.0));
        let r = mp.axes.unwrap_or_else(|| crate::math::build_rot_matrix(mp.angles[0].to_radians(), mp.angles[1].to_radians(), mp.angles[2].to_radians()));
        let m = normalise_matrix_to(d, &r);
        let mut origin = sc.mid;
        let f = [-GRID * 0.5 + mp.offset[0] / d, -GRID * 0.5 + mp.offset[1] / d, -GRID * 0.5 + mp.offset[2] / d];
        for (k, fk) in f.iter().enumerate() {
            for c in 0..3 {
                origin[c] += m[k][c] * fk;
            }
        }
        let lv = mp.colors.then(|| {
            let l = &s.lighting;
            crate::lighting::LightVals::new(l, s.z_step_div, s.dfog_on_it, s.z_end - s.z_start, s.step_width(), s.width, 1.0)
        });
        let color_stop = (sc.de_stop * sc.step_width() / p.step_width.max(1e-300)).clamp(0.02, (p.de_stop as f64).max(0.02));
        Ok(Sampler { p, lv, m, origin, unit: d, grid_colors: mp.colors && !mp.surface_colors, color_stop })
    }

    /// A marcher for [`Sampler::de`].
    pub fn marcher(&self) -> Marcher<'_> {
        Marcher::new(&self.p, 1)
    }

    /// The distance estimate at a grid point (in grid steps of the trace).
    pub fn de(&self, m: &mut Marcher, x: f64, y: f64, z: f64) -> f64 {
        m.de_at_point(self.pos(x, y, z), false)
    }

    /// Scene position of a grid point.
    pub fn pos(&self, x: f64, y: f64, z: f64) -> Vec3 {
        let mut q = self.origin;
        for c in 0..3 {
            q[c] += self.m[0][c] * x + self.m[1][c] * y + self.m[2][c] * z;
        }
        q
    }

    fn sample(&self, m: &mut Marcher, x: f64, y: f64, z: f64, sharpness: f64) -> Sample {
        let de = m.de_at_point(self.pos(x, y, z), self.grid_colors);
        let w = (1.0 - sharpness * de) as f32;
        let col = match self.lv.as_ref().filter(|_| self.grid_colors) {
            Some(lv) => {
                let (si, ot) = m.color_values(de);
                let (c, idx) = lv.palette_color(si, ot);
                [c[0], c[1], c[2], idx]
            }
            None => [0.0; 4],
        };
        Sample { w, col }
    }
}

impl Sampler {
    /// Distance estimate steps in a grid unit.
    pub fn steps_per_unit(&self) -> f64 {
        self.unit / self.p.step_width.max(1e-300)
    }

    /// The colour of the surface under a grid position `at` with the
    /// outward `normal`, as a picture has it: the way down is walked by
    /// the distance estimate until the surface is as near as a picture's
    /// rays stop at it, and the nearest place still outside the object
    /// gives the colour.
    fn surface_color(&self, m: &mut Marcher, at: [f32; 3], normal: [f32; 3]) -> ([f32; 4], [f64; 3]) {
        let Some(lv) = &self.lv else { return ([0.0; 4], at.map(|v| v as f64)) };
        let per_step = 1.0 / self.steps_per_unit();
        let stop = self.color_stop;
        m.ms_de_stop = stop as f32;
        let mut q = at.map(|v| v as f64);
        let mut col = None;
        // the last move towards the object (steps)
        let mut moved = 0f64;
        for _ in 0..16 {
            let de = m.de_at_point(self.pos(q[0], q[1], q[2]), true);
            let (si, ot, inside) = m.surface_color_values(de);
            let go = if inside {
                // out again: half the last move back (a vertex inside the
                // object: out along the normal)
                if moved == 0.0 { -2.0 * stop } else { -0.5 * moved }
            } else {
                let (c, idx) = lv.palette_color(si, ot);
                col = Some([c[0], c[1], c[2], idx]);
                if de <= stop * 1.25 {
                    break;
                }
                (de - stop) * 0.9
            };
            if go.abs() < stop * 0.1 {
                break;
            }
            for k in 0..3 {
                q[k] -= normal[k] as f64 * go * per_step;
            }
            moved = go.abs();
        }
        match col {
            Some(c) => (c, q),
            None => {
                let q = at.map(|v| v as f64);
                let de = m.de_at_point(self.pos(q[0], q[1], q[2]), true);
                let (si, ot, _) = m.surface_color_values(de);
                let (c, idx) = lv.palette_color(si, ot);
                ([c[0], c[1], c[2], idx], q)
            }
        }
    }

    /// How open the surface at the grid position `at` (outward `normal`)
    /// is: the distance estimate at growing distances along the normal,
    /// against the distance itself (where something is nearer than the
    /// way out, the place lies in a crevice).  From half a grid unit to
    /// a sixth of the grid: the fine folds and the big hollows.
    fn openness(&self, m: &mut Marcher, at: [f64; 3], normal: [f32; 3]) -> f32 {
        let per_unit = self.steps_per_unit();
        let (mut occ, mut all) = (0.0, 0.0);
        let mut weight = 1.0;
        let mut d = 0.5;
        while d < 17.0 {
            let q = [0, 1, 2].map(|k| at[k] + normal[k] as f64 * d);
            let de = m.de_at_point(self.pos(q[0], q[1], q[2]), false) / per_unit;
            occ += weight * ((d - de) / d).clamp(0.0, 1.0);
            all += weight;
            weight *= 0.75;
            d *= 2.0;
        }
        (1.0 - 1.6 * occ / all).clamp(0.0, 1.0) as f32
    }
}

/// The DE stop the trace uses instead of the scene's, if the sharpness is
/// too high for it (see [`Sampler::new`]).
pub fn de_stop_for(sc: &Scene, mp: &MeshParams) -> Option<f64> {
    (mp.sharpness * sc.de_stop * 0.25 > 0.5).then(|| 2.0 / mp.sharpness.max(1e-9))
}

/// A corner or edge point of a cube (`TMCVertex`).
#[derive(Clone, Copy, Default)]
struct McVertex {
    pos: [f64; 3],
    w: f32,
    col: [f32; 4],
}

/// `ComputeEdgePoint`
fn edge_point(v1: &McVertex, v2: &McVertex) -> McVertex {
    let t = v2.w - v1.w;
    if t != 0.0 {
        let s = (0.0 - v1.w) / t;
        if (0.0..=1.0).contains(&s) {
            let s64 = s as f64;
            let mut e = McVertex::default();
            for c in 0..3 {
                e.pos[c] = v1.pos[c] + (v2.pos[c] - v1.pos[c]) * s64;
            }
            for c in 0..4 {
                e.col[c] = (v2.col[c] - v1.col[c]) * s + v1.col[c];
            }
            e
        } else if s < 0.0 {
            *v1
        } else {
            *v2
        }
    } else {
        *v2
    }
}

/// The edges of `ComputeEdgePoints` (BulbTracer2's numbering).
const EDGES: [(usize, usize); 12] =
    [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (3, 7), (2, 6)];

/// Collects the triangles with shared vertices (`TFacesList`).
struct FaceBuilder {
    keys: HashMap<(i64, i64, i64), u32>,
    /// the key of each vertex, in order (for a checkpoint)
    key_list: Vec<(i64, i64, i64)>,
    face_keys: HashSet<[u32; 3]>,
    mesh: Mesh,
}

impl FaceBuilder {
    fn new(colors: bool) -> Self {
        FaceBuilder {
            keys: HashMap::new(),
            key_list: Vec::new(),
            face_keys: HashSet::new(),
            mesh: Mesh { colors: colors.then(Vec::new), ..Default::default() },
        }
    }

    /// `AddVertex`: vertices closer than 1e-4 are one (`MakeVertexKey`).
    fn vertex(&mut self, v: &McVertex) -> u32 {
        let key = ((v.pos[0] * 1e4).round() as i64, (v.pos[1] * 1e4).round() as i64, (v.pos[2] * 1e4).round() as i64);
        if let Some(&i) = self.keys.get(&key) {
            return i;
        }
        let i = self.mesh.vertices.len() as u32;
        self.mesh.vertices.push([v.pos[0] as f32, v.pos[1] as f32, v.pos[2] as f32]);
        if let Some(c) = self.mesh.colors.as_mut() {
            c.push(v.col);
        }
        self.keys.insert(key, i);
        self.key_list.push(key);
        i
    }

    /// `AddFace` with `ValidateFace` and without duplicates.
    fn face(&mut self, a: &McVertex, b: &McVertex, c: &McVertex) {
        let f = [self.vertex(a), self.vertex(b), self.vertex(c)];
        if f[0] == f[1] || f[1] == f[2] || f[0] == f[2] {
            return;
        }
        let mut k = f;
        k.sort_unstable();
        if self.face_keys.insert(k) {
            self.mesh.faces.push(f);
        }
    }

    /// `CreateFacesForCube`
    fn cube(&mut self, v: &[McVertex; 8]) {
        let mut case = 0usize;
        for (i, c) in v.iter().enumerate() {
            if c.w > 0.0 {
                case |= 1 << i;
            }
        }
        if case == 0 || case == 255 {
            return;
        }
        let e: Vec<McVertex> = EDGES.iter().map(|&(a, b)| edge_point(&v[a], &v[b])).collect();
        let list = if AMBIGUOUS_CASES.contains(&(case as u8)) { &FACES_AMBIGUOUS[case] } else { &FACES_STANDARD[case] };
        for t in list.chunks(3).take(5) {
            if t[0] >= 0 {
                self.face(&e[t[1] as usize], &e[t[0] as usize], &e[t[2] as usize]);
            }
        }
    }
}

/// Traces the object (`TParallelScanner2.ScannerScan3`).  `progress(done,
/// total)` counts grid planes.
pub fn trace(
    sc: &Scene,
    mp: &MeshParams,
    threads: usize,
    progress: &(dyn Fn(usize, usize) + Sync),
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<Mesh, String> {
    trace_with(sc, mp, threads, progress, cancel, None)
}

/// [`trace`] that keeps its state in `ck` ([`MeshCheckpoint::open`]) and
/// continues from what `ck` kept.
pub fn trace_with(
    sc: &Scene,
    mp: &MeshParams,
    threads: usize,
    progress: &(dyn Fn(usize, usize) + Sync),
    cancel: &(dyn Fn() -> bool + Sync),
    ck: Option<&MeshCheckpoint>,
) -> Result<Mesh, String> {
    trace_inner(sc, mp, threads, progress, cancel, ck, None, None).map(|(m, _)| m)
}

/// How a traced mesh lies in its grid: a grid point `g` (0..100 on each
/// axis) is the vertex `(g + shift) * scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    pub shift: [f64; 3],
    pub scale: f64,
}

impl Placing {
    /// This placing, then a centring by `(shift, scale)` of its result.
    pub fn then(&self, shift: [f64; 3], scale: f64) -> Placing {
        Placing { shift: [0, 1, 2].map(|c| self.shift[c] + shift[c] / self.scale), scale: self.scale * scale }
    }

    /// The grid point of a vertex.
    pub fn grid(&self, v: [f32; 3]) -> [f64; 3] {
        [0, 1, 2].map(|c| v[c] as f64 / self.scale - self.shift[c])
    }
}

/// Places the object must keep away from (a scanned room, for AR): the
/// distance to the nearest of them on a grid over the trace's cube.
pub struct KeepOut {
    /// cells per side
    n: usize,
    /// distance in grid units at each cell's centre
    dist: Vec<f32>,
    /// how far the object stays away (grid units)
    margin: f64,
}

impl KeepOut {
    const CELLS: usize = 128;

    /// From triangles given in the coordinates of a mesh placed by
    /// `placing` (9 numbers each), with `margin` in the same units. None
    /// when no triangle comes near the cube.
    pub fn new(triangles: &[[f32; 9]], placing: &Placing, margin: f64) -> Option<KeepOut> {
        let n = Self::CELLS;
        let cell = GRID / n as f64;
        const FAR: f32 = 1e20;
        let mut sq = vec![FAR; n * n * n];
        let mut any = false;
        let mut seed = |g: [f64; 3]| {
            let q = g.map(|v| (v / cell).floor());
            if q.iter().all(|v| *v >= 0.0 && *v < n as f64) {
                sq[(q[0] as usize * n + q[1] as usize) * n + q[2] as usize] = 0.0;
                any = true;
            }
        };
        for t in triangles {
            let [a, b, c] = [0, 3, 6].map(|i| placing.grid([t[i], t[i + 1], t[i + 2]]));
            if (0..3).any(|k| a[k].max(b[k]).max(c[k]) < -cell || a[k].min(b[k]).min(c[k]) > GRID + cell) || a.iter().chain(&b).chain(&c).any(|v| !v.is_finite()) {
                continue;
            }
            // points on the triangle no further apart than half a cell
            let len = |p: [f64; 3], q: [f64; 3]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
            let m = ((len(a, b).max(len(b, c)).max(len(c, a)) / (cell * 0.5)).ceil() as usize).clamp(1, 400);
            for i in 0..=m {
                for j in 0..=(m - i) {
                    let (u, v) = (i as f64 / m as f64, j as f64 / m as f64);
                    seed([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v));
                }
            }
        }
        if !any {
            return None;
        }
        // the squared distance to the nearest seed, axis after axis
        // (Felzenszwalb and Huttenlocher's lower envelope of parabolas)
        let mut f = vec![0f32; n];
        let mut d = vec![0f32; n];
        let mut v = vec![0usize; n];
        let mut z = vec![0f32; n + 1];
        let mut line = |f: &[f32], d: &mut [f32]| {
            let mut k = 0usize;
            v[0] = 0;
            z[0] = -FAR;
            z[1] = FAR;
            for q in 1..n {
                loop {
                    let p = v[k];
                    let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
                    if s <= z[k] && k > 0 {
                        k -= 1;
                    } else {
                        k += 1;
                        v[k] = q;
                        z[k] = s;
                        z[k + 1] = FAR;
                        break;
                    }
                }
            }
            k = 0;
            for (q, dq) in d.iter_mut().enumerate() {
                while z[k + 1] < q as f32 {
                    k += 1;
                }
                let p = v[k];
                *dq = (q as f32 - p as f32).powi(2) + f[p];
            }
        };
        for axis in 0..3 {
            let stride = [n * n, n, 1][axis];
            for i in 0..n {
                for j in 0..n {
                    let start = match axis {
                        0 => i * n + j,
                        1 => i * n * n + j,
                        _ => (i * n + j) * n,
                    };
                    for (q, fq) in f.iter_mut().enumerate() {
                        *fq = sq[start + q * stride].min(1e12);
                    }
                    line(&f, &mut d);
                    for (q, dq) in d.iter().enumerate() {
                        sq[start + q * stride] = *dq;
                    }
                }
            }
        }
        let dist = sq.iter().map(|s| s.sqrt() * cell as f32).collect();
        Some(KeepOut { n, dist, margin: margin / placing.scale })
    }

    /// The distance to the nearest kept-out place at a grid point, less the
    /// margin: negative where the object may not be.
    pub fn room(&self, x: f64, y: f64, z: f64) -> f64 {
        let n = self.n;
        let cell = GRID / n as f64;
        // (the values lie at the cells' centres)
        let q = [x, y, z].map(|v| (v / cell - 0.5).clamp(0.0, (n - 1) as f64));
        let i = q.map(|v| (v.floor() as usize).min(n - 2));
        let t = [0, 1, 2].map(|k| q[k] - i[k] as f64);
        let at = |a: usize, b: usize, c: usize| self.dist[((i[0] + a) * n + i[1] + b) * n + i[2] + c] as f64;
        let mut sum = 0.0;
        for a in 0..2 {
            for b in 0..2 {
                for c in 0..2 {
                    let w = (if a == 1 { t[0] } else { 1.0 - t[0] }) * (if b == 1 { t[1] } else { 1.0 - t[1] }) * (if c == 1 { t[2] } else { 1.0 - t[2] });
                    sum += w * at(a, b, c);
                }
            }
        }
        sum - self.margin
    }
}

/// [`trace`] of an object that keeps away from `keep` and lies as `place`
/// says (as an earlier trace of it lay, so the two fit over each other);
/// the mesh and how it lies.
pub fn trace_placed(
    sc: &Scene,
    mp: &MeshParams,
    threads: usize,
    progress: &(dyn Fn(usize, usize) + Sync),
    cancel: &(dyn Fn() -> bool + Sync),
    keep: Option<&KeepOut>,
    place: Option<Placing>,
) -> Result<(Mesh, Placing), String> {
    trace_inner(sc, mp, threads, progress, cancel, None, keep, place)
}

#[allow(clippy::too_many_arguments)]
fn trace_inner(
    sc: &Scene,
    mp: &MeshParams,
    threads: usize,
    progress: &(dyn Fn(usize, usize) + Sync),
    cancel: &(dyn Fn() -> bool + Sync),
    ck: Option<&MeshCheckpoint>,
    keep: Option<&KeepOut>,
    place: Option<Placing>,
) -> Result<(Mesh, Placing), String> {
    let n = mp.resolution.clamp(4, 4096);
    let sampler = Sampler::new(sc, mp)?;
    let step = GRID / (n - 1) as f64;
    let threads = if threads > 0 { threads } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) };
    let side = n + 1;
    let b = mp.bounds;
    let outside = |x: f64, y: f64, z: f64| {
        let q = [x, y, z];
        (0..3).any(|k| q[k] <= b[k][0] || q[k] >= b[k][1])
    };
    // one plane of samples (x fixed), rows in parallel
    let plane = |i: usize| -> Vec<Sample> {
        let x = i as f64 * step;
        let mut out = vec![Sample::default(); side * side];
        let rows = std::sync::Mutex::new(&mut out);
        std::thread::scope(|s| {
            for t in 0..threads.min(side) {
                let rows = &rows;
                let sampler = &sampler;
                s.spawn(move || {
                    let mut m = Marcher::new(&sampler.p, 1);
                    let mut buf = vec![Sample::default(); side];
                    let mut j = t;
                    while j < side {
                        if cancel() {
                            return;
                        }
                        let y = j as f64 * step;
                        for (k, smp) in buf.iter_mut().enumerate() {
                            let z = k as f64 * step;
                            *smp = sampler.sample(&mut m, x, y, z, mp.sharpness);
                            // CloseMesh: the bounds count as outside
                            if mp.close && outside(x, y, z) {
                                smp.w = smp.w.min(0.0) - 100.0;
                            }
                            // kept-out places count as outside, the
                            // surface lying at the margin
                            if let Some(k) = keep {
                                smp.w = smp.w.min((k.room(x, y, z) / step) as f32);
                            }
                        }
                        rows.locked()[j * side..(j + 1) * side].copy_from_slice(&buf);
                        j += threads;
                    }
                });
            }
        });
        out
    };
    let ck = ck.filter(|c| c.side == side && c.colors == mp.colors);
    let (mut fb, mut a, start) = match ck.and_then(|c| c.restore()) {
        Some(r) => r,
        None => (FaceBuilder::new(mp.colors), plane(0), 0),
    };
    let mut saved = std::time::Instant::now();
    for i in start..n {
        if cancel() {
            return Err("cancelled".into());
        }
        let bp = plane(i + 1);
        let x0 = i as f64 * step;
        for j in 0..n {
            let y0 = j as f64 * step;
            for k in 0..n {
                let z0 = k as f64 * step;
                // TraceXMin .. TraceZMax: cubes whose first corner is inside
                if x0 < b[0][0] || x0 > b[0][1] || y0 < b[1][0] || y0 > b[1][1] || z0 < b[2][0] || z0 > b[2][1] {
                    continue;
                }
                let at = |pl: &Vec<Sample>, jj: usize, kk: usize, x: f64| {
                    let s = pl[jj * side + kk];
                    McVertex { pos: [x, jj as f64 * step, kk as f64 * step], w: s.w, col: s.col }
                };
                let x1 = x0 + step;
                // InitializeCube: V0..V3 at z, V4..V7 at z + size
                let v = [
                    at(&a, j, k, x0),
                    at(&bp, j, k, x1),
                    at(&bp, j + 1, k, x1),
                    at(&a, j + 1, k, x0),
                    at(&a, j, k + 1, x0),
                    at(&bp, j, k + 1, x1),
                    at(&bp, j + 1, k + 1, x1),
                    at(&a, j + 1, k + 1, x0),
                ];
                fb.cube(&v);
            }
        }
        a = bp;
        progress(i + 1, n);
        if let Some(c) = ck.filter(|_| saved.elapsed().as_secs_f64() >= MESH_SAVE_SECS && i + 1 < n) {
            c.save(&fb, &a, i + 1, n);
            saved = std::time::Instant::now();
        }
    }
    let mut mesh = fb.mesh;
    if mp.smooth > 0 {
        mesh.taubin(0.5, -0.53, mp.smooth);
    }
    if mp.islands > 0.0 {
        mesh.remove_islands(mp.islands / 100.0);
    }
    if mp.decimate > 0.0 && mp.decimate < 100.0 {
        mesh.decimate(mp.decimate / 100.0);
    }
    if mp.simplify > 0.0 {
        mesh.simplify(mp.simplify * step, cancel);
    }
    if mp.colors && mp.surface_colors && !mesh.vertices.is_empty() && !cancel() {
        let normals = mesh.normals();
        let mut out = vec![([0f32; 4], 1f32); mesh.vertices.len()];
        let chunk = out.len().div_ceil(threads.max(1)).max(1);
        std::thread::scope(|s| {
            for (t, part) in out.chunks_mut(chunk).enumerate() {
                let (sampler, vertices, normals) = (&sampler, &mesh.vertices, &normals);
                s.spawn(move || {
                    let mut m = Marcher::new(&sampler.p, 1);
                    for (i, c) in part.iter_mut().enumerate() {
                        if i % 1024 == 0 && cancel() {
                            return;
                        }
                        let (v, n) = (vertices[t * chunk + i], normals[t * chunk + i]);
                        let (col, at) = sampler.surface_color(&mut m, v, n);
                        *c = (col, sampler.openness(&mut m, at, n));
                    }
                });
            }
        });
        mesh.colors = Some(out.iter().map(|c| c.0).collect());
        mesh.shade = Some(out.iter().map(|c| c.1).collect());
    }
    let placing = match place {
        Some(p) => {
            for v in mesh.vertices.iter_mut() {
                *v = [0, 1, 2].map(|c| ((v[c] as f64 + p.shift[c]) * p.scale) as f32);
            }
            p
        }
        None => {
            let (shift, scale) = mesh.center(1.0);
            Placing { shift, scale }
        }
    };
    Ok((mesh, placing))
}

/// How often [`trace_with`] keeps its state (seconds).
const MESH_SAVE_SECS: f64 = 20.0;

/// The checkpoint of a mesh trace (see [`crate::checkpoint`]): the planes
/// traced, the last plane's samples (`plane-0`, `plane-1` in turn, so the
/// one before stays whole) and the mesh so far, whose vertices (with
/// their keys), colours and faces only grow and are appended.  `state`
/// says how far it got, written last: what the files hold beyond its
/// counts is cut off on restore.
pub struct MeshCheckpoint {
    store: crate::checkpoint::Store,
    side: usize,
    colors: bool,
    /// vertices and faces written so far, and the plane file used last
    written: std::sync::Mutex<(usize, usize, usize)>,
}

/// Bytes of one sample in a kept plane (the weight and, with colours, the
/// colour).
fn sample_bytes(colors: bool) -> usize {
    if colors {
        20
    } else {
        4
    }
}

impl MeshCheckpoint {
    /// Opens the checkpoint of the mesh of `sc` with `mp` (its smoothing
    /// afterwards aside).  None with `Policy::Off` or when it cannot be
    /// kept.
    pub fn open(sc: &Scene, mp: &MeshParams, name: &str, policy: crate::checkpoint::Policy) -> Option<MeshCheckpoint> {
        let n = mp.resolution.clamp(4, 4096);
        let mut s = sc.clone();
        s.threads = 0;
        let mut m = mp.clone();
        m.smooth = 0;
        let key = crate::checkpoint::key("mesh", &format!("{}\n{m:?}", s.to_text()));
        let spec = crate::checkpoint::Spec { kind: "mesh".into(), key, name: name.into(), width: n, height: 1, rec: 1, units: n, image: None };
        let store = crate::checkpoint::Store::open(spec, policy)?;
        store.put_extra("scene.m3s", sc.to_text().as_bytes());
        store.set_value("size", &format!("{n}^3"));
        Some(MeshCheckpoint { store, side: n + 1, colors: mp.colors, written: std::sync::Mutex::new((0, 0, 0)) })
    }

    /// The kept state: the faces so far, the samples of the plane the next
    /// layer starts at, and its index.
    fn restore(&self) -> Option<(FaceBuilder, Vec<Sample>, usize)> {
        let st = String::from_utf8(self.store.get_extra("state")?).ok()?;
        let v = |k: &str| st.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(" = ")?.trim().parse::<usize>().ok());
        let (plane, nv, nf, file) = (v("plane")?, v("vertices")?, v("faces")?, v("file")?);
        let read = |name: &str, len: usize| -> Option<Vec<u8>> {
            let mut d = std::fs::read(self.store.extra_path(name)).ok()?;
            (d.len() >= len).then(|| {
                d.truncate(len);
                d
            })
        };
        let f32s = |d: &[u8]| d.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<f32>>();
        let sb = sample_bytes(self.colors);
        let pd = read(&format!("plane-{file}"), self.side * self.side * sb + 8)?;
        if u64::from_le_bytes(pd[..8].try_into().unwrap()) != plane as u64 {
            return None;
        }
        let samples = pd[8..]
            .chunks_exact(sb)
            .map(|c| {
                let f = f32s(c);
                Sample { w: f[0], col: if self.colors { [f[1], f[2], f[3], f[4]] } else { [0.0; 4] } }
            })
            .collect();
        let mut fb = FaceBuilder::new(self.colors);
        let keys = read("keys", nv * 24)?;
        fb.key_list = keys.chunks_exact(8).map(|b| i64::from_le_bytes(b.try_into().unwrap())).collect::<Vec<i64>>().chunks_exact(3).map(|k| (k[0], k[1], k[2])).collect();
        fb.keys = fb.key_list.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
        fb.mesh.vertices = f32s(&read("vertices", nv * 12)?).chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect();
        if self.colors {
            fb.mesh.colors = Some(f32s(&read("colors", nv * 16)?).chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect());
        }
        let faces = read("faces", nf * 12)?;
        fb.mesh.faces = faces.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<u32>>().chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
        fb.face_keys = fb
            .mesh
            .faces
            .iter()
            .map(|f| {
                let mut k = *f;
                k.sort_unstable();
                k
            })
            .collect();
        *self.written.locked() = (nv, nf, file);
        Some((fb, samples, plane))
    }

    /// Keeps the state after the layers before plane `plane` (of `n`).
    fn save(&self, fb: &FaceBuilder, a: &[Sample], plane: usize, n: usize) {
        let mut w = self.written.locked();
        let (nv, nf) = (fb.mesh.vertices.len(), fb.mesh.faces.len());
        let append = |name: &str, from: usize, data: Vec<u8>| -> std::io::Result<()> {
            let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.store.extra_path(name))?;
            // (what a stopped trace wrote after its last state goes)
            f.set_len(from as u64)?;
            let mut f = f;
            std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(from as u64))?;
            f.write_all(&data)
        };
        let le = |v: &mut Vec<u8>, x: &[f32]| x.iter().for_each(|f| v.extend_from_slice(&f.to_le_bytes()));
        let ok = (|| -> std::io::Result<()> {
            let keys: Vec<u8> = fb.key_list[w.0..nv].iter().flat_map(|k| [k.0, k.1, k.2]).flat_map(|x| x.to_le_bytes()).collect();
            append("keys", w.0 * 24, keys)?;
            let mut vs = Vec::new();
            fb.mesh.vertices[w.0..nv].iter().for_each(|p| le(&mut vs, p));
            append("vertices", w.0 * 12, vs)?;
            if let Some(c) = &fb.mesh.colors {
                let mut cs = Vec::new();
                c[w.0..nv].iter().for_each(|x| le(&mut cs, x));
                append("colors", w.0 * 16, cs)?;
            }
            let fs: Vec<u8> = fb.mesh.faces[w.1..nf].iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            append("faces", w.1 * 12, fs)?;
            Ok(())
        })();
        if ok.is_err() {
            return;
        }
        let file = 1 - w.2;
        let mut pd = Vec::with_capacity(8 + a.len() * sample_bytes(self.colors));
        pd.extend_from_slice(&(plane as u64).to_le_bytes());
        for s in a {
            le(&mut pd, &[s.w]);
            if self.colors {
                le(&mut pd, &s.col);
            }
        }
        self.store.put_extra(&format!("plane-{file}"), &pd);
        self.store.put_extra("state", format!("plane = {plane}\nvertices = {nv}\nfaces = {nf}\nfile = {file}\n").as_bytes());
        for u in 0..plane {
            if !self.store.is_done(u) {
                self.store.put(u, 0, [u, 0, 1, 1], &[1]);
            }
        }
        self.store.set_value("done_text", &format!("{plane} of {n} planes"));
        *w = (nv, nf, file);
    }

    pub fn store(&self) -> &crate::checkpoint::Store {
        &self.store
    }

    /// The mesh is done (saved, or shown): the checkpoint goes.
    pub fn finish(self) {
        self.store.finish();
    }
}

/// A USDZ package: a zip archive without compression whose files' data
/// start at multiples of 64 bytes; the first file is the layer shown.
fn write_usdz_package(w: &mut dyn Write, files: &[(&str, Vec<u8>)]) -> std::io::Result<()> {
    let too_big = || std::io::Error::other("the model is too big for a USDZ file");
    let mut pos = 0usize;
    let mut dir = Vec::new();
    for (name, data) in files {
        let size = u32::try_from(data.len()).map_err(|_| too_big())?;
        let at = u32::try_from(pos).map_err(|_| too_big())?;
        let crc = crate::png::crc32_of(data);
        // (an extra field of at least its 4 byte header fills up to the
        // next multiple of 64)
        let mut pad = (64 - (pos + 30 + name.len()) % 64) % 64;
        if pad > 0 && pad < 4 {
            pad += 64;
        }
        let mut extra = Vec::with_capacity(pad);
        if pad > 0 {
            extra.extend([0x86, 0x19]);
            extra.extend(((pad - 4) as u16).to_le_bytes());
            extra.resize(pad, 0);
        }
        // version 1.0, no flags, stored, no time, 1 Jan 1980
        let mut common = Vec::with_capacity(26);
        common.extend([10, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        common.extend(crc.to_le_bytes());
        common.extend(size.to_le_bytes());
        common.extend(size.to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        w.write_all(b"PK\x03\x04")?;
        w.write_all(&common)?;
        w.write_all(&(extra.len() as u16).to_le_bytes())?;
        w.write_all(name.as_bytes())?;
        w.write_all(&extra)?;
        w.write_all(data)?;
        pos += 30 + name.len() + extra.len() + data.len();
        dir.extend(b"PK\x01\x02");
        dir.extend([10, 0]);
        dir.extend(&common);
        // no extra field, comment, disk, attributes
        dir.extend([0u8; 12]);
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let at = u32::try_from(pos).map_err(|_| too_big())?;
    w.write_all(&dir)?;
    w.write_all(b"PK\x05\x06\0\0\0\0")?;
    for _ in 0..2 {
        w.write_all(&(files.len() as u16).to_le_bytes())?;
    }
    w.write_all(&(dir.len() as u32).to_le_bytes())?;
    w.write_all(&at.to_le_bytes())?;
    w.write_all(&[0, 0])
}

impl Mesh {
    /// `DoCenter`: centre the bounding box at 0 and scale its largest side
    /// to `size`; what was added to each vertex and the factor after it.
    pub fn center(&mut self, size: f64) -> ([f64; 3], f64) {
        if self.vertices.is_empty() {
            return ([0.0; 3], 1.0);
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for v in &self.vertices {
            for c in 0..3 {
                lo[c] = lo[c].min(v[c] as f64);
                hi[c] = hi[c].max(v[c] as f64);
            }
        }
        let s = (0..3).map(|c| hi[c] - lo[c]).fold(0.0, f64::max).max(1e-30);
        let scale = size / s;
        let d: Vec<f64> = (0..3).map(|c| -lo[c] - (hi[c] - lo[c]) / 2.0).collect();
        for v in self.vertices.iter_mut() {
            for c in 0..3 {
                v[c] = ((v[c] as f64 + d[c]) * scale) as f32;
            }
        }
        ([d[0], d[1], d[2]], scale)
    }

    /// `CalculateVertexNormals`: sums of the (area weighted) face normals.
    pub fn normals(&self) -> Vec<[f32; 3]> {
        let mut n = vec![[0f32; 3]; self.vertices.len()];
        for f in &self.faces {
            let [a, b, c] = f.map(|i| self.vertices[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cr = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            for &i in f {
                for k in 0..3 {
                    n[i as usize][k] += cr[k];
                }
            }
        }
        for v in n.iter_mut() {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l > 0.0 {
                v.iter_mut().for_each(|c| *c /= l);
            }
        }
        n
    }

    /// `TaubinSmooth`: passes of a Laplace step with `lambda` and one with `mu`.
    pub fn taubin(&mut self, lambda: f64, mu: f64, passes: u32) {
        let mut nb: Vec<Vec<u32>> = vec![Vec::new(); self.vertices.len()];
        for f in &self.faces {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                if !nb[a as usize].contains(&b) {
                    nb[a as usize].push(b);
                }
                if !nb[b as usize].contains(&a) {
                    nb[b as usize].push(a);
                }
            }
        }
        for _ in 0..passes {
            for strength in [lambda, mu] {
                let disp: Vec<[f64; 3]> = (0..self.vertices.len())
                    .map(|i| {
                        let mut d = [0f64; 3];
                        if nb[i].len() > 1 {
                            let w = 1.0 / nb[i].len() as f64;
                            let v = self.vertices[i];
                            for &j in &nb[i] {
                                let u = self.vertices[j as usize];
                                for c in 0..3 {
                                    d[c] += (u[c] - v[c]) as f64 * w;
                                }
                            }
                        }
                        d
                    })
                    .collect();
                for (v, d) in self.vertices.iter_mut().zip(&disp) {
                    for c in 0..3 {
                        v[c] += (d[c] * strength) as f32;
                    }
                }
            }
        }
    }

    /// `TObjFileWriter.SaveToFile`
    pub fn write_obj(&self, w: &mut dyn Write) -> std::io::Result<()> {
        let n = self.normals();
        let colors = self.colors.as_ref().filter(|c| c.len() == self.vertices.len());
        writeln!(w, "####\n#\n# OBJ File Generated by Mandelbulb3D (mb3d-rs)\n#\n####\n#")?;
        writeln!(w, "# Vertices (with normals): {}\n# Faces: {}\n#\n####", self.vertices.len(), self.faces.len())?;
        for v in &self.vertices {
            writeln!(w, "v {} {} {}", v[0], v[1], v[2])?;
        }
        if let Some(c) = colors {
            // texture coordinate: the palette position, stretched to 0..1
            let (lo, hi) = c.iter().fold((1f32, 0f32), |(lo, hi), x| (lo.min(x[3]), hi.max(x[3])));
            let d = (hi - lo).max(0.0001);
            for x in c {
                writeln!(w, "vt {} 0.5", (x[3] - lo) / d)?;
            }
        }
        for v in &n {
            writeln!(w, "vn {} {} {}", v[0], v[1], v[2])?;
        }
        writeln!(w, "# {} vertices, {} vertices normals", self.vertices.len(), self.vertices.len())?;
        for f in &self.faces {
            let [a, b, c] = f.map(|i| i + 1);
            if colors.is_some() {
                writeln!(w, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}")?;
            } else {
                writeln!(w, "f {a}//{a} {b}//{b} {c}//{c}")?;
            }
        }
        writeln!(w, "# {} faces\n# End of File", self.faces.len())
    }

    /// `TPlyFileWriter.SaveToFile`, binary (MB3D writes ASCII: the same
    /// properties, a quarter of the size)
    pub fn write_ply(&self, w: &mut dyn Write) -> std::io::Result<()> {
        let n = self.normals();
        let colors = self.colors.as_ref().filter(|c| c.len() == self.vertices.len());
        write!(w, "ply\nformat binary_little_endian 1.0\nelement vertex {}\n", self.vertices.len())?;
        write!(w, "property float x\nproperty float y\nproperty float z\n")?;
        write!(w, "property float nx\nproperty float ny\nproperty float nz\n")?;
        if colors.is_some() {
            write!(w, "property uchar red\nproperty uchar green\nproperty uchar blue\n")?;
        }
        write!(w, "element face {}\nproperty list uchar uint vertex_indices\nend_header\n", self.faces.len())?;
        let rc = |v: f32| (255.0 * v).round().clamp(0.0, 255.0) as u8;
        let mut b = Vec::with_capacity(27);
        for (i, v) in self.vertices.iter().enumerate() {
            b.clear();
            for x in v.iter().chain(&n[i]) {
                b.extend(x.to_le_bytes());
            }
            if let Some(c) = colors {
                b.extend([rc(c[i][0]), rc(c[i][1]), rc(c[i][2])]);
            }
            w.write_all(&b)?;
        }
        for f in &self.faces {
            b.clear();
            b.push(3);
            for i in f {
                b.extend(i.to_le_bytes());
            }
            w.write_all(&b)?;
        }
        Ok(())
    }

    /// Binary STL (for 3D printing; not in MB3D).
    pub fn write_stl(&self, w: &mut dyn Write) -> std::io::Result<()> {
        let mut head = [0u8; 80];
        let t = b"mb3d-rs mesh export";
        head[..t.len()].copy_from_slice(t);
        w.write_all(&head)?;
        w.write_all(&(self.faces.len() as u32).to_le_bytes())?;
        for f in &self.faces {
            let [a, b, c] = f.map(|i| self.vertices[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let mut nn = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
            if l > 0.0 {
                nn.iter_mut().for_each(|x| *x /= l);
            }
            for p in [nn, a, b, c] {
                for x in p {
                    w.write_all(&x.to_le_bytes())?;
                }
            }
            w.write_all(&[0, 0])?;
        }
        Ok(())
    }

    /// The colours as a picture the vertices point into, for programs
    /// that show a model's picture but not its vertex colours (AR): along
    /// it the palette (the vertices' colours averaged by their palette
    /// position), down it darker by the shade (the top row in a deep
    /// crevice, the bottom one in the open).  Width, height, RGBA rows and
    /// the place of each vertex (0..1, 0..1).
    pub fn colour_map(&self) -> Option<(usize, usize, Vec<u8>, Vec<[f32; 2]>)> {
        const W: usize = 1024;
        const H: usize = 32;
        let c = self.colors.as_ref().filter(|c| !c.is_empty() && c.len() == self.vertices.len())?;
        let shade = self.shade.as_ref().filter(|s| s.len() == c.len());
        let (lo, hi) = c.iter().filter(|x| x[3].is_finite()).fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x[3]), hi.max(x[3])));
        if lo > hi {
            return None;
        }
        let d = (hi - lo).max(1e-9);
        let mut sums = vec![[0f64; 3]; W];
        let mut counts = vec![0u32; W];
        let mut uv = Vec::with_capacity(c.len());
        for (i, x) in c.iter().enumerate() {
            let t = if x[3].is_finite() { ((x[3] - lo) / d).clamp(0.0, 1.0) } else { 0.0 };
            let at = t * (W - 1) as f32;
            let b = at.round() as usize;
            for k in 0..3 {
                sums[b][k] += x[k] as f64;
            }
            counts[b] += 1;
            let s = shade.map_or(1.0, |s| s[i].clamp(0.0, 1.0));
            // (pixel centres: the first and the last pixel are the ends)
            uv.push([(at + 0.5) / W as f32, (s * (H - 1) as f32 + 0.5) / H as f32]);
        }
        // a place on the strip without vertices: between its neighbours
        let filled: Vec<usize> = (0..W).filter(|&b| counts[b] > 0).collect();
        let colour = |b: usize| -> [f64; 3] { sums[b].map(|v| v / counts[b] as f64) };
        let mut strip = Vec::with_capacity(W);
        let mut next = 0;
        for b in 0..W {
            while next < filled.len() && filled[next] < b {
                next += 1;
            }
            strip.push(match (next.checked_sub(1).map(|i| filled[i]), filled.get(next).copied()) {
                (_, Some(r)) if r == b => colour(b),
                (Some(l), Some(r)) => {
                    let t = (b - l) as f64 / (r - l) as f64;
                    let (a, z) = (colour(l), colour(r));
                    [a[0] + (z[0] - a[0]) * t, a[1] + (z[1] - a[1]) * t, a[2] + (z[2] - a[2]) * t]
                }
                (Some(l), None) => colour(l),
                (None, Some(r)) => colour(r),
                (None, None) => [0.8; 3],
            });
        }
        // darker in light (linear) units, the picture in sRGB
        let lin = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let srgb = |v: f64| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        let mut rgba = Vec::with_capacity(W * H * 4);
        for row in 0..H {
            let f = row as f64 / (H - 1) as f64;
            for col in &strip {
                for v in col {
                    rgba.push((srgb(lin(v.clamp(0.0, 1.0)) * f) * 255.0).round().clamp(0.0, 255.0) as u8);
                }
                rgba.push(255);
            }
        }
        Some((W, H, rgba, uv))
    }

    /// USDZ (for AR on Apple devices; not in MB3D): a binary USD layer
    /// ([`crate::usdc`]) with the mesh and its material, and with colours
    /// the palette as a picture ([`Mesh::colour_map`]: the palette, darker
    /// in the crevices) the vertices point into.  One unit is a metre, y
    /// is up and the object stands on the ground.
    pub fn write_usdz(&self, w: &mut dyn Write) -> std::io::Result<()> {
        use crate::usdc::{Crate, Spec, Val};
        let n = self.normals();
        let strip = self.colour_map();
        let floor = self.vertices.iter().fold(f32::MAX, |a, v| a.min(v[1]));
        let floor = if floor == f32::MAX { 0.0 } else { floor };
        let (mut lo, mut hi) = ([0f32; 3], [0f32; 3]);
        for (i, v) in self.vertices.iter().enumerate() {
            for k in 0..3 {
                lo[k] = if i == 0 { v[k] } else { lo[k].min(v[k]) };
                hi[k] = if i == 0 { v[k] } else { hi[k].max(v[k]) };
            }
        }
        let counts = vec![3i32; self.faces.len()];
        let indices: Vec<i32> = self.faces.iter().flatten().map(|&i| i as i32).collect();
        // (USD's t runs upwards: the picture's first row is at 1)
        let st: Option<Vec<[f32; 2]>> = strip.as_ref().map(|(_, _, _, uv)| uv.iter().map(|x| [x[0], 1.0 - x[1]]).collect());
        let mut c = Crate::new();
        let attr = |c: &mut Crate, path: &str, ty: &str, uniform: bool, more: Vec<(&str, Val)>| {
            let mut f = vec![("custom", Val::Bool(false)), ("typeName", Val::Token(ty)), ("variability", Val::Uniform(uniform))];
            f.extend(more);
            c.spec(path, Spec::Attribute, &f);
        };
        c.spec(
            "/",
            Spec::PseudoRoot,
            &[
                ("documentation", Val::Str("mb3d-rs")),
                ("defaultPrim", Val::Token("Object")),
                ("metersPerUnit", Val::Double(1.0)),
                ("upAxis", Val::Token("Y")),
                ("primChildren", Val::Tokens(vec!["Object"])),
            ],
        );
        c.spec(
            "/Object",
            Spec::Prim,
            &[
                ("specifier", Val::SpecifierDef),
                ("typeName", Val::Token("Xform")),
                ("kind", Val::Token("component")),
                ("primChildren", Val::Tokens(vec!["Surface", "Material"])),
                ("properties", Val::Tokens(vec!["xformOp:translate", "xformOpOrder"])),
            ],
        );
        attr(&mut c, "/Object.xformOp:translate", "double3", false, vec![("default", Val::Vec3d([0.0, -floor as f64, 0.0]))]);
        attr(&mut c, "/Object.xformOpOrder", "token[]", true, vec![("default", Val::TokenArray(vec!["xformOp:translate"]))]);
        let mut props = vec!["doubleSided", "faceVertexCounts", "faceVertexIndices", "material:binding", "normals", "points", "extent"];
        if st.is_some() {
            props.push("primvars:st");
        }
        props.push("subdivisionScheme");
        c.spec(
            "/Object/Surface",
            Spec::Prim,
            &[
                ("specifier", Val::SpecifierDef),
                ("typeName", Val::Token("Mesh")),
                ("apiSchemas", Val::PrependTokens(vec!["MaterialBindingAPI"])),
                ("properties", Val::Tokens(props)),
            ],
        );
        attr(&mut c, "/Object/Surface.doubleSided", "bool", true, vec![("default", Val::Bool(true))]);
        attr(&mut c, "/Object/Surface.faceVertexCounts", "int[]", false, vec![("default", Val::Ints(&counts))]);
        attr(&mut c, "/Object/Surface.faceVertexIndices", "int[]", false, vec![("default", Val::Ints(&indices))]);
        c.spec(
            "/Object/Surface.material:binding",
            Spec::Relationship,
            &[("variability", Val::Uniform(true)), ("targetPaths", Val::Paths(vec!["/Object/Material"]))],
        );
        attr(&mut c, "/Object/Surface.normals", "normal3f[]", false, vec![("default", Val::Vec3fs(&n)), ("interpolation", Val::Token("vertex"))]);
        attr(&mut c, "/Object/Surface.points", "point3f[]", false, vec![("default", Val::Vec3fs(&self.vertices))]);
        attr(&mut c, "/Object/Surface.extent", "float3[]", false, vec![("default", Val::Vec3fs(&[lo, hi]))]);
        if let Some(st) = &st {
            attr(&mut c, "/Object/Surface.primvars:st", "texCoord2f[]", false, vec![("default", Val::Vec2fs(st)), ("interpolation", Val::Token("vertex"))]);
        }
        attr(&mut c, "/Object/Surface.subdivisionScheme", "token", true, vec![("default", Val::Token("none"))]);
        let shaders = if strip.is_some() { vec!["Surface", "Place", "Palette"] } else { vec!["Surface"] };
        c.spec(
            "/Object/Material",
            Spec::Prim,
            &[
                ("specifier", Val::SpecifierDef),
                ("typeName", Val::Token("Material")),
                ("primChildren", Val::Tokens(shaders)),
                ("properties", Val::Tokens(vec!["outputs:surface"])),
            ],
        );
        attr(&mut c, "/Object/Material.outputs:surface", "token", false, vec![("connectionPaths", Val::Paths(vec!["/Object/Material/Surface.outputs:surface"]))]);
        let shader = |c: &mut Crate, path: &str, props: Vec<&str>| {
            c.spec(path, Spec::Prim, &[("specifier", Val::SpecifierDef), ("typeName", Val::Token("Shader")), ("properties", Val::Tokens(props))]);
        };
        let s = "/Object/Material/Surface";
        shader(&mut c, s, vec!["info:id", "inputs:diffuseColor", "inputs:metallic", "inputs:roughness", "outputs:surface"]);
        attr(&mut c, &format!("{s}.info:id"), "token", true, vec![("default", Val::Token("UsdPreviewSurface"))]);
        if strip.is_some() {
            attr(&mut c, &format!("{s}.inputs:diffuseColor"), "color3f", false, vec![("connectionPaths", Val::Paths(vec!["/Object/Material/Palette.outputs:rgb"]))]);
        } else {
            attr(&mut c, &format!("{s}.inputs:diffuseColor"), "color3f", false, vec![("default", Val::Vec3f([0.8; 3]))]);
        }
        attr(&mut c, &format!("{s}.inputs:metallic"), "float", false, vec![("default", Val::Float(0.0))]);
        attr(&mut c, &format!("{s}.inputs:roughness"), "float", false, vec![("default", Val::Float(0.5))]);
        attr(&mut c, &format!("{s}.outputs:surface"), "token", false, vec![]);
        if strip.is_some() {
            let p = "/Object/Material/Place";
            shader(&mut c, p, vec!["info:id", "inputs:varname", "outputs:result"]);
            attr(&mut c, &format!("{p}.info:id"), "token", true, vec![("default", Val::Token("UsdPrimvarReader_float2"))]);
            attr(&mut c, &format!("{p}.inputs:varname"), "string", false, vec![("default", Val::Str("st"))]);
            attr(&mut c, &format!("{p}.outputs:result"), "float2", false, vec![]);
            let t = "/Object/Material/Palette";
            shader(&mut c, t, vec!["info:id", "inputs:file", "inputs:sourceColorSpace", "inputs:st", "inputs:wrapS", "inputs:wrapT", "outputs:rgb"]);
            attr(&mut c, &format!("{t}.info:id"), "token", true, vec![("default", Val::Token("UsdUVTexture"))]);
            attr(&mut c, &format!("{t}.inputs:file"), "asset", false, vec![("default", Val::Asset("palette.png"))]);
            attr(&mut c, &format!("{t}.inputs:sourceColorSpace"), "token", false, vec![("default", Val::Token("sRGB"))]);
            attr(&mut c, &format!("{t}.inputs:st"), "float2", false, vec![("connectionPaths", Val::Paths(vec!["/Object/Material/Place.outputs:result"]))]);
            attr(&mut c, &format!("{t}.inputs:wrapS"), "token", false, vec![("default", Val::Token("clamp"))]);
            attr(&mut c, &format!("{t}.inputs:wrapT"), "token", false, vec![("default", Val::Token("clamp"))]);
            attr(&mut c, &format!("{t}.outputs:rgb"), "float3", false, vec![]);
        }
        let mut files: Vec<(&str, Vec<u8>)> = vec![("model.usdc", c.finish())];
        if let Some((w, h, rgba, _)) = &strip {
            files.push(("palette.png", crate::png::encode_rgba(*w, *h, rgba)));
        }
        write_usdz_package(w, &files)
    }

    /// Writes the mesh by the file extension (.obj, .ply, .stl, .usdz).
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut w = std::io::BufWriter::new(f);
        let r = match ext.as_str() {
            "obj" => self.write_obj(&mut w),
            "ply" => self.write_ply(&mut w),
            "stl" => self.write_stl(&mut w),
            "usdz" => self.write_usdz(&mut w),
            _ => return Err(format!("{}: unknown mesh format (use .obj, .ply, .stl or .usdz)", path.display())),
        };
        r.and_then(|_| w.flush()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Edges: (total, used by one face, used by more than two faces).  A
    /// closed surface has only edges shared by two faces.
    /// The connected pieces of the mesh (vertices joined by faces): the
    /// piece index of every vertex and the triangle count of each piece.
    pub fn pieces(&self) -> (Vec<usize>, Vec<usize>) {
        let n = self.vertices.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for f in &self.faces {
            let a = find(&mut parent, f[0] as usize);
            for &v in &f[1..] {
                let b = find(&mut parent, v as usize);
                if a != b {
                    parent[b] = a;
                }
            }
        }
        let mut index = vec![usize::MAX; n];
        let mut counts: Vec<usize> = Vec::new();
        let mut of = vec![0usize; n];
        for i in 0..n {
            let r = find(&mut parent, i);
            if index[r] == usize::MAX {
                index[r] = counts.len();
                counts.push(0);
            }
            of[i] = index[r];
        }
        for f in &self.faces {
            counts[of[f[0] as usize]] += 1;
        }
        (of, counts)
    }

    /// Drops the pieces with fewer triangles than `min_share` of the
    /// largest piece (the flying parts of a mesh export, which the users
    /// remove by hand in MeshLab); returns how many pieces went.
    pub fn remove_islands(&mut self, min_share: f64) -> usize {
        let (of, counts) = self.pieces();
        let Some(&largest) = counts.iter().max() else { return 0 };
        let min = (largest as f64 * min_share.clamp(0.0, 1.0)).ceil() as usize;
        let keep: Vec<bool> = counts.iter().map(|&c| c >= min).collect();
        let removed = keep.iter().filter(|k| !**k).count();
        if removed == 0 {
            return 0;
        }
        self.faces.retain(|f| keep[of[f[0] as usize]]);
        self.drop_unused_vertices();
        removed
    }

    /// Reduces the mesh to about `share` of its vertices by vertex
    /// clustering: the vertices in each cell of a grid become one (their
    /// mean, the colours too), and the faces that collapse go.
    pub fn decimate(&mut self, share: f64) {
        let share = share.clamp(0.001, 1.0);
        if share >= 1.0 || self.vertices.len() < 8 {
            return;
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &self.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let ext: Vec<f32> = (0..3).map(|k| (hi[k] - lo[k]).max(1e-9)).collect();
        // the grid: the wanted vertex count over the mesh's volume; the
        // surface fills only a share of the cells, so the cell size is
        // corrected a few times until the count comes out close
        let want = (self.vertices.len() as f64 * share).max(8.0);
        let vol = ext.iter().fold(1.0f64, |a, &e| a * e as f64);
        let mut cell = (vol / want).cbrt() as f32;
        let mut keys: Vec<u64> = Vec::new();
        for _ in 0..12 {
            keys = self
                .vertices
                .iter()
                .map(|v| {
                    let c = |k: usize| (((v[k] - lo[k]) / cell) as u64).min(0x1F_FFFF);
                    c(0) | c(1) << 21 | c(2) << 42
                })
                .collect();
            let mut distinct = keys.clone();
            distinct.sort_unstable();
            distinct.dedup();
            let got = distinct.len() as f64;
            if (got - want).abs() <= want * 0.1 {
                break;
            }
            cell *= (got / want).cbrt().clamp(0.5, 2.0) as f32;
        }
        let mut map: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
        let mut new_v: Vec<[f32; 3]> = Vec::new();
        let mut new_c: Vec<[f32; 4]> = Vec::new();
        let mut cnt: Vec<u32> = Vec::new();
        let mut remap = vec![0u32; self.vertices.len()];
        for (i, k) in keys.iter().enumerate() {
            let j = *map.entry(*k).or_insert_with(|| {
                new_v.push([0.0; 3]);
                new_c.push([0.0; 4]);
                cnt.push(0);
                (new_v.len() - 1) as u32
            }) as usize;
            for c in 0..3 {
                new_v[j][c] += self.vertices[i][c];
            }
            if let Some(cols) = &self.colors {
                for c in 0..4 {
                    new_c[j][c] += cols[i][c];
                }
            }
            cnt[j] += 1;
            remap[i] = j as u32;
        }
        for (j, n) in cnt.iter().enumerate() {
            let inv = 1.0 / *n as f32;
            new_v[j] = new_v[j].map(|v| v * inv);
            new_c[j] = new_c[j].map(|v| v * inv);
        }
        self.faces = self
            .faces
            .iter()
            .map(|f| [remap[f[0] as usize], remap[f[1] as usize], remap[f[2] as usize]])
            .filter(|f| f[0] != f[1] && f[1] != f[2] && f[0] != f[2])
            .collect();
        self.vertices = new_v;
        if self.colors.is_some() {
            self.colors = Some(new_c);
        }
        self.drop_unused_vertices();
    }

    /// Fewer triangles where the surface is flat (see [`crate::simplify`]):
    /// the surface moves about `tolerance` at most (in the vertices' units).
    /// The colours and shades of the vertices that stay are kept.
    pub fn simplify(&mut self, tolerance: f64, cancel: &dyn Fn() -> bool) {
        crate::simplify::simplify(&mut self.vertices, &mut self.faces, tolerance * tolerance, cancel);
        self.drop_unused_vertices();
    }

    /// Removes the vertices no face uses.
    fn drop_unused_vertices(&mut self) {
        let mut used = vec![false; self.vertices.len()];
        for f in &self.faces {
            for &v in f {
                used[v as usize] = true;
            }
        }
        let mut remap = vec![u32::MAX; self.vertices.len()];
        let mut n = 0u32;
        for (i, u) in used.iter().enumerate() {
            if *u {
                remap[i] = n;
                n += 1;
            }
        }
        self.vertices = self.vertices.iter().zip(&used).filter(|(_, u)| **u).map(|(v, _)| *v).collect();
        if let Some(c) = &self.colors {
            self.colors = Some(c.iter().zip(&used).filter(|(_, u)| **u).map(|(v, _)| *v).collect());
        }
        if let Some(c) = &self.shade {
            self.shade = Some(c.iter().zip(&used).filter(|(_, u)| **u).map(|(v, _)| *v).collect());
        }
        for f in &mut self.faces {
            for v in f.iter_mut() {
                *v = remap[*v as usize];
            }
        }
    }

    pub fn edge_stats(&self) -> (usize, usize, usize) {
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for f in &self.faces {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        let open = edges.values().filter(|&&c| c == 1).count();
        let more = edges.values().filter(|&&c| c > 2).count();
        (edges.len(), open, more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two triangles sharing an edge, far from a lone small triangle.
    fn two_pieces() -> Mesh {
        Mesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [5.0, 5.0, 5.0], [5.1, 5.0, 5.0], [5.0, 5.1, 5.0]],
            faces: vec![[0, 1, 2], [1, 3, 2], [4, 5, 6]],
            colors: Some(vec![[1.0, 0.0, 0.0, 1.0]; 7]),
            shade: None,
        }
    }

    #[test]
    fn islands_are_found_and_removed() {
        let mut m = two_pieces();
        let (of, counts) = m.pieces();
        assert_eq!(counts.len(), 2);
        assert_eq!(counts.iter().sum::<usize>(), 3);
        assert_eq!(of[0], of[3]);
        assert_ne!(of[0], of[4]);
        assert_eq!(m.remove_islands(0.6), 1);
        assert_eq!(m.faces.len(), 2);
        assert_eq!(m.vertices.len(), 4);
        assert_eq!(m.colors.as_ref().unwrap().len(), 4);
        assert!(m.faces.iter().all(|f| f.iter().all(|&v| (v as usize) < 4)));
        // nothing below the share: nothing removed
        assert_eq!(two_pieces().remove_islands(0.1), 0);
    }

    #[test]
    fn decimation_reduces_the_vertices() {
        // a grid of 20 x 20 points as a mesh of 2 triangles per cell
        let n = 20usize;
        let mut vertices = Vec::new();
        for y in 0..n {
            for x in 0..n {
                vertices.push([x as f32, y as f32, ((x * y) % 3) as f32 * 0.1]);
            }
        }
        let mut faces = Vec::new();
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let i = (y * n + x) as u32;
                faces.push([i, i + 1, i + n as u32]);
                faces.push([i + 1, i + n as u32 + 1, i + n as u32]);
            }
        }
        let mut m = Mesh { vertices, faces, colors: None, shade: None };
        let before = m.vertices.len();
        m.decimate(0.25);
        let after = m.vertices.len();
        assert!(after < before / 2 && after > before / 16, "{before} -> {after}");
        assert!(!m.faces.is_empty());
        assert!(m.faces.iter().all(|f| f[0] != f[1] && f[1] != f[2] && f[0] != f[2] && f.iter().all(|&v| (v as usize) < after)));
        // 100 % keeps the mesh
        let mut same = two_pieces();
        same.decimate(1.0);
        assert_eq!(same.vertices.len(), 7);
    }

    #[test]
    fn tables_are_consistent() {
        // every case lists whole triangles, edges 0..11
        for t in FACES_STANDARD.iter().chain(FACES_AMBIGUOUS.iter()) {
            let n = t.iter().take_while(|&&e| e >= 0).count();
            assert_eq!(n % 3, 0);
            assert!(t.iter().all(|&e| (-1..12).contains(&e)));
        }
        assert!(FACES_STANDARD[0][0] < 0 && FACES_STANDARD[255][0] < 0);
    }

    #[test]
    fn analytic_sphere_is_watertight() {
        let mut fb = FaceBuilder::new(false);
        let n = 24;
        let at = |x: usize, y: usize, z: usize| {
            let p = [x as f64 / n as f64, y as f64 / n as f64, z as f64 / n as f64];
            let r = ((p[0] - 0.5).powi(2) + (p[1] - 0.52).powi(2) + (p[2] - 0.49).powi(2)).sqrt();
            McVertex { pos: p, w: (0.3 - r) as f32, col: [0.0; 4] }
        };
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    fb.cube(&[at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k),
                        at(i, j, k + 1), at(i + 1, j, k + 1), at(i + 1, j + 1, k + 1), at(i, j + 1, k + 1)]);
                }
            }
        }
        let (e, open, more) = fb.mesh.edge_stats();
        assert!(e > 1000 && open == 0 && more == 0, "{e} {open} {more}");
        // MB3D's triangle order gives outward normals
        let m = &fb.mesh;
        let n = m.normals();
        let outward = m.vertices.iter().zip(&n).filter(|(v, n)| (v[0] - 0.5) * n[0] + (v[1] - 0.52) * n[1] + (v[2] - 0.49) * n[2] > 0.0).count();
        assert_eq!(outward, m.vertices.len(), "normals must point outwards");
    }

    /// A marching-cubes mesh of a shape given by its distance (positive
    /// inside), on an n³ grid of the unit cube.
    fn shape_mesh(n: usize, w: impl Fn([f64; 3]) -> f64) -> Mesh {
        let mut fb = FaceBuilder::new(false);
        let at = |x: usize, y: usize, z: usize| {
            let p = [x as f64 / n as f64, y as f64 / n as f64, z as f64 / n as f64];
            McVertex { pos: p, w: w(p) as f32, col: [0.0; 4] }
        };
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    fb.cube(&[at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k),
                        at(i, j, k + 1), at(i + 1, j, k + 1), at(i + 1, j + 1, k + 1), at(i, j + 1, k + 1)]);
                }
            }
        }
        fb.mesh
    }

    #[test]
    fn simplifying_keeps_the_shape() {
        let n = 48;
        let cell = 1.0 / n as f64;
        let r = |p: [f32; 3]| ((p[0] as f64 - 0.5).powi(2) + (p[1] as f64 - 0.52).powi(2) + (p[2] as f64 - 0.49).powi(2)).sqrt();
        // a ball: fewer triangles, still closed, round and facing out
        let mut ball = shape_mesh(n, |p| 0.3 - r([p[0] as f32, p[1] as f32, p[2] as f32]));
        let before = ball.faces.len();
        ball.simplify(cell, &|| false);
        assert!(ball.faces.len() * 10 < before * 6, "{} of {before}", ball.faces.len());
        let (_, open, more) = ball.edge_stats();
        assert!(open == 0 && more == 0, "{open} {more}");
        assert!(ball.vertices.iter().all(|&v| (r(v) - 0.3).abs() < cell), "off the ball");
        let normals = ball.normals();
        assert!(ball.vertices.iter().zip(&normals).all(|(v, n)| (v[0] - 0.5) * n[0] + (v[1] - 0.52) * n[1] + (v[2] - 0.49) * n[2] > 0.0));
        // a box: its flat sides become few large triangles, the edges stay
        let side = |p: [f64; 3]| 0.3 - (p[0] - 0.5).abs().max((p[1] - 0.52).abs()).max((p[2] - 0.49).abs());
        let mut cube = shape_mesh(n, side);
        let before = cube.faces.len();
        cube.simplify(cell, &|| false);
        assert!(cube.faces.len() * 10 < before, "{} of {before}", cube.faces.len());
        assert!(cube.vertices.iter().all(|&v| side(v.map(|c| c as f64)).abs() < cell * 0.5), "off the box");
        // nothing to do: nothing changes
        let mut same = shape_mesh(16, side);
        let faces = same.faces.clone();
        same.simplify(0.0, &|| false);
        assert_eq!(same.faces, faces);
    }

    #[test]
    fn bulb_mesh() {
        let s = Scene::preset("Integer Power").unwrap();
        let mp = MeshParams { resolution: 32, colors: true, close: true, ..Default::default() };
        let m = trace(&s, &mp, 2, &|_, _| {}, &|| false).unwrap();
        assert!(m.faces.len() > 1000, "{} faces", m.faces.len());
        assert_eq!(m.colors.as_ref().unwrap().len(), m.vertices.len());
        // centred and scaled to 1
        let mx = m.vertices.iter().fold(0f32, |a, v| a.max(v[0].abs()).max(v[1].abs()).max(v[2].abs()));
        assert!((mx - 0.5).abs() < 1e-3, "{mx}");
        // the bulb has a size of about 2.2 units, the cube 2.2 / 0.5: it
        // fills about half of it
        let mut out = Vec::new();
        m.write_obj(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\nf 1/1/1 ") || text.contains("\nf "));
        let mut ply = Vec::new();
        m.write_ply(&mut ply).unwrap();
        assert!(String::from_utf8_lossy(&ply).contains(&format!("element face {}", m.faces.len())));
        let head = ply.windows(11).position(|w| w == b"end_header\n").unwrap() + 11;
        assert_eq!(ply.len() - head, m.vertices.len() * 27 + m.faces.len() * 13);
        let mut stl = Vec::new();
        m.write_stl(&mut stl).unwrap();
        assert_eq!(stl.len(), 84 + 50 * m.faces.len());
        // USDZ: the layer and the palette's picture, each at a multiple
        // of 64 bytes, and every vertex with a place on the picture
        let mut usdz = Vec::new();
        m.write_usdz(&mut usdz).unwrap();
        let find = |what: &[u8]| usdz.windows(what.len()).position(|w| w == what).unwrap();
        assert_eq!(find(b"PXR-USDC") % 64, 0);
        assert_eq!(find(b"\x89PNG") % 64, 0);
        let (w, h, rgba, uv) = m.colour_map().unwrap();
        assert_eq!(rgba.len(), w * h * 4);
        assert_eq!(uv.len(), m.vertices.len());
        assert!(uv.iter().all(|x| (0.0..=1.0).contains(&x[0]) && (0.0..=1.0).contains(&x[1])));
        let last = &rgba[(h - 1) * w * 4..];
        assert!(last.chunks_exact(4).any(|p| p != &last[..4]), "the palette's picture has one colour only");
    }

    #[test]
    fn sphere_is_closed_and_round() {
        // a quaternion julia with c = 0 at low iterations is close to a ball;
        // check the surface is closed and smooth after Taubin smoothing
        let mut s = Scene::preset("Quaternion").unwrap();
        s.julia = true;
        s.julia_c = [0.0; 4];
        s.iterations = 6;
        let mp = MeshParams { resolution: 40, scale: 0.8, close: true, smooth: 2, ..Default::default() };
        let m = trace(&s, &mp, 2, &|_, _| {}, &|| false).unwrap();
        // closed up to the rare slivers lost by merging vertices closer
        // than 1e-4 grid units (as in MB3D)
        let (e, open, more) = m.edge_stats();
        assert!(open * 500 < e && more == 0, "{e} edges, {open} open, {more} shared by more than 2");
        // all vertices about equally far from the centre
        let r: Vec<f32> = m.vertices.iter().map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()).collect();
        let (lo, hi) = r.iter().fold((f32::MAX, 0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(lo > 0.3 * hi, "radius {lo}..{hi}");
    }
}

