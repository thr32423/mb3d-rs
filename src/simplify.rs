//! Fewer triangles where the surface is flat: edges collapse while the
//! surface moves less than a set error (quadric error metrics, Garland
//! and Heckbert 1997), the cheapest first in rounds of a growing
//! threshold.  Vertices keep their index (the one an edge collapses to
//! moves); the ones no face uses any more are left for the caller to drop.

/// The squared distances to planes: the symmetric 4×4 matrix's upper
/// half (aa ab ac ad bb bc bd cc cd dd).
type Quadric = [f64; 10];

fn plane_quadric(n: [f64; 3], d: f64) -> Quadric {
    let [a, b, c] = n;
    [a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d]
}

fn add(q: &mut Quadric, o: &Quadric) {
    for (a, b) in q.iter_mut().zip(o) {
        *a += b;
    }
}

fn error_at(q: &Quadric, p: [f64; 3]) -> f64 {
    let [x, y, z] = p;
    q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

fn dot(u: [f64; 3], v: [f64; 3]) -> f64 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt();
    if l > 0.0 {
        v.map(|c| c / l)
    } else {
        [0.0; 3]
    }
}

#[derive(Clone, Copy)]
struct Tri {
    v: [u32; 3],
    /// the cost of collapsing each edge (v[j], v[j+1]) and the least
    err: [f64; 4],
    n: [f64; 3],
    deleted: bool,
    /// changed in this round: its costs are new
    dirty: bool,
}

struct Simplifier {
    pos: Vec<[f64; 3]>,
    q: Vec<Quadric>,
    border: Vec<bool>,
    tris: Vec<Tri>,
    /// per vertex: its triangles (index, corner) at refs[start..start + count]
    start: Vec<u32>,
    count: Vec<u32>,
    refs: Vec<(u32, u8)>,
}

impl Simplifier {
    /// The cost of collapsing the edge i0–i1 and where the vertex goes.
    fn edge_cost(&self, i0: u32, i1: u32) -> (f64, [f64; 3]) {
        let (i0, i1) = (i0 as usize, i1 as usize);
        let mut q = self.q[i0];
        add(&mut q, &self.q[i1]);
        let (p0, p1) = (self.pos[i0], self.pos[i1]);
        let mid = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1]), 0.5 * (p0[2] + p1[2])];
        // the place of least error, if the planes fix one near the edge
        let m = [[q[0], q[1], q[2]], [q[1], q[4], q[5]], [q[2], q[5], q[7]]];
        let det = dot(m[0], cross(m[1], m[2]));
        let scale = (q[0] + q[4] + q[7]).powi(3);
        if det.abs() > 1e-9 * scale && scale > 0.0 {
            let r = [-q[3], -q[6], -q[8]];
            let solve = |col: usize| {
                let mut a = m;
                for k in 0..3 {
                    a[k][col] = r[k];
                }
                dot(a[0], cross(a[1], a[2])) / det
            };
            let p = [solve(0), solve(1), solve(2)];
            let e = sub(p1, p0);
            let d = sub(p, mid);
            if p.iter().all(|c| c.is_finite()) && dot(d, d) <= 0.25 * dot(e, e) {
                return (error_at(&q, p).max(0.0), p);
            }
        }
        [p0, p1, mid].into_iter().map(|p| (error_at(&q, p).max(0.0), p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
    }

    fn tri_normal(&self, v: [u32; 3]) -> [f64; 3] {
        let [a, b, c] = v.map(|i| self.pos[i as usize]);
        unit(cross(sub(b, a), sub(c, a)))
    }

    fn set_costs(&mut self, t: usize) {
        let v = self.tris[t].v;
        let mut err = [0.0; 4];
        for j in 0..3 {
            err[j] = self.edge_cost(v[j], v[(j + 1) % 3]).0;
        }
        err[3] = err[0].min(err[1]).min(err[2]);
        self.tris[t].err = err;
        self.tris[t].n = self.tri_normal(v);
    }

    /// Drops the deleted triangles and lists each vertex's triangles again.
    fn relist(&mut self) {
        self.tris.retain(|t| !t.deleted);
        self.count.iter_mut().for_each(|c| *c = 0);
        for t in &self.tris {
            for &v in &t.v {
                self.count[v as usize] += 1;
            }
        }
        let mut s = 0u32;
        for (st, c) in self.start.iter_mut().zip(&self.count) {
            *st = s;
            s += c;
        }
        self.refs.clear();
        self.refs.resize(s as usize, (0, 0));
        let mut fill = self.start.clone();
        for (i, t) in self.tris.iter().enumerate() {
            for (j, &v) in t.v.iter().enumerate() {
                self.refs[fill[v as usize] as usize] = (i as u32, j as u8);
                fill[v as usize] += 1;
            }
        }
    }

    /// Would moving vertex `i0` to `p` (collapsing it with `i1`) fold or
    /// squash one of its triangles?  Marks the ones that would vanish.
    fn folds(&self, p: [f64; 3], i0: u32, i1: u32, gone: &mut Vec<bool>) -> bool {
        let (s, c) = (self.start[i0 as usize] as usize, self.count[i0 as usize] as usize);
        gone.clear();
        gone.resize(c, false);
        for k in 0..c {
            let (ti, corner) = self.refs[s + k];
            let t = &self.tris[ti as usize];
            if t.deleted {
                continue;
            }
            let a = t.v[(corner as usize + 1) % 3];
            let b = t.v[(corner as usize + 2) % 3];
            if a == i1 || b == i1 {
                gone[k] = true;
                continue;
            }
            let d1 = unit(sub(self.pos[a as usize], p));
            let d2 = unit(sub(self.pos[b as usize], p));
            if dot(d1, d2).abs() > 0.999 {
                return true;
            }
            if dot(unit(cross(d1, d2)), t.n) < 0.3 {
                return true;
            }
        }
        false
    }

    /// The triangles of `v` now use `i0`: kept ones listed again (at the
    /// end of refs), the vanishing ones deleted.
    fn move_triangles(&mut self, i0: u32, v: u32, gone: &[bool], deleted: &mut usize) {
        let (s, c) = (self.start[v as usize] as usize, self.count[v as usize] as usize);
        for k in 0..c {
            let r = self.refs[s + k];
            let t = r.0 as usize;
            if self.tris[t].deleted {
                continue;
            }
            if gone[k] {
                self.tris[t].deleted = true;
                *deleted += 1;
                continue;
            }
            self.tris[t].v[r.1 as usize] = i0;
            self.tris[t].dirty = true;
            self.set_costs(t);
            self.refs.push(r);
        }
    }
}

/// Collapses edges while the squared distances of the moved vertices to
/// their original triangles' planes stay below `max_error` (in the
/// points' units, squared).  The open edges stay where they are.
pub fn simplify(points: &mut [[f32; 3]], faces: &mut Vec<[u32; 3]>, max_error: f64, cancel: &dyn Fn() -> bool) {
    let nv = points.len();
    if faces.len() < 4 || max_error <= 0.0 {
        return;
    }
    let mut s = Simplifier {
        pos: points.iter().map(|p| p.map(|c| c as f64)).collect(),
        q: vec![[0.0; 10]; nv],
        border: vec![false; nv],
        tris: faces.iter().filter(|f| f[0] != f[1] && f[1] != f[2] && f[0] != f[2]).map(|&v| Tri { v, err: [0.0; 4], n: [0.0; 3], deleted: false, dirty: false }).collect(),
        start: vec![0; nv],
        count: vec![0; nv],
        refs: Vec::new(),
    };
    for t in s.tris.iter_mut() {
        let [a, b, c] = t.v.map(|i| s.pos[i as usize]);
        let n = cross(sub(b, a), sub(c, a));
        t.n = unit(n);
        // (weighted by the area: small triangles say little)
        let w = 0.5 * dot(n, n).sqrt();
        let mut q = plane_quadric(t.n, -dot(t.n, a));
        q.iter_mut().for_each(|x| *x *= w);
        for &i in &t.v {
            add(&mut s.q[i as usize], &q);
        }
    }
    // the area weights make the error an area times a distance squared:
    // per the mean triangle area, so `max_error` stays a distance squared
    let area = s
        .tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.v.map(|i| s.pos[i as usize]);
            0.5 * dot(cross(sub(b, a), sub(c, a)), cross(sub(b, a), sub(c, a))).sqrt()
        })
        .sum::<f64>()
        / s.tris.len() as f64;
    let max_error = max_error * area.max(1e-30);
    s.relist();
    // open edges: an edge with one triangle; its vertices stay
    {
        let mut seen: Vec<(u32, u32)> = Vec::new();
        for v in 0..nv {
            seen.clear();
            let (st, c) = (s.start[v] as usize, s.count[v] as usize);
            for &(t, _) in &s.refs[st..st + c] {
                for &u in &s.tris[t as usize].v {
                    if u as usize != v {
                        match seen.iter_mut().find(|e| e.0 == u) {
                            Some(e) => e.1 += 1,
                            None => seen.push((u, 1)),
                        }
                    }
                }
            }
            for &(u, n) in &seen {
                if n == 1 {
                    s.border[v] = true;
                    s.border[u as usize] = true;
                }
            }
        }
    }
    for t in 0..s.tris.len() {
        s.set_costs(t);
    }
    let (mut gone0, mut gone1) = (Vec::new(), Vec::new());
    // the threshold grows to max_error over the first rounds, so the
    // cheapest collapses come first, then rounds at max_error until
    // nothing more goes
    const RAMP: i32 = 12;
    for round in 0..200 {
        if cancel() {
            break;
        }
        if round > 0 {
            s.relist();
        }
        let threshold = max_error * 2f64.powi((round - RAMP).min(0));
        s.tris.iter_mut().for_each(|t| t.dirty = false);
        let mut deleted = 0usize;
        for i in 0..s.tris.len() {
            let t = s.tris[i];
            if t.deleted || t.dirty || t.err[3] > threshold {
                continue;
            }
            for j in 0..3 {
                if s.tris[i].err[j] > threshold {
                    continue;
                }
                let (i0, i1) = (s.tris[i].v[j], s.tris[i].v[(j + 1) % 3]);
                if s.border[i0 as usize] || s.border[i1 as usize] {
                    continue;
                }
                let (_, p) = s.edge_cost(i0, i1);
                if s.folds(p, i0, i1, &mut gone0) || s.folds(p, i1, i0, &mut gone1) {
                    continue;
                }
                s.pos[i0 as usize] = p;
                let q1 = s.q[i1 as usize];
                add(&mut s.q[i0 as usize], &q1);
                let first = s.refs.len();
                s.move_triangles(i0, i0, &gone0, &mut deleted);
                s.move_triangles(i0, i1, &gone1, &mut deleted);
                let n = (s.refs.len() - first) as u32;
                if n <= s.count[i0 as usize] {
                    // (fits where its list was)
                    let at = s.start[i0 as usize] as usize;
                    s.refs.copy_within(first.., at);
                    s.refs.truncate(first);
                } else {
                    s.start[i0 as usize] = first as u32;
                }
                s.count[i0 as usize] = n;
                s.count[i1 as usize] = 0;
                break;
            }
        }
        if deleted == 0 && round >= RAMP {
            break;
        }
    }
    for (p, q) in points.iter_mut().zip(&s.pos) {
        *p = q.map(|c| c as f32);
    }
    *faces = s.tris.iter().filter(|t| !t.deleted).map(|t| t.v).collect();
}
