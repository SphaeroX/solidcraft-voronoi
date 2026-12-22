//! Organic Voronoi skin: the body's surface becomes a shell of given thickness with geodesic
//! Voronoi openings whose corners are rounded and whose edges are half-round rims.
//! The result is a closed, checked triangle mesh (written as 3MF and inserted by the host as a mesh body).

use crate::art::{self, smoothstep, Art, Fade, Flow, Kind, Relief};
use crate::geom::Rng;
use crate::surf::{build_graph, partition, Graph, Surf, P3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3) -> P3 {
    let l = len(a);
    if l < 1e-12 { [0.0, 0.0, 1.0] } else { mul(a, 1.0 / l) }
}
fn lerp(a: P3, b: P3, t: f64) -> P3 {
    add(a, mul(sub(b, a), t))
}

#[derive(Clone)]
pub struct SkinSettings {
    /// technical body: its sharp edges stay crisp, and `frame` puts a web along each of them
    pub crisp: bool,
    pub frame: bool,
    pub cell_size: f64,
    /// visible web width between two openings (mm)
    pub web: f64,
    /// shell thickness (mm)
    pub thickness: f64,
    pub relax: usize,
    pub seed: u64,
    pub max_cells: usize,
    /// 0..1: how round the opening corners are
    pub round: f64,
    /// surface smoothing passes before the openings are cut (faceted meshes)
    pub smooth: usize,
    pub max_vertices: usize,
    /// segments of the half-round rim
    pub rim_segments: usize,
    /// edge length of the working mesh; 0 = automatic
    pub edge: f64,
    /// solid band at the bottom (mm above the lowest point; 0 = none)
    pub base: f64,
    /// smallest visible web and wall the printer can make (mm)
    pub min_web: f64,
    pub min_wall: f64,
    /// stop early and report the edge length that fits this many triangles (0 = no limit)
    pub tri_budget: usize,
    /// cell-size gradient: 0 off, 1 fine at the bottom, 2 fine at the top, 3 fine at the attractor points
    pub grad_mode: u8,
    /// largest cells = cell_size * grad_factor
    pub grad_factor: f64,
    pub attractors: Vec<P3>,
    /// extra web width where three cells meet (share of the web)
    pub node_boost: f64,
    /// points around which the skin stays closed, and the radius of those regions (mm)
    pub keep_points: Vec<P3>,
    pub keep_radius: f64,
    /// limit the overhang at the top of the openings to 45 degrees (teardrop openings, for FDM)
    pub overhang: bool,
    /// open the top: everything within this height below the highest point is cut away (vases, lamps)
    pub open_top: f64,
    /// design elements (flow, merged cells, fine net, relief ...)
    pub art: Art,
}

/// Where the cells are. Found once on a coarse mesh, so it is quick and does not depend on the mesh quality.
#[derive(Clone, Default)]
pub struct Layout {
    pub seeds: Vec<P3>,
    pub group: Vec<usize>,
    /// seeds of the fine net and the cell they belong to
    pub subs: Vec<(P3, usize)>,
    /// edge length that meets the triangle budget
    pub edge: f64,
    /// the body is symmetric and the seeds were mirrored
    pub mirrored: bool,
}

/// What the plugin measured on its own result.
#[derive(Default, Clone)]
pub struct MeshCheck {
    pub open_edges: usize,
    pub bad_edges: usize,
    pub parts: usize,
    /// parts seen from outside (without the inner walls of closed hollow shells)
    pub outer_parts: usize,
    pub degenerate: usize,
    pub duplicate_vertices: usize,
    pub inverted_inner: usize,
    pub min_angle_deg: f64,
    pub share_below_10deg: f64,
    pub volume_mm3: f64,
    pub thin_wall_vertices: usize,
    pub min_wall_mm: f64,
    pub min_web_mm: f64,
}

pub struct SkinOut {
    pub verts: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    pub triangles: usize,
    pub cells: usize,
    pub cell_size: f64,
    pub holes: usize,
    /// opening outlines on the surface (for a light preview)
    pub outlines: Vec<Vec<P3>>,
    /// set (with an empty mesh) when the triangle budget would be exceeded: use this edge length
    pub need_edge: Option<f64>,
    pub check: MeshCheck,
    pub edge: f64,
    pub layout: Option<Layout>,
}

/// Geodesic distance to the three nearest seeds of different cells (multi-label Dijkstra).
fn three_nearest(g: &Graph, seeds: &[usize]) -> art::Near {
    const K: usize = 3;
    let n = g.nb.len();
    let mut d = vec![[f64::INFINITY; K]; n];
    let mut lab = vec![[usize::MAX; K]; n];
    let mut h = BinaryHeap::new();
    for (i, &sv) in seeds.iter().enumerate() {
        if lab[sv][0] == usize::MAX {
            d[sv][0] = 0.0;
            lab[sv][0] = i;
            h.push(Reverse((0u64, sv, i)));
        }
    }
    while let Some(Reverse((xb, v, l))) = h.pop() {
        let x = f64::from_bits(xb);
        if !(0..K).any(|k| lab[v][k] == l && d[v][k] == x) {
            continue;
        }
        for &(w, len) in &g.nb[v] {
            let nd = x + len;
            let mut changed = false;
            if let Some(k) = (0..K).find(|&k| lab[w][k] == l) {
                if nd < d[w][k] {
                    d[w][k] = nd;
                    changed = true;
                }
            } else if nd < d[w][K - 1] {
                d[w][K - 1] = nd;
                lab[w][K - 1] = l;
                changed = true;
            }
            if changed {
                // keep the slots sorted
                for k in (1..K).rev() {
                    if d[w][k] < d[w][k - 1] {
                        d[w].swap(k, k - 1);
                        lab[w].swap(k, k - 1);
                    }
                }
                h.push(Reverse((nd.to_bits(), w, l)));
            }
        }
    }
    (0..n).map(|v| [(d[v][0], lab[v][0]), (d[v][1], lab[v][1]), (d[v][2], lab[v][2])]).collect()
}

/// Triangles around each vertex.
fn vertex_tris(nv: usize, tris: &[[usize; 3]]) -> Vec<Vec<u32>> {
    let mut vt = vec![Vec::new(); nv];
    for (i, t) in tris.iter().enumerate() {
        for &v in t {
            vt[v].push(i as u32);
        }
    }
    vt
}

/// Fast marching on the triangle mesh (Tsitsiklis update): geodesic distance from given start
/// values (INF = not a start). Much smoother than distances along the mesh edges.
fn fmm(pos: &[P3], tris: &[[usize; 3]], vt: &[Vec<u32>], init: &[f64], limit: f64) -> Vec<f64> {
    let n = pos.len();
    let mut d = init.to_vec();
    let mut known = vec![false; n];
    let mut h = BinaryHeap::new();
    for v in 0..n {
        if d[v].is_finite() {
            h.push(Reverse((d[v].to_bits(), v)));
        }
    }
    // arrival at a from the segment p-q with times dp, dq
    let upd = |a: P3, p: P3, q: P3, dp: f64, dq: f64| -> f64 {
        let mut best = (dp + len(sub(p, a))).min(dq + len(sub(q, a)));
        let e = sub(q, p);
        let l = len(e);
        if l < 1e-12 {
            return best;
        }
        let c = -(dq - dp) / l;
        if c.abs() < 0.999 {
            let u = mul(e, 1.0 / l);
            let w0 = sub(p, a);
            let al = dot(w0, u);
            let hh = len(sub(w0, mul(u, al)));
            let t = ((c * hh / (1.0 - c * c).sqrt() - al) / l).clamp(0.0, 1.0);
            let val = dp + t * (dq - dp) + len(add(w0, mul(e, t)));
            best = best.min(val);
        }
        best
    };
    while let Some(Reverse((xb, v))) = h.pop() {
        let x = f64::from_bits(xb);
        if known[v] || x > d[v] {
            continue;
        }
        known[v] = true;
        if x > limit {
            continue;
        }
        for &ti in &vt[v] {
            let t = tris[ti as usize];
            for k in 0..3 {
                let a = t[k];
                if known[a] {
                    continue;
                }
                let (p, q) = (t[(k + 1) % 3], t[(k + 2) % 3]);
                let cand = if known[p] && known[q] {
                    upd(pos[a], pos[p], pos[q], d[p], d[q])
                } else if known[p] {
                    d[p] + len(sub(pos[p], pos[a]))
                } else if known[q] {
                    d[q] + len(sub(pos[q], pos[a]))
                } else {
                    continue;
                };
                if cand < d[a] {
                    d[a] = cand;
                    h.push(Reverse((cand.to_bits(), a)));
                }
            }
        }
    }
    d
}

/// Start values for a distance from the level set {field = level}: interpolated along crossing edges.
fn level_init(tris: &[[usize; 3]], pos: &[P3], field: &[f64], level: f64, inside: impl Fn(f64) -> bool) -> Vec<f64> {
    let mut init = vec![f64::INFINITY; pos.len()];
    for t in tris {
        for k in 0..3 {
            let (u, v) = (t[k], t[(k + 1) % 3]);
            let (iu, iv) = (inside(field[u]), inside(field[v]));
            if iu != iv {
                let (fu, fv) = (field[u] - level, field[v] - level);
                let tt = (fu / (fu - fv)).clamp(0.0, 1.0);
                let l = len(sub(pos[v], pos[u]));
                // the outside end gets its distance to the crossing; the set itself is 0
                if iu {
                    init[v] = init[v].min((1.0 - tt) * l);
                } else {
                    init[u] = init[u].min(tt * l);
                }
            }
        }
    }
    for v in 0..pos.len() {
        if inside(field[v]) {
            init[v] = 0.0;
        }
    }
    init
}

/// Uniform grid over the triangles, for "how far to the opposite wall" rays.
struct TriGrid {
    lo: P3,
    cell: f64,
    dim: [usize; 3],
    cells: Vec<Vec<u32>>,
}
impl TriGrid {
    fn new(pos: &[P3], tris: &[[usize; 3]], cell: f64) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let dim = [0, 1, 2].map(|k| (((hi[k] - lo[k]) / cell).ceil() as usize).clamp(1, 160));
        let mut cells = vec![Vec::new(); dim[0] * dim[1] * dim[2]];
        let ci = |x: f64, k: usize| (((x - lo[k]) / cell).floor().max(0.0) as usize).min(dim[k] - 1);
        for (ti, t) in tris.iter().enumerate() {
            let (mut a, mut b) = ([usize::MAX; 3], [0usize; 3]);
            for &v in t {
                for k in 0..3 {
                    let c = ci(pos[v][k], k);
                    a[k] = a[k].min(c);
                    b[k] = b[k].max(c);
                }
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        cells[(z * dim[1] + y) * dim[0] + x].push(ti as u32);
                    }
                }
            }
        }
        TriGrid { lo, cell, dim, cells }
    }
    /// Distance from `p` to the nearest triangle, searched up to `r` (returns `r` when none is closer).
    fn near_dist(&self, pos: &[P3], tris: &[[usize; 3]], p: P3, r: f64) -> f64 {
        let mut best = r;
        let lo = [0, 1, 2].map(|k| (((p[k] - r - self.lo[k]) / self.cell).floor().max(0.0) as usize).min(self.dim[k] - 1));
        let hi = [0, 1, 2].map(|k| (((p[k] + r - self.lo[k]) / self.cell).floor().max(0.0) as usize).min(self.dim[k] - 1));
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    for &ti in &self.cells[(z * self.dim[1] + y) * self.dim[0] + x] {
                        let t = tris[ti as usize];
                        best = best.min(point_tri(p, pos[t[0]], pos[t[1]], pos[t[2]]));
                    }
                }
            }
        }
        best
    }
    /// Distance along `dir` from `o` to the first triangle (not touching vertex `skip`), up to `maxd`.
    fn ray(&self, pos: &[P3], tris: &[[usize; 3]], o: P3, dir: P3, skip: usize, maxd: f64, mind: f64) -> f64 {
        let mut best = maxd;
        let mut seen: Vec<u32> = Vec::new();
        let steps = ((maxd / (0.5 * self.cell)).ceil() as usize).max(1);
        let mut last = usize::MAX;
        for s in 0..=steps {
            let p = add(o, mul(dir, (s as f64 * 0.5 * self.cell).min(maxd)));
            if (s as f64) * 0.5 * self.cell > best + self.cell {
                break;
            }
            let c = [0, 1, 2].map(|k| ((p[k] - self.lo[k]) / self.cell).floor());
            if (0..3).any(|k| c[k] < 0.0 || c[k] >= self.dim[k] as f64) {
                continue;
            }
            let id = ((c[2] as usize) * self.dim[1] + c[1] as usize) * self.dim[0] + c[0] as usize;
            if id == last {
                continue;
            }
            last = id;
            for &ti in &self.cells[id] {
                if seen.contains(&ti) {
                    continue;
                }
                seen.push(ti);
                let t = tris[ti as usize];
                if t.contains(&skip) {
                    continue;
                }
                // Moeller-Trumbore
                let (a, b, c2) = (pos[t[0]], pos[t[1]], pos[t[2]]);
                let e1 = sub(b, a);
                let e2 = sub(c2, a);
                let pv = cross(dir, e2);
                let det = dot(e1, pv);
                if det.abs() < 1e-12 {
                    continue;
                }
                let inv = 1.0 / det;
                let tv = sub(o, a);
                let u = dot(tv, pv) * inv;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let qv = cross(tv, e1);
                let v = dot(dir, qv) * inv;
                if v < 0.0 || u + v > 1.0 {
                    continue;
                }
                let dd = dot(e2, qv) * inv;
                if dd > mind && dd < best {
                    best = dd;
                }
            }
        }
        best
    }
}

const STRETCH_MAX: f64 = 1.0;

/// Distance from a point to a triangle.
fn point_tri(p: P3, a: P3, b: P3, c: P3) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return len(ap);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return len(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return len(sub(p, add(a, mul(ab, v))));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return len(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return len(sub(p, add(a, mul(ac, w))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return len(sub(p, add(b, mul(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    len(sub(p, add(a, add(mul(ab, v), mul(ac, w)))))
}

fn min_angle(a: P3, b: P3, c: P3) -> f64 {
    let mut m = f64::INFINITY;
    for (p, q, r) in [(a, b, c), (b, c, a), (c, a, b)] {
        let u = sub(q, p);
        let w = sub(r, p);
        let x = (dot(u, w) / (len(u) * len(w)).max(1e-12)).clamp(-1.0, 1.0);
        m = m.min(x.acos());
    }
    m
}

/// Triangles of a cut polygon (3 or 4 corners); a quad is split along its better diagonal.
fn split(p: &[usize], pos: &[P3]) -> Vec<[usize; 3]> {
    if p.len() == 3 {
        return vec![[p[0], p[1], p[2]]];
    }
    if p.len() == 4 {
        let a = min_angle(pos[p[0]], pos[p[1]], pos[p[2]]).min(min_angle(pos[p[0]], pos[p[2]], pos[p[3]]));
        let b = min_angle(pos[p[1]], pos[p[2]], pos[p[3]]).min(min_angle(pos[p[1]], pos[p[3]], pos[p[0]]));
        return if a >= b { vec![[p[0], p[1], p[2]], [p[0], p[2], p[3]]] } else { vec![[p[1], p[2], p[3]], [p[1], p[3], p[0]]] };
    }
    (1..p.len() - 1).map(|i| [p[0], p[i], p[i + 1]]).collect()
}

/// Check the finished mesh: edges, parts, degenerate triangles after 3-decimal rounding, angles, volume.
fn check_mesh(verts: &[[f32; 3]], tris: &[[u32; 3]], c: &mut MeshCheck) {
    let mut und: HashMap<(u32, u32), (u32, u32)> = HashMap::with_capacity(tris.len() * 2);
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let e = und.entry(if a < b { (a, b) } else { (b, a) }).or_insert((0, 0));
            if a < b { e.0 += 1 } else { e.1 += 1 }
        }
    }
    for (_, (f, r)) in &und {
        let n = f + r;
        if n == 1 {
            c.open_edges += 1;
        } else if !(*f == 1 && *r == 1) {
            c.bad_edges += 1;
        }
    }
    // parts (union-find over vertices)
    let mut par: Vec<u32> = (0..verts.len() as u32).collect();
    fn find(p: &mut [u32], mut x: u32) -> u32 {
        while p[x as usize] != x {
            p[x as usize] = p[p[x as usize] as usize];
            x = p[x as usize];
        }
        x
    }
    for t in tris {
        let a = find(&mut par, t[0]);
        for &v in &t[1..] {
            let b = find(&mut par, v);
            if a != b {
                par[b as usize] = a;
            }
        }
    }
    // signed volume per part: the inner wall of a closed hollow shell is negative
    let mut roots: HashMap<u32, f64> = HashMap::new();
    for t in tris {
        let [p, q, r] = t.map(|i| verts[i as usize].map(|x| x as f64));
        *roots.entry(find(&mut par, t[0])).or_insert(0.0) += dot(p, cross(q, r));
    }
    c.parts = roots.len();
    c.outer_parts = roots.values().filter(|v| **v > 0.0).count();
    let q = |p: [f32; 3]| [0, 1, 2].map(|k| (p[k] as f64 * 1000.0).round() as i64);
    let mut seenp: HashMap<[i64; 3], u32> = HashMap::with_capacity(verts.len());
    for (i, v) in verts.iter().enumerate() {
        if seenp.insert(q(*v), i as u32).is_some() {
            c.duplicate_vertices += 1;
        }
    }
    let mut minang = 180.0f64;
    let mut below = 0usize;
    let mut vol = 0.0;
    for t in tris {
        let p = t.map(|i| q(verts[i as usize]).map(|x| x as f64 / 1000.0));
        let cr = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        if len(cr) < 1e-9 {
            c.degenerate += 1;
            continue;
        }
        vol += dot(p[0], cross(p[1], p[2])) / 6.0;
        let mut tmin = 180.0f64;
        for k in 0..3 {
            let u = sub(p[(k + 1) % 3], p[k]);
            let w = sub(p[(k + 2) % 3], p[k]);
            let a = (dot(u, w) / (len(u) * len(w)).max(1e-12)).clamp(-1.0, 1.0).acos().to_degrees();
            tmin = tmin.min(a);
        }
        minang = minang.min(tmin);
        if tmin < 10.0 {
            below += 1;
        }
    }
    c.min_angle_deg = minang;
    c.share_below_10deg = below as f64 / tris.len().max(1) as f64;
    c.volume_mm3 = vol;
}


/// Mark vertices on open mesh borders (edge used by one triangle): they are not smoothed.
fn border_vertices(s: &Surf) -> Vec<bool> {
    let mut cnt: HashMap<(usize, usize), u32> = HashMap::new();
    for t in &s.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *cnt.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += 1;
        }
    }
    let mut bv = vec![false; s.pos.len()];
    for ((a, b), c) in cnt {
        if c == 1 {
            bv[a] = true;
            bv[b] = true;
        }
    }
    bv
}

/// Sharp edges: for each vertex the number of crease edges and the sum of the neighbours along them.
fn creases(s: &Surf) -> Vec<(u8, [usize; 2])> {
    let mut el: Vec<(usize, usize, usize)> = Vec::with_capacity(s.tris.len() * 3);
    for (ti, t) in s.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            el.push((a.min(b), a.max(b), ti));
        }
    }
    el.sort_unstable();
    let n = |ti: usize| {
        let t = s.tris[ti];
        unit(cross(sub(s.pos[t[1]], s.pos[t[0]]), sub(s.pos[t[2]], s.pos[t[0]])))
    };
    let lim = 38f64.to_radians().cos();
    let mut c = vec![(0u8, [0usize; 2]); s.pos.len()];
    for w in el.windows(2) {
        if (w[0].0, w[0].1) == (w[1].0, w[1].1) && dot(n(w[0].2), n(w[1].2)) < lim {
            for (v, o) in [(w[0].0, w[0].1), (w[0].1, w[0].0)] {
                if c[v].0 < 2 {
                    let k = c[v].0 as usize;
                    c[v].1[k] = o;
                }
                c[v].0 = c[v].0.saturating_add(1);
            }
        }
    }
    c
}

/// A technical part: long sharp edges and hardly any half-sharp ones (figures have those everywhere).
pub fn technical(s: &Surf) -> bool {
    let mut el: Vec<(usize, usize, usize)> = Vec::with_capacity(s.tris.len() * 3);
    let mut n = Vec::with_capacity(s.tris.len());
    for (ti, t) in s.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            el.push((a.min(b), a.max(b), ti));
        }
        n.push(unit(cross(sub(s.pos[t[1]], s.pos[t[0]]), sub(s.pos[t[2]], s.pos[t[0]]))));
    }
    el.sort_unstable();
    let (mut sharp, mut mid) = (0.0, 0.0);
    for w in el.windows(2) {
        if (w[0].0, w[0].1) == (w[1].0, w[1].1) {
            let c = dot(n[w[0].2], n[w[1].2]);
            let l = len(sub(s.pos[w[0].0], s.pos[w[0].1]));
            if c < 38f64.to_radians().cos() {
                sharp += l;
            } else if c < 15f64.to_radians().cos() {
                mid += l;
            }
        }
    }
    sharp > s.area().sqrt() && mid < 0.5 * sharp
}

/// Number of separate shells of the surface.
pub fn shells(s: &Surf) -> usize {
    let mut par: Vec<usize> = (0..s.pos.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for t in &s.tris {
        for k in 1..3 {
            let (a, b) = (find(&mut par, t[0]), find(&mut par, t[k]));
            par[b] = a;
        }
    }
    let r: std::collections::HashSet<usize> = s.tris.iter().map(|t| find(&mut par, t[0])).collect();
    r.len()
}

/// Does the mesh have open borders (holes in its surface)?
pub fn open_border(s: &Surf) -> bool {
    border_vertices(s).iter().any(|&b| b)
}

/// Flat standing surface with a clean outline: the points next to the height `z0 + dz` slide onto that
/// contour, then everything below goes down to `z0`.
fn foot(s: &mut Surf, dz: f64) {
    let z0 = s.pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let zc = z0 + dz;
    let mut to: Vec<(P3, f64)> = vec![([0.0; 3], 0.0); s.pos.len()];
    for t in &s.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (da, db) = (s.pos[a][2] - zc, s.pos[b][2] - zc);
            if a < b && da * db < 0.0 {
                let u = da / (da - db);
                let q = lerp(s.pos[a], s.pos[b], u);
                let v = if u < 0.5 { a } else { b };
                to[v] = (add(to[v].0, q), to[v].1 + 1.0);
            }
        }
    }
    for (v, (q, n)) in to.into_iter().enumerate() {
        if n > 0.0 {
            s.pos[v] = mul(q, 1.0 / n);
        }
        if s.pos[v][2] < zc + 1e-6 {
            s.pos[v][2] = z0;
        }
    }
}

/// Better triangles without changing the shape: edge flips on flat spots, then tangential relaxation.
fn improve(s: &mut Surf, passes: usize, relax: bool) {
    let fixed = border_vertices(s);
    let nrm = |p: &[P3], t: [usize; 3]| unit(cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])));
    let cos_flat = 20f64.to_radians().cos();
    for _ in 0..passes {
        // sorted edge list (edge -> triangles); much faster than a hash map here
        let mut el: Vec<(usize, usize, usize)> = Vec::with_capacity(s.tris.len() * 3);
        for (ti, t) in s.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                el.push((a.min(b), a.max(b), ti));
            }
        }
        el.sort_unstable();
        let mut touched = vec![false; s.tris.len()];
        let mut flips = 0;
        let mut i0 = 0;
        while i0 < el.len() {
            let key = (el[i0].0, el[i0].1);
            let mut i9 = i0 + 1;
            while i9 < el.len() && (el[i9].0, el[i9].1) == key {
                i9 += 1;
            }
            let two = i9 - i0 == 2;
            let ts = [el[i0].2, el[i9 - 1].2];
            i0 = i9;
            if !two || touched[ts[0]] || touched[ts[1]] {
                continue;
            }
            let (i1, i2) = (ts[0], ts[1]);
            let t1 = s.tris[i1];
            // rotate t1 so that it reads a, b, c with the shared edge a -> b
            let k1 = (0..3).find(|&k| {
                let (x, y) = (t1[k], t1[(k + 1) % 3]);
                (x, y) == key || (y, x) == key
            });
            let Some(k1) = k1 else { continue };
            let (a, b, c) = (t1[k1], t1[(k1 + 1) % 3], t1[(k1 + 2) % 3]);
            let t2 = s.tris[i2];
            let Some(k2) = (0..3).find(|&k| t2[k] == b && t2[(k + 1) % 3] == a) else { continue };
            let d = t2[(k2 + 2) % 3];
            if c == d || el.binary_search_by(|e| (e.0, e.1).cmp(&(c.min(d), c.max(d)))).is_ok() {
                continue;
            }
            let (mut n1, mut n2) = (nrm(&s.pos, t1), nrm(&s.pos, t2));
            // a needle has no direction of its own: it belongs to its neighbour's plane
            if min_angle(s.pos[a], s.pos[b], s.pos[c]) < 0.06 {
                n1 = n2;
            } else if min_angle(s.pos[b], s.pos[a], s.pos[d]) < 0.06 {
                n2 = n1;
            }
            if dot(n1, n2) < cos_flat {
                continue;
            }
            let before = min_angle(s.pos[a], s.pos[b], s.pos[c]).min(min_angle(s.pos[b], s.pos[a], s.pos[d]));
            let (u1, u2) = ([a, d, c], [d, b, c]);
            let after = min_angle(s.pos[a], s.pos[d], s.pos[c]).min(min_angle(s.pos[d], s.pos[b], s.pos[c]));
            let navg = unit(add(n1, n2));
            if after > before * 1.1 && dot(nrm(&s.pos, u1), navg) > 0.5 && dot(nrm(&s.pos, u2), navg) > 0.5 {
                s.tris[i1] = u1;
                s.tris[i2] = u2;
                touched[i1] = true;
                touched[i2] = true;
                flips += 1;
            }
        }
        if !relax {
            if flips == 0 {
                break;
            }
            continue;
        }
        // tangential relaxation (vertex normals from the faces)
        let g = build_graph(s);
        let cr = creases(s);
        let old = s.pos.clone();
        for v in 0..old.len() {
            if fixed[v] || g.nb[v].len() < 3 {
                continue;
            }
            // points on a sharp edge only slide along it, corners stay
            if cr[v].0 > 0 {
                if cr[v].0 == 2 {
                    let (a, b) = (old[cr[v].1[0]], old[cr[v].1[1]]);
                    let u = unit(sub(b, a));
                    if dot(unit(sub(old[v], a)), unit(sub(b, old[v]))) > 0.8 {
                        s.pos[v] = add(old[v], mul(u, 0.5 * dot(sub(lerp(a, b, 0.5), old[v]), u)));
                    }
                }
                continue;
            }
            let c = mul(g.nb[v].iter().fold([0.0; 3], |acc, &(w, _)| add(acc, old[w])), 1.0 / g.nb[v].len() as f64);
            let mv = mul(sub(c, old[v]), 0.5);
            let n = g.normal[v];
            s.pos[v] = add(old[v], sub(mv, mul(n, dot(mv, n))));
        }
        if flips == 0 {
            break;
        }
    }
}

/// Taubin smoothing (no shrinking), uniform weights.
fn taubin(s: &mut Surf, g: &Graph, iters: usize, crisp: Option<&[(u8, [usize; 2])]>) {
    let mut fixed = border_vertices(s);
    if let Some(c) = crisp {
        for v in 0..fixed.len() {
            fixed[v] |= c[v].0 > 0;
        }
    }
    for _ in 0..iters {
        for &f in &[0.5, -0.53] {
            let old = s.pos.clone();
            for v in 0..old.len() {
                if fixed[v] || g.nb[v].is_empty() {
                    continue;
                }
                let mut c = [0.0; 3];
                for &(w, _) in &g.nb[v] {
                    c = add(c, old[w]);
                }
                c = mul(c, 1.0 / g.nb[v].len() as f64);
                s.pos[v] = add(old[v], mul(sub(c, old[v]), f));
            }
        }
    }
}

/// Connected components of the vertices where `keep` holds.
fn components(g: &Graph, keep: &[bool]) -> Vec<Vec<usize>> {
    let n = keep.len();
    let mut seen = vec![false; n];
    let mut out = Vec::new();
    for s in 0..n {
        if !keep[s] || seen[s] {
            continue;
        }
        let mut comp = vec![s];
        seen[s] = true;
        let mut i = 0;
        while i < comp.len() {
            let v = comp[i];
            i += 1;
            for &(w, _) in &g.nb[v] {
                if keep[w] && !seen[w] {
                    seen[w] = true;
                    comp.push(w);
                }
            }
        }
        out.push(comp);
    }
    out
}

/// Cell size from the local thickness of the body: small cells on ears, paws and legs, large ones on the trunk.
fn detail_field(s: &Surf, g: &Graph, factor: f64) -> Vec<f64> {
    let nv = s.pos.len();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &s.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = len(sub(hi, lo));
    let grid = TriGrid::new(&s.pos, &s.tris, diag / 40.0);
    let step = (nv / 5000).max(1);
    let mut val = vec![f64::NAN; nv];
    let mut all = Vec::new();
    for v in (0..nv).step_by(step) {
        let x = grid.ray(&s.pos, &s.tris, s.pos[v], mul(g.normal[v], -1.0), v, diag, 0.004 * diag);
        if x.is_finite() && x < diag {
            val[v] = x;
            all.push(x);
        }
    }
    if all.len() < 20 {
        return vec![1.0; nv];
    }
    all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (a, b) = (all[all.len() / 12], all[all.len() * 6 / 10]);
    // spread to all points, then smooth: no jumps between small and large cells
    for it in 0..60 {
        let old = val.clone();
        for v in 0..nv {
            let (mut c, mut k) = (0.0, 0.0);
            for &(w, _) in &g.nb[v] {
                if !old[w].is_nan() {
                    c += old[w];
                    k += 1.0;
                }
            }
            if k > 0.0 {
                val[v] = if old[v].is_nan() { c / k } else if it < 4 { old[v] } else { 0.5 * old[v] + 0.5 * c / k };
            }
        }
    }
    val.iter().map(|&x| 1.0 + (factor - 1.0) * smoothstep(a, b.max(a * 1.05), if x.is_nan() { b } else { x })).collect()
}

/// Height of the relief at each point, from the distance to the cell border.
#[allow(clippy::too_many_arguments)]
fn relief_field(s: &Surf, g: &Graph, own: &[usize], b: &[f64], cells: usize, art: &Art, hw: f64, h: f64, on: impl Fn(usize) -> bool) -> Vec<f64> {
    let nv = s.pos.len();
    let mut rad = vec![0.0f64; cells];
    for v in 0..nv {
        if own[v] < cells {
            rad[own[v]] = rad[own[v]].max(b[v]);
        }
    }
    let mut avg: Vec<f64> = rad.iter().cloned().filter(|x| *x > 0.0).collect();
    avg.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = avg.get(avg.len() / 2).copied().unwrap_or(1.0).max(1e-9);
    // thin parts (ears, tails) carry only a low relief: at most a sixth of the local thickness
    let mut top = vec![(0.0f64, usize::MAX); cells];
    for v in 0..nv {
        if own[v] < cells && b[v] > top[own[v]].0 {
            top[own[v]] = (b[v], v);
        }
    }
    let grid = TriGrid::new(&s.pos, &s.tris, 4.0 * h);
    let cap: Vec<f64> = top
        .iter()
        .map(|&(_, v)| {
            if v == usize::MAX {
                return 0.0;
            }
            let hit = grid.ray(&s.pos, &s.tris, s.pos[v], mul(g.normal[v], -1.0), v, 12.0 * art.relief_height, 0.5 * h);
            (hit / 6.0).min(art.relief_height * 2.0)
        })
        .collect();
    let mut o: Vec<f64> = (0..nv)
        .map(|v| {
            if own[v] >= cells || !on(own[v]) {
                return 0.0;
            }
            let r = rad[own[v]].max(1e-9);
            // blunt the crease at the border a little, so the mesh can follow it
            let x = (b[v] * b[v] + 0.5 * h * h).sqrt() - 0.7 * h;
            let u = (x / r).clamp(0.0, 1.0);
            let hc = (art.relief_height * (r / med).min(1.4)).min(cap[own[v]]); // small cells rise less
            match art.relief {
                Relief::Cushion => hc * (1.0 - (1.0 - u).powi(3)),
                Relief::Hammered => -hc * u * (2.0 - u),
                Relief::Veins => art.relief_height.min(cap[own[v]]) * (1.0 - smoothstep(0.0, 1.0, b[v] / hw)),
                Relief::None => 0.0,
            }
        })
        .collect();
    for _ in 0..if art.relief == Relief::Hammered { 1 } else { 3 } {
        let old = o.clone();
        for v in 0..nv {
            if !g.nb[v].is_empty() {
                o[v] = 0.5 * old[v] + 0.5 * g.nb[v].iter().map(|x| old[x.0]).sum::<f64>() / g.nb[v].len() as f64;
            }
        }
    }
    o
}

/// The borders of the cells as closed lines on the surface (preview of a relief, which has no openings).
fn cell_loops(s: &Surf, own: &[usize], cells: usize) -> Vec<Vec<P3>> {
    // per cell: from crossed mesh edge to crossed mesh edge, through each triangle on the border
    let mut next: Vec<HashMap<(usize, usize), (usize, usize)>> = vec![HashMap::new(); cells];
    for t in &s.tris {
        let t = [t[0] as usize, t[1] as usize, t[2] as usize];
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let o = own[a];
            if o >= cells {
                continue;
            }
            let key = |x: usize, y: usize| (x.min(y), x.max(y));
            if own[b] != o && own[c] != o {
                next[o].insert(key(a, b), key(a, c));
            } else if own[b] == o && own[c] != o {
                next[o].insert(key(b, c), key(a, c));
            }
        }
    }
    let mut out = Vec::new();
    for mut m in next {
        while let Some(&s0) = m.keys().min() {
            let (mut lp, mut e) = (Vec::new(), s0);
            while let Some(n) = m.remove(&e) {
                lp.push(mul(add(s.pos[e.0], s.pos[e.1]), 0.5));
                e = n;
            }
            let n = lp.len();
            if n < 6 {
                continue;
            }
            for _ in 0..3 {
                let old: Vec<P3> = lp.clone();
                for i in 0..n {
                    lp[i] = add(mul(old[i], 0.5), mul(add(old[(i + 1) % n], old[(i + n - 1) % n]), 0.25));
                }
            }
            // a gap to the neighbours, and clockwise seen from outside like the openings
            let c = mul(lp.iter().fold([0.0; 3], |a, &q| add(a, q)), 1.0 / n as f64);
            out.push(lp.iter().rev().map(|&q| add(c, mul(sub(q, c), 0.92))).collect());
        }
    }
    out
}

/// Lowers the relief where moving the points along their normals would fold a triangle.
fn settle(pos: &[P3], nrm: &[P3], tris: &[[usize; 3]], disp: &mut [f64]) -> usize {
    let mut left = 0;
    for round in 0..14 {
        let mut bad = vec![false; pos.len()];
        left = 0;
        for t in tris {
            let q = t.map(|v| add(pos[v], mul(nrm[v], disp[v])));
            let n0 = unit(cross(sub(pos[t[1]], pos[t[0]]), sub(pos[t[2]], pos[t[0]])));
            let c1 = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            if dot(n0, unit(c1)) < 0.25 || min_angle(q[0], q[1], q[2]) < 0.03 {
                if t.iter().any(|&v| disp[v] != 0.0) {
                    left += 1;
                    t.iter().for_each(|&v| bad[v] = true);
                }
            }
        }
        if left == 0 {
            break;
        }
        for v in 0..pos.len() {
            if bad[v] {
                disp[v] = if round > 10 { 0.0 } else { disp[v] * 0.6 };
            }
        }
    }
    left
}

/// The closed body with a shaped surface (no openings).
#[allow(clippy::too_many_arguments)]
fn relief_body(s: &Surf, g: &Graph, mut disp: Vec<f64>, st: &SkinSettings, zmin: f64, cells: usize, d: f64, h: f64, mut out: SkinOut) -> Option<SkinOut> {
    if st.tri_budget > 0 && s.tris.len() as f64 > 1.3 * st.tri_budget as f64 {
        out.need_edge = Some(h * (s.tris.len() as f64 / st.tri_budget as f64).sqrt() * 1.03);
        return Some(out);
    }
    for v in 0..s.pos.len() {
        // flat standing surface; the relief starts softly above the base band
        let z = s.pos[v][2] - zmin;
        disp[v] *= smoothstep(0.3 * st.base, st.base + 0.5, z.max(if st.base > 0.0 { 0.0 } else { 1.0 }));
    }
    settle(&s.pos, &g.normal, &s.tris, &mut disp);
    out.verts = (0..s.pos.len())
        .map(|v| {
            let p = add(s.pos[v], mul(g.normal[v], disp[v]));
            [p[0] as f32, p[1] as f32, p[2].max(zmin) as f32]
        })
        .collect();
    out.tris = s.tris.iter().map(|t| t.map(|v| v as u32)).collect();
    out.triangles = out.tris.len();
    out.cells = cells;
    out.cell_size = d;
    out.holes = 0;
    out.check = MeshCheck { min_wall_mm: st.thickness, min_web_mm: st.web, ..Default::default() };
    check_mesh(&out.verts, &out.tris, &mut out.check);
    Some(out)
}

/// Edge length that resolves the webs well (before any size budget).
pub fn auto_edge(st: &SkinSettings) -> f64 {
    let hw0 = ((st.web - st.thickness) * 0.5).max(0.25 * st.web).max(0.2 * st.thickness);
    if st.art.relief_only {
        return (st.cell_size / 16.0).max(0.25);
    }
    let cell = if st.art.lace > 0.0 { st.cell_size * st.art.lace_ratio } else { st.cell_size };
    (cell / 10.0).min(st.web / 3.0).min(hw0 * 1.5).max(0.25)
}

/// Even triangles before anything else: reduced meshes and CAD bodies come with long needles and tiny
/// slivers. Splits long edges, collapses short ones (only where the shape does not change), flips.
pub fn even_out(input: &Surf) -> Surf {
    let mut s = Surf { pos: input.pos.clone(), tris: input.tris.clone() };
    let area: f64 = s.tris.iter().map(|t| 0.5 * len(cross(sub(s.pos[t[1]], s.pos[t[0]]), sub(s.pos[t[2]], s.pos[t[0]])))).sum();
    let l = (area / (0.433 * 18_000.0)).sqrt();
    let (mut needles, mut covered) = (0, 0.0);
    for t in &s.tris {
        if min_angle(s.pos[t[0]], s.pos[t[1]], s.pos[t[2]]) < 0.2 {
            needles += 1;
            covered += 0.5 * len(cross(sub(s.pos[t[1]], s.pos[t[0]]), sub(s.pos[t[2]], s.pos[t[0]])));
        }
    }
    if needles * 25 < s.tris.len() && covered < 0.04 * area {
        return s; // already even
    }
    for _ in 0..4 {
        collapse(&mut s, 0.6 * l);
        improve(&mut s, 2, true);
        s.refine(1.5 * l, 60_000);
        improve(&mut s, 2, true);
    }
    collapse(&mut s, 0.5 * l);
    improve(&mut s, 2, true);
    s
}

/// Collapses edges shorter than `lim` where the surface stays closed and hardly changes.
fn collapse(s: &mut Surf, lim: f64) {
    let nv = s.pos.len();
    let mut vt: Vec<Vec<u32>> = vertex_tris(nv, &s.tris);
    let mut alive = vec![true; s.tris.len()];
    let fixed = border_vertices(s);
    let mut el: Vec<(u64, usize, usize)> = Vec::new();
    for t in &s.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let e = len(sub(s.pos[a], s.pos[b]));
            if a < b && e < lim {
                el.push((e.to_bits(), a, b));
            }
        }
    }
    el.sort_unstable();
    let ring = |v: usize, vt: &[Vec<u32>], tris: &[[usize; 3]], alive: &[bool]| -> Vec<usize> {
        let mut r: Vec<usize> = vt[v].iter().filter(|&&t| alive[t as usize]).flat_map(|&t| tris[t as usize]).filter(|&x| x != v).collect();
        r.sort_unstable();
        r.dedup();
        r
    };
    for (_, a, b) in el {
        let e = len(sub(s.pos[a], s.pos[b]));
        if fixed[a] || fixed[b] || e >= lim || !vt[a].iter().any(|&t| alive[t as usize] && s.tris[t as usize].contains(&b)) {
            continue;
        }
        let (ra, rb) = (ring(a, &vt, &s.tris, &alive), ring(b, &vt, &s.tris, &alive));
        if ra.iter().filter(|x| rb.binary_search(x).is_ok()).count() != 2 || ra.len() + rb.len() > 16 {
            continue;
        }
        let mid = lerp(s.pos[a], s.pos[b], 0.5);
        // where the shape allows it best: the middle, or one of the two ends (keeps creases)
        let place = [mid, s.pos[a], s.pos[b]].into_iter().find(|&q| {
            [a, b].iter().all(|&v| {
                vt[v].iter().filter(|&&t| alive[t as usize]).all(|&t| {
                    let t3 = s.tris[t as usize];
                    if t3.contains(&a) && t3.contains(&b) {
                        return true;
                    }
                    let o = t3.map(|x| s.pos[x]);
                    let n = t3.map(|x| if x == v { q } else { s.pos[x] });
                    let (n0, n1) = (cross(sub(o[1], o[0]), sub(o[2], o[0])), cross(sub(n[1], n[0]), sub(n[2], n[0])));
                    let flat = dot(unit(n0), unit(n1));
                    // a needle has no reliable direction of its own
                    let lim = if min_angle(o[0], o[1], o[2]) < 0.05 { 0.5 } else { 0.94 };
                    len(n1) > 1e-9 && flat > lim && min_angle(n[0], n[1], n[2]) > min_angle(o[0], o[1], o[2]).min(0.12)
                })
            })
        });
        let Some(q) = place else { continue };
        s.pos[a] = q;
        for t in std::mem::take(&mut vt[b]) {
            if !alive[t as usize] {
                continue;
            }
            let t3 = &mut s.tris[t as usize];
            if t3.contains(&a) {
                alive[t as usize] = false;
            } else {
                t3.iter_mut().for_each(|x| if *x == b { *x = a });
                vt[a].push(t);
            }
        }
    }
    // drop what is gone
    let mut map = vec![usize::MAX; nv];
    let mut pos = Vec::new();
    let mut tris = Vec::new();
    for (i, t) in s.tris.iter().enumerate() {
        if alive[i] {
            tris.push(t.map(|v| {
                if map[v] == usize::MAX {
                    map[v] = pos.len();
                    pos.push(s.pos[v]);
                }
                map[v]
            }));
        }
    }
    s.pos = pos;
    s.tris = tris;
}

/// Triangles per material area / edge^2 (both skins), per rim length / edge, and for a closed relief.
const TRI_AREA: f64 = 12.0;
const TRI_RIM: f64 = 14.3;
const TRI_REL: f64 = 6.2;

/// Edge length for finding the layout: a cell is about seven edges wide.
fn layout_edge(area: f64, st: &SkinSettings) -> f64 {
    let cell = if st.art.lace > 0.0 { st.cell_size * st.art.lace_ratio } else { st.cell_size };
    (cell / 7.0).max((area / 9000.0).sqrt())
}

/// Finds the cells and the edge length that fits the triangle budget.
pub fn plan(input: &Surf, st: &SkinSettings, cancel: &dyn Fn() -> bool, progress: &dyn Fn(f32, &str), warn: &mut Vec<String>) -> Option<Layout> {
    let area: f64 = input.tris.iter().map(|t| 0.5 * len(cross(sub(input.pos[t[1]], input.pos[t[0]]), sub(input.pos[t[2]], input.pos[t[0]])))).sum();
    let mut c = SkinSettings { edge: layout_edge(area, st), max_vertices: 40_000, ..st.clone() };
    c.min_web = c.min_web.max(0.0);
    let mut l = run(input, &c, None, cancel, progress, warn)?.layout?;
    l.edge = l.edge.max(auto_edge(st));
    Some(l)
}

pub fn skin(input: &Surf, st: &SkinSettings, layout: &Layout, cancel: &dyn Fn() -> bool, progress: &dyn Fn(f32, &str), warn: &mut Vec<String>) -> Option<SkinOut> {
    run(input, st, Some(layout), cancel, progress, warn)
}

/// Without a layout: finds one and stops before the mesh is built.
fn run(
    input: &Surf,
    st: &SkinSettings,
    layout: Option<&Layout>,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32, &str),
    warn: &mut Vec<String>,
) -> Option<SkinOut> {
    let mut s = Surf { pos: input.pos.clone(), tris: input.tris.clone() };
    // resolution: the webs must be several edges wide
    let h = if st.edge > 0.0 { st.edge } else { auto_edge(st) };
    let h = s.refine(h, st.max_vertices).max(h);
    let crease = if st.crisp { creases(&s) } else { Vec::new() };
    if st.smooth > 0 {
        progress(0.08, crate::tr("Oberfläche glätten", "Smoothing surface"));
        let g0 = build_graph(&s);
        taubin(&mut s, &g0, st.smooth, if st.crisp { Some(&crease) } else { None });
    }
    progress(0.09, crate::tr("Dreiecke verbessern", "Improving triangles"));
    improve(&mut s, 3, true);
    if cancel() {
        return None;
    }
    // flat standing surface: everything within half a millimetre of the lowest point goes onto it
    if st.base > 0.0 {
        // (an open lower border would be pressed flat)
        let z0 = s.pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        if !border_vertices(&s).iter().zip(&s.pos).any(|(&b, p)| b && p[2] < z0 + 0.5) {
            foot(&mut s, if st.crisp { 0.02 } else { 0.5 });
        }
        if !st.crisp {
            collapse(&mut s, 0.35 * h);
        }
        improve(&mut s, 3, false);
    }
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("working mesh needles {} of {}", s.tris.iter().filter(|t| min_angle(s.pos[t[0]], s.pos[t[1]], s.pos[t[2]]).to_degrees() < 2.0).count(), s.tris.len());
    let mut g = build_graph(&s);
    let nv = s.pos.len();
    if st.base > 0.0 {
        // the standing surface offsets straight up: its inner copy cannot fold
        let z0 = s.pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        for v in 0..nv {
            // (the points of the outline go inwards and up, or the wall would end in nothing there)
            if s.pos[v][2] <= z0 && g.nb[v].iter().all(|&(w, _)| s.pos[w][2] <= z0) {
                g.normal[v] = [0.0, 0.0, -1.0];
            }
        }
    }
    // ---- cell-size field (1 = cell_size, up to grad_factor) ----
    let zmin0 = s.pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let zmax0 = s.pos.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let use_sz = st.grad_mode != 0 && st.grad_factor > 1.01 && (st.grad_mode != 3 || !st.attractors.is_empty());
    let sz: Vec<f64> = if use_sz && st.grad_mode == 4 {
        detail_field(&s, &g, st.grad_factor)
    } else if use_sz {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &s.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let reach = 0.6 * len(sub(hi, lo));
        s.pos
            .iter()
            .map(|p| {
                let u = match st.grad_mode {
                    1 => (p[2] - zmin0) / (zmax0 - zmin0).max(1e-9),
                    2 => (zmax0 - p[2]) / (zmax0 - zmin0).max(1e-9),
                    5 => return 1.0 + (st.grad_factor - 1.0) * (0.5 - 0.5 * ((p[2] - zmin0) / (zmax0 - zmin0).max(1e-9) * 3.0 * std::f64::consts::TAU).cos()),
                    _ => st.attractors.iter().map(|a| len(sub(*p, *a))).fold(f64::INFINITY, f64::min) / reach.max(1e-9),
                };
                // smooth ease, so the change of size has no visible kink
                let u = u.clamp(0.0, 1.0);
                let u = u * u * (3.0 - 2.0 * u);
                1.0 + (st.grad_factor - 1.0) * u
            })
            .collect()
    } else {
        vec![1.0; nv]
    };
    let total_area: f64 = g.area.iter().sum();
    // a gradient shifts the cells around but keeps their number: the cell size stays the average
    let sz = if use_sz {
        let k = ((0..nv).map(|v| g.area[v] / (sz[v] * sz[v])).sum::<f64>() / total_area).sqrt();
        sz.iter().map(|x| (x * k).max(0.5)).collect()
    } else {
        sz
    };
    let eff_area: f64 = (0..nv).map(|v| g.area[v] / (sz[v] * sz[v])).sum();
    let mut d = st.cell_size;
    let mut n = ((eff_area / (0.866 * d * d)).round() as usize).max(4);
    if n > st.max_cells {
        n = st.max_cells;
        let nd = (eff_area / (0.866 * n as f64)).sqrt();
        warn.push(crate::trf!("Zellgröße {:.1} mm ergäbe zu viele Zellen; verwendet wird {:.1} mm ({} Zellen).", "A cell size of {:.1} mm would give too many cells; {:.1} mm is used ({} cells).", d, nd, n));
        d = nd;
    }
    let pr = |f: f32, m: &str| progress(0.1 + 0.4 * f, m);
    let art = &st.art;
    // stretched cells: distances along the flow direction count less than across it
    let flow = if art.flow != Flow::None && art.stretch > 1.01 { Some(art::flow_field(&s.pos, &g.normal, art, d, st.seed)) } else { None };
    let metric = || {
        flow.as_ref().map(|fl| Graph {
            nb: (0..nv)
                .map(|u| {
                    g.nb[u]
                        .iter()
                        .map(|&(w, _)| {
                            let e = sub(s.pos[w], s.pos[u]);
                            (w, 0.5 * (art::metric_len(e, fl[u]) + art::metric_len(e, fl[w])))
                        })
                        .collect()
                })
                .collect(),
            area: g.area.clone(),
            normal: Vec::new(),
        })
    };
    let mut gflow: Option<Graph> = None;
    let nearest = |p: P3| -> usize {
        let mut b = (f64::INFINITY, 0);
        for (i, q) in s.pos.iter().enumerate() {
            let e = sub(*q, p);
            let e = dot(e, e);
            if e < b.0 {
                b = (e, i);
            }
        }
        b.1
    };
    let mut seeds = if let Some(l) = layout {
        l.seeds.iter().map(|&p| nearest(p)).collect()
    } else if art.kind == Kind::Sunflower {
        art::sunflower(&s, &(0..nv).map(|v| g.area[v] / (sz[v] * sz[v])).collect::<Vec<_>>(), n, d, st.seed as f64)
    } else {
        gflow = metric();
        partition(&s, gflow.as_ref().unwrap_or(&g), nv, n, d, st.relax, st.seed, if use_sz { Some(&sz) } else { None }, cancel, &pr)?.0
    };
    let mut mirrored = false;
    if art.mirror > 0 && layout.is_none() {
        match art::mirror_seeds(&s.pos, &seeds, art.mirror as usize - 1, d) {
            Some(m) => {
                seeds = m;
                mirrored = true;
            }
            None => warn.push(crate::tr("Der Körper ist in dieser Richtung nicht symmetrisch – das Muster wurde nicht gespiegelt.", "The body is not symmetric in this direction – the pattern was not mirrored.").into()),
        }
    }
    let cells = seeds.len();
    progress(0.5, crate::tr("Öffnungen formen", "Shaping openings"));
    let empty = |need: Option<f64>, holes: usize| SkinOut {
        verts: Vec::new(),
        tris: Vec::new(),
        triangles: 0,
        cells,
        cell_size: d,
        holes,
        outlines: Vec::new(),
        need_edge: need,
        check: MeshCheck::default(),
        edge: h,
        layout: None,
    };

    // ---- distance to the nearest cell border ----
    // half the gap between the two nearest seeds is right close to the border; from there the
    // distance is carried on by fast marching (smooth, unlike distances along the mesh edges)
    let vt = vertex_tris(nv, &s.tris);
    if gflow.is_none() {
        gflow = metric();
    }
    let mut d3 = three_nearest(gflow.as_ref().unwrap_or(&g), &seeds);
    let mut group: Vec<usize> = (0..cells).collect();
    let far = |v: Vec<f64>| -> Vec<f64> { v.into_iter().map(|x| if x.is_finite() { x } else { 1e6 }).collect() };
    let b: Vec<f64> = if flow.is_some() || art.merge > 0.0 {
        let mut reach = vec![0.0f64; cells];
        for x in &d3 {
            if x[0].1 < cells {
                reach[x[0].1] = reach[x[0].1].max(x[0].0);
            }
        }
        reach.iter_mut().for_each(|r| *r = *r * 1.25 + 2.0 * h);
        d3 = art::near_smooth(&s.pos, &s.tris, &vt, &seeds, &reach, flow.as_deref());
        if art.merge > 0.0 {
            group = match layout {
                Some(l) => l.group.clone(),
                None => art::merge_cells(&d3, &s.tris, cells, art.merge, st.seed),
            };
        }
        let init = art::border_init(&s.pos, &s.tris, &d3, |l| group[l], |_| true);
        far(fmm(&s.pos, &s.tris, &vt, &init, f64::INFINITY))
    } else {
        let near: Vec<f64> = d3
            .iter()
            .map(|x| {
                let b0 = 0.5 * (x[1].0 - x[0].0);
                if x[1].0.is_finite() && b0 < 1.5 * h { b0 } else { f64::INFINITY }
            })
            .collect();
        far(fmm(&s.pos, &s.tris, &vt, &near, f64::INFINITY))
    };
    // cell of each vertex (merged cells count as one)
    let mut msize = vec![0usize; cells];
    group.iter().for_each(|&x| msize[x] += 1);
    let own: Vec<usize> = d3.iter().map(|x| if x[0].1 < cells { group[x[0].1] } else { usize::MAX }).collect();
    if cancel() {
        return None;
    }
    // f > 0: opening, f <= 0: material. The half-round rim adds t/2 on each side of a web.
    let t = st.thickness;
    let mut hw = ((st.web - t) * 0.5).max(0.25 * st.web).max(0.2 * t);
    hw = hw.max(0.5 * (st.min_web - t)); // visible web = 2 hw + t >= smallest printable web
    let hm = 0.6 * h;
    let wish = hw;
    hw = hw.max(hm); // a web must stay wider than about one mesh edge, or it breaks apart
    let hmin = hm.max(0.2 * t).max(0.5 * (st.min_web - t));
    let dl: Vec<f64> = sz.iter().map(|x| d * x).collect();
    // webs grow stronger towards the bottom, like roots and bones
    let up = |z: f64| ((z - zmin0) / (zmax0 - zmin0).max(1e-9)).clamp(0.0, 1.0);
    // (and finer between small cells)
    let hz = |v: usize| if use_sz { ((hw + 0.5 * t) * sz[v].powf(0.5).min(1.8) - 0.5 * t).max(hmin.min(hw)) } else { hw };
    let hwv: Vec<f64> = (0..nv).map(|v| hz(v) + art.web_grad * (hw + 0.5 * t) * (1.0 - up(s.pos[v][2])).powf(1.5)).collect();
    // slack = distance to the edge of the web; a fine net inside some cells adds its own webs
    let mut slack: Vec<f64> = (0..nv).map(|v| b[v] - hwv[v]).collect();
    let mut fine = vec![false; nv];
    let mut subs: Vec<(P3, usize)> = Vec::new();
    if art.lace > 0.0 {
        let mut rng = Rng::new(st.seed.wrapping_add(59));
        let pick: Vec<bool> = (0..cells).map(|_| rng.next() < art.lace).collect();
        let mut map = vec![usize::MAX; nv];
        let mut ids: Vec<usize> = Vec::new();
        for v in 0..nv {
            if own[v] < cells && pick[own[v]] {
                fine[v] = true;
                map[v] = ids.len();
                ids.push(v);
            }
        }
        if ids.len() > 50 {
            let sg = Graph {
                nb: ids.iter().map(|&v| g.nb[v].iter().filter(|x| own[x.0] == own[v]).map(|x| (map[x.0], x.1)).collect()).collect(),
                area: ids.iter().map(|&v| g.area[v]).collect(),
                normal: Vec::new(),
            };
            let ss = Surf { pos: ids.iter().map(|&v| s.pos[v]).collect(), tris: Vec::new() };
            let ssz: Vec<f64> = ids.iter().map(|&v| sz[v]).collect();
            let ar: f64 = ids.iter().map(|&v| g.area[v] / (sz[v] * sz[v])).sum();
            let d2 = (d * art.lace_ratio).max((ar / (0.866 * 1500.0)).sqrt());
            let n2 = ((ar / (0.866 * d2 * d2)).round() as usize).max(4);
            let s2: Vec<usize> = match layout {
                Some(l) => l
                    .subs
                    .iter()
                    .filter_map(|&(p, c)| {
                        let mut b = (f64::INFINITY, usize::MAX);
                        for (i, &v) in ids.iter().enumerate() {
                            if own[v] == c {
                                let e = sub(s.pos[v], p);
                                let e = dot(e, e);
                                if e < b.0 {
                                    b = (e, i);
                                }
                            }
                        }
                        if b.1 == usize::MAX { None } else { Some(b.1) }
                    })
                    .collect(),
                None => partition(&ss, &sg, ids.len(), n2, d2, 3, st.seed.wrapping_add(5), if use_sz { Some(&ssz) } else { None }, cancel, &|_, _| {})?.0,
            };
            subs = s2.iter().map(|&i| (ss.pos[i], own[ids[i]])).collect();
            let nr = three_nearest(&sg, &s2);
            let mut near2: art::Near = vec![[(f64::INFINITY, usize::MAX); art::K]; nv];
            for (i, &v) in ids.iter().enumerate() {
                near2[v] = nr[i];
            }
            let init = art::border_init(&s.pos, &s.tris, &near2, |l| l, |t3| own[t3[0]] == own[t3[1]] && own[t3[1]] == own[t3[2]]);
            let b2 = far(fmm(&s.pos, &s.tris, &vt, &init, f64::INFINITY));
            let hw2 = (0.2 * t).max(0.5 * (st.min_web - t)).max(hm).min(hw);
            for v in 0..nv {
                if fine[v] {
                    slack[v] = slack[v].min(b2[v] - hw2);
                }
            }
        }
    }
    let found = |subs: Vec<(P3, usize)>, edge: f64| {
        let mut o = empty(None, cells);
        o.layout = Some(Layout { mirrored, seeds: seeds.iter().map(|&v| s.pos[v]).collect(), group: group.clone(), subs, edge });
        o
    };
    let bud = st.tri_budget.max(1) as f64;
    if art.relief_only && layout.is_none() {
        return Some(found(subs, (total_area * TRI_REL / bud).sqrt()));
    }
    if art.relief_only {
        let r: Vec<f64> = (0..nv).map(|v| b[v]).collect();
        let disp = relief_field(&s, &g, &own, &r, cells, art, 0.5 * st.web, h, |_| true);
        let lines = cell_loops(&s, &own, cells);
        return relief_body(&s, &g, disp, st, zmin0, cells, d, h, empty(None, cells)).map(|mut o| {
            o.outlines = lines;
            o
        });
    }
    let mut f: Vec<f64> = (0..nv).map(|v| slack[v].min(dl[v] - hw)).collect();
    // technical bodies: a web runs along every sharp edge
    if st.crisp && st.frame && crease.iter().any(|c| c.0 > 0) {
        let init: Vec<f64> = crease.iter().map(|c| if c.0 > 0 { 0.0 } else { f64::INFINITY }).collect();
        let de = far(fmm(&s.pos, &s.tris, &vt, &init, 4.0 * hw + 4.0 * h));
        for v in 0..nv {
            f[v] = f[v].min(de[v] - (hw + 0.25 * t).max(1.3 * t));
        }
    }
    // thicker nodes: where a third cell comes close, the webs widen (like a fillet at the junction)
    if st.node_boost > 0.0 {
        for v in 0..nv {
            let x = &d3[v];
            if !x[2].0.is_finite() || group[x[0].1] == group[x[1].1] || group[x[1].1] == group[x[2].1] || group[x[0].1] == group[x[2].1] {
                continue;
            }
            let c = 0.5 * (x[2].0 - x[0].0);
            let rn = 0.3 * dl[v];
            let w = (1.0 - c / rn).max(0.0);
            f[v] -= st.node_boost * (hw + 0.5 * t) * w * w;
        }
    }
    let mut dkeep: Option<Vec<f64>> = None;
    // regions without pattern: closed skin within keep_radius of the picked points
    if !st.keep_points.is_empty() && st.keep_radius > 0.0 {
        let mut init = vec![f64::INFINITY; nv];
        for kp in &st.keep_points {
            let mut best = (f64::INFINITY, 0usize);
            for v in 0..nv {
                let dd = len(sub(s.pos[v], *kp));
                if dd < best.0 {
                    best = (dd, v);
                }
            }
            init[best.1] = 0.0;
        }
        let dk = fmm(&s.pos, &s.tris, &vt, &init, 2.0 * st.keep_radius + dl.iter().cloned().fold(0.0, f64::max));
        for v in 0..nv {
            if dk[v].is_finite() {
                f[v] = f[v].min(dk[v] - st.keep_radius);
            }
        }
        dkeep = Some(dk);
    }
    // round holes: the largest circle in each cell
    if art.kind == Kind::Bubbles {
        let mut cs: Vec<(usize, f64)> = Vec::new();
        for comp in components(&g, &f.iter().map(|&x| x > 0.0).collect::<Vec<_>>()) {
            let c = comp.iter().cloned().max_by(|&a, &b| f[a].partial_cmp(&f[b]).unwrap()).unwrap();
            cs.push((c, f[c]));
        }
        let mx = cs.iter().map(|c| c.1).fold(0.0, f64::max);
        let mut init = vec![f64::INFINITY; nv];
        for (c, r) in cs {
            init[c] = mx - r;
        }
        let mut dc = fmm(&s.pos, &s.tris, &vt, &init, f64::INFINITY);
        // small bubbles in the gaps between the large ones
        for _ in 0..2 {
            let e: Vec<f64> = (0..nv).map(|v| dc[v] - mx - 2.0 * hwv[v] - 0.4 * t).collect();
            let mut any = false;
            for comp in components(&g, &e.iter().map(|&x| x > 0.5 * t + 0.6).collect::<Vec<_>>()) {
                let c = comp.iter().cloned().max_by(|&a, &b| e[a].partial_cmp(&e[b]).unwrap()).unwrap();
                init[c] = mx - e[c].min(mx);
                any = true;
            }
            if !any {
                break;
            }
            dc = fmm(&s.pos, &s.tris, &vt, &init, f64::INFINITY);
        }
        for v in 0..nv {
            f[v] = f[v].min(mx - dc[v]);
        }
    }
    // openings that shrink and close: towards one end, single cells, or softly around the kept regions
    let mut shut = vec![false; nv];
    if art.fade != Fade::None || dkeep.is_some() {
        for comp in components(&g, &f.iter().map(|&x| x > 0.0).collect::<Vec<_>>()) {
            let a: f64 = comp.iter().map(|&v| g.area[v]).sum();
            let z = up(comp.iter().map(|&v| s.pos[v][2] * g.area[v]).sum::<f64>() / a.max(1e-12));
            let am = art.fade_amount;
            let mut o = match art.fade {
                Fade::None => 1.0,
                Fade::Bottom => smoothstep(am - 0.2, am + 0.3, z),
                Fade::Top => smoothstep(am - 0.2, am + 0.3, 1.0 - z),
                Fade::Random => {
                    let c = own[comp[comp.len() / 2]];
                    let mut rng = Rng::new(st.seed.wrapping_mul(1009).wrapping_add(c as u64 + 71));
                    rng.next();
                    if rng.next() < am { 0.0 } else { 1.0 }
                }
            };
            if let Some(dk) = &dkeep {
                let m = comp.iter().map(|&v| if dk[v].is_finite() { dk[v] } else { 1e6 }).sum::<f64>() / comp.len() as f64;
                o *= 0.35 + 0.65 * smoothstep(st.keep_radius, st.keep_radius + 2.0 * d, m);
            }
            let mx = comp.iter().map(|&v| f[v]).fold(0.0, f64::max);
            // a hole narrower than about 1.5 mm would only clog
            let o = if o < 0.999 { o.powf(0.6) } else { o };
            let o = if o * mx < 0.5 * t + 0.9 && o < 0.999 { 0.0 } else { o };
            for &v in &comp {
                f[v] -= (1.0 - o) * mx * 1.05;
                shut[v] = o == 0.0;
            }
        }
        for v in 0..nv {
            shut[v] |= f[v] <= 0.0 && slack[v] > 0.0 && g.nb[v].iter().all(|&(w, _)| f[w] <= 0.0) && g.nb[v].iter().any(|&(w, _)| shut[w]);
        }
    }
    // relief on the closed cells and on the webs; the fine net lies deeper than the main webs
    let mut disp = vec![0.0f64; nv];
    if art.relief != Relief::None && art.relief_height > 0.0 {
        let mut cs = vec![false; cells];
        for v in 0..nv {
            if shut[v] && own[v] < cells {
                cs[own[v]] = true;
            }
        }
        let veins = art.relief == Relief::Veins;
        disp = relief_field(&s, &g, &own, &b, cells, art, hw + 0.5 * t, h, |c| veins || cs[c]);
    }
    if art.recess > 0.0 {
        for v in 0..nv {
            if fine[v] {
                let z = s.pos[v][2] - zmin0 - st.base;
                disp[v] -= art.recess * t * smoothstep(0.3 * hw, hwv[v] + 0.6 * t, b[v]) * smoothstep(0.0, 1.5 * t, z);
            }
        }
    }
    // rounding: a morphological opening of the openings with radius r (their corners become arcs
    // of radius r, their straight edges stay exactly where they are)
    let round = st.round.clamp(0.0, 1.0);
    if round > 0.0 && art.kind != Kind::Bubbles {
        let mut rc: Vec<f64> = (0..nv).map(|v| 0.35 * dl[v] * round).collect();
        // an opening smaller than its radius would vanish: limit the radius per opening
        for comp in components(&g, &f.iter().map(|&x| x > 0.0).collect::<Vec<_>>()) {
            let mx = comp.iter().map(|&v| f[v]).fold(0.0, f64::max);
            // the waist of melted cells must stay open: a smaller radius there
            let mx = if comp.iter().any(|&v| own[v] < cells && msize[own[v]] > 1) { 0.4 * mx } else { mx };
            for &v in &comp {
                rc[v] = rc[v].min(0.8 * mx);
            }
        }
        let rmax = rc.iter().cloned().fold(0.0, f64::max);
        let eroded: Vec<f64> = (0..nv).map(|v| f[v] - rc[v]).collect();
        let init = level_init(&s.tris, &s.pos, &eroded, 0.0, |x| x >= 0.0);
        let de = fmm(&s.pos, &s.tris, &vt, &init, 2.0 * rmax + 4.0 * h);
        for v in 0..nv {
            if eroded[v] < 0.0 {
                let o = rc[v] - de[v].min(1e6);
                f[v] = f[v].min(o);
            }
        }
        // a touch of smoothing against the facets of the distance
        for _ in 0..3 {
            let old = f.clone();
            for v in 0..nv {
                if g.nb[v].is_empty() {
                    continue;
                }
                let c: f64 = g.nb[v].iter().map(|&(w, _)| old[w]).sum::<f64>() / g.nb[v].len() as f64;
                f[v] = 0.6 * old[v] + 0.4 * c;
            }
        }
    }
    if cancel() {
        return None;
    }
    for v in 0..nv {
        if slack[v] < 0.0 {
            f[v] = f[v].min(slack[v]);
        }
    }
    // overhang: on steep walls an opening gets a pointed top (teardrop), so its upper edge is never
    // flatter than 45 degrees. A point joins the opening when the two 45-degree rays going down
    // from it both run into the opening; the webs keep at least the smallest printable width.
    if st.overhang {
        let hw_min = (0.5 * (st.min_web - t)).max(0.3 * h).max(0.6 * h).min(hw);
        let hole = f.iter().map(|&x| x > 0.0).collect::<Vec<_>>();
        let mut grow = vec![f64::NEG_INFINITY; nv];
        let s2 = std::f64::consts::FRAC_1_SQRT_2;
        let rays = [[-s2, -s2], [s2, -s2]];
        for comp in components(&g, &hole) {
            let mut c = [0.0; 3];
            let mut nc = [0.0; 3];
            let mut a = 0.0;
            for &v in &comp {
                c = add(c, mul(s.pos[v], g.area[v]));
                nc = add(nc, mul(g.normal[v], g.area[v]));
                a += g.area[v];
            }
            if a <= 0.0 {
                continue;
            }
            let c = mul(c, 1.0 / a);
            let nc = unit(nc);
            if nc[2].abs() > 0.8 {
                continue; // a roof or a floor: no wall overhang here
            }
            let u = unit(sub([0.0, 0.0, 1.0], mul(nc, nc[2])));
            let w = cross(nc, u);
            let rho = comp.iter().map(|&v| f[v]).fold(0.0, f64::max);
            if rho < 0.5 * h {
                continue;
            }
            let to2 = |p: P3| {
                let d = sub(p, c);
                [dot(d, w), dot(d, u)]
            };
            let step = (comp.len() / 300).max(1);
            let samples: Vec<([f64; 2], f64)> = comp.iter().step_by(step).map(|&v| (to2(s.pos[v]), f[v])).collect();
            // candidates: the opening and a band above it (the tip reaches 0.42 rho above a circle)
            let reach = 0.6 * rho + 2.0 * h;
            let mut dist: HashMap<usize, f64> = HashMap::new();
            let mut heap = BinaryHeap::new();
            for &v in &comp {
                dist.insert(v, 0.0);
                heap.push(Reverse((0u64, v)));
            }
            while let Some(Reverse((xb, v))) = heap.pop() {
                let x = f64::from_bits(xb);
                if x > *dist.get(&v).unwrap_or(&f64::INFINITY) {
                    continue;
                }
                for &(wv, l) in &g.nb[v] {
                    let nd = x + l;
                    if nd <= reach && nd < *dist.get(&wv).unwrap_or(&f64::INFINITY) {
                        dist.insert(wv, nd);
                        heap.push(Reverse((nd.to_bits(), wv)));
                    }
                }
            }
            for (&p, _) in &dist {
                let p2 = to2(s.pos[p]);
                let mut gv = f64::INFINITY;
                for r in &rays {
                    let mut best = f64::NEG_INFINITY;
                    for (q2, fq) in &samples {
                        let dx = q2[0] - p2[0];
                        let dy = q2[1] - p2[1];
                        let along = dx * r[0] + dy * r[1];
                        let dd = if along <= 0.0 { (dx * dx + dy * dy).sqrt() } else { (dx * r[1] - dy * r[0]).abs() };
                        best = best.max(fq - dd);
                    }
                    gv = gv.min(best);
                }
                if gv > grow[p] {
                    grow[p] = gv;
                }
            }
        }
        for v in 0..nv {
            if grow[v] > f[v] {
                f[v] = grow[v].min(slack[v] + hw - hw_min).max(f[v]);
            }
        }
    }
    // open borders of the mesh get a frame, so they can be closed like the rim of an opening
    let border = border_vertices(&s);
    let has_border = border.iter().any(|&b| b);
    if has_border {
        let init: Vec<f64> = border.iter().map(|&b| if b { 0.0 } else { f64::INFINITY }).collect();
        let de = far(fmm(&s.pos, &s.tris, &vt, &init, 4.0 * hw + 2.0 * t + 4.0 * h));
        for v in 0..nv {
            f[v] = f[v].min(de[v] - 2.0 * hw - 0.5 * t);
        }
    }
    if art.mirror > 0 && layout.map_or(false, |l| l.mirrored) {
        art::mirror_fields(&s.pos, &g.normal, art.mirror as usize - 1, h, &mut [&mut f, &mut disp]);
        if let Some(dk) = &dkeep {
            for v in 0..nv {
                if dk[v].is_finite() {
                    f[v] = f[v].min(dk[v] - st.keep_radius);
                }
            }
        }
    }
    // small separate shells (eyes, buttons) stay closed, they are too small for a pattern
    let shells = components(&g, &vec![true; nv]);
    let mut guard = vec![false; nv];
    if shells.len() > 1 {
        for c in &shells {
            if c.iter().map(|&v| g.area[v]).sum::<f64>() < 6.0 * 0.866 * d * d {
                for &v in c {
                    f[v] = -hw.max(h);
                    guard[v] = true;
                }
            }
        }
    }
    // solid band at the bottom: the part stands on a closed ring
    let zmin = s.pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    if st.base > 0.0 {
        for v in 0..nv {
            let z = s.pos[v][2] - zmin;
            if z < st.base {
                f[v] = f[v].min(-hw.min(1.0));
            } else if z < st.base + hw {
                f[v] = f[v].min(z - st.base - hw);
            }
        }
    }
    // open top with a solid ring below it
    let zcut = zmax0 - st.open_top;
    if st.open_top > 0.0 {
        let ring = (st.web + 0.5 * t).max(1.5 * h);
        for v in 0..nv {
            let z = s.pos[v][2] - zcut;
            if z > -ring - hw {
                f[v] = f[v].min(-(z + ring)).max(z - 0.5 * t);
            }
        }
    }
    // tiny openings are closed, crumbs of material are opened
    let cell_area = 0.866 * d * d;
    let mut holes = 0usize;
    for comp in components(&g, &f.iter().map(|&x| x > 0.0).collect::<Vec<_>>()) {
        let a: f64 = comp.iter().map(|&v| g.area[v]).sum();
        if a < 0.06 * cell_area {
            for v in comp {
                f[v] = -0.5 * h;
            }
        } else {
            holes += 1;
        }
    }
    let mat = components(&g, &f.iter().map(|&x| x <= 0.0).collect::<Vec<_>>());
    let areas: Vec<f64> = mat.iter().map(|c| c.iter().map(|&v| g.area[v]).sum()).collect();
    let amax = areas.iter().cloned().fold(0.0, f64::max);
    let mut dropped = 0;
    for (c, a) in mat.iter().zip(&areas) {
        if *a < 0.02 * amax && !guard[c[0]] {
            dropped += 1;
            for &v in c {
                f[v] = 0.5 * h;
            }
        }
    }
    if layout.is_none() {
        // material area and rim length, straight from the field
        let (mut am, mut lr) = (0.0, 0.0);
        for tr in &s.tris {
            let a = 0.5 * len(cross(sub(s.pos[tr[1]], s.pos[tr[0]]), sub(s.pos[tr[2]], s.pos[tr[0]])));
            let k = tr.iter().filter(|&&v| f[v] <= 0.0).count();
            if k == 0 || k == 3 {
                am += if k == 3 { a } else { 0.0 };
                continue;
            }
            // the lone corner cuts off a small triangle
            let i = (0..3).find(|&i| (f[tr[i]] <= 0.0) == (k == 1)).unwrap();
            let (p, q, w) = (tr[i], tr[(i + 1) % 3], tr[(i + 2) % 3]);
            let (x, y) = (f[p] / (f[p] - f[q]), f[p] / (f[p] - f[w]));
            am += if k == 1 { a * x * y } else { a * (1.0 - x * y) };
            lr += len(sub(lerp(s.pos[p], s.pos[q], x), lerp(s.pos[p], s.pos[w], y)));
        }
        // this coarse mesh shows thin webs too wide: take that material off again
        am = (am - (hw - wish) * lr).max(0.8 * wish * lr);
        let mut e = 0.0f64;
        for _ in 0..12 {
            // webs never get thinner than the mesh can show: that adds material on coarse meshes
            let extra = (0.6 * e - wish).max(0.0) * lr;
            let (aa, bb) = ((am + extra).min(total_area) * TRI_AREA, lr * TRI_RIM);
            e = (bb + (bb * bb + 4.0 * aa * bud).sqrt()) / (2.0 * bud);
        }
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("PLAN am {:.0} lr {:.0} at {:.0} edge {:.3} h {:.2} nv {}", am, lr, total_area, e, h, nv);
        return Some(found(subs, e));
    }
    // keep the cut away from the vertices: a cut closer than 0.2 h to a vertex makes slivers
    let eps = 0.2 * h;
    for x in f.iter_mut() {
        if x.abs() < eps {
            *x = if *x > 0.0 { eps } else { -eps };
        }
    }
    let kk = st.rim_segments.max(2);
    // ---- triangle budget: estimate from the cut before building anything ----
    if st.tri_budget > 0 {
        let (mut full, mut mixed) = (0usize, 0usize);
        for tr in &s.tris {
            let c = tr.iter().filter(|&&v| f[v] <= 0.0).count();
            if c == 3 {
                full += 1;
            } else if c > 0 {
                mixed += 1;
            }
        }
        // the vertex cap can make the real edges longer than asked: estimate with the real ones
        let ha = (total_area / (0.433 * s.tris.len().max(1) as f64)).sqrt().max(h);
        let h = ha;
        let area_part = (2 * full + 3 * mixed) as f64;
        let rim_part = 0.3 * (2 * kk * mixed) as f64; // short rim edges are collapsed later
        let est = area_part + rim_part;
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("estimate h {:.3} ha {:.3} full {} mixed {} est {:.0}", st.edge, h, full, mixed, est);
        if est > (1.5 * st.tri_budget as f64).min(210_000.0f64.max(st.tri_budget as f64)) {
            // tris(h') = A / h'^2 + B / h'
            let (aa, bb) = (area_part * h * h, rim_part * h);
            let bud = st.tri_budget as f64 * 0.86;
            let y = (-bb + (bb * bb + 4.0 * aa * bud).sqrt()) / (2.0 * aa);
            return Some(empty(Some((1.0 / y).max(h * 1.05)), holes));
        }
    }
    if dropped > 0 {
        warn.push(crate::trf!("{} kleine lose Stegstücke wurden weggelassen.", "{} small loose piece(s) of web left out.", dropped));
    }
    if holes == 0 {
        warn.push(crate::tr("Keine Öffnungen entstanden – Stegbreite kleiner oder Zellgröße größer wählen.", "No openings were created – choose a smaller web width or a larger cell size.").into());
        return Some(empty(None, 0));
    }
    if cancel() {
        return None;
    }
    progress(0.6, crate::tr("Wandstärke prüfen", "Checking wall thickness"));

    // ---- wall thickness per vertex: never more than 45 % of the way to the opposite wall ----
    let grid = TriGrid::new(&s.pos, &s.tris, (2.0 * h).max(t));
    let mut tv = vec![t; nv];
    let mut body = vec![f64::INFINITY; nv]; // local thickness of the whole body, where it is thin
    // at a sharp convex edge the inner corner lies t / cos(half angle) deep: offset a little further there
    let mut stretch = vec![1.0f64; nv];
    for tr in &s.tris {
        let fnrm = unit(cross(sub(s.pos[tr[1]], s.pos[tr[0]]), sub(s.pos[tr[2]], s.pos[tr[0]])));
        for &v in tr {
            let c = dot(fnrm, g.normal[v]).max(0.5);
            stretch[v] = stretch[v].max(1.0 / c).min(STRETCH_MAX);
        }
    }
    let near: Vec<bool> = (0..nv).map(|v| f[v] <= 0.0 || g.nb[v].iter().any(|&(w, _)| f[w] <= 0.0)).collect();
    for v in 0..nv {
        if !near[v] {
            continue;
        }
        let dir = mul(g.normal[v], -1.0);
        // hits closer than half an edge are the neighbouring facets at a sharp crease, not a wall
        let hit = grid.ray(&s.pos, &s.tris, s.pos[v], dir, v, 3.0 * t, 0.5 * h);
        tv[v] = (t * stretch[v]).min(0.45 * hit).max(0.2 * t);
        if hit < 3.0 * t {
            body[v] = hit;
        }
    }
    // spread the ray limits softly (as a share of each vertex's own target, which keeps the edge stretch)
    let mut ratio: Vec<f64> = (0..nv).map(|v| tv[v] / (t * stretch[v])).collect();
    for _ in 0..3 {
        let old = ratio.clone();
        for v in 0..nv {
            if !near[v] || g.nb[v].is_empty() {
                continue;
            }
            let c: f64 = g.nb[v].iter().map(|&(w, _)| old[w]).sum::<f64>() / g.nb[v].len() as f64;
            ratio[v] = old[v].min(0.5 * old[v] + 0.5 * c);
        }
    }
    for v in 0..nv {
        if near[v] {
            tv[v] = (ratio[v] * t * stretch[v]).max(0.2 * t);
        }
    }
    if cancel() {
        return None;
    }
    progress(0.65, crate::tr("Netz bauen", "Building mesh"));

    // ---- cut the surface along f = 0 ----
    let mut pos: Vec<P3> = s.pos.clone();
    let mut nrm: Vec<P3> = g.normal.clone();
    let mut cut: HashMap<(usize, usize), usize> = HashMap::new();
    let mut polys: Vec<Vec<usize>> = Vec::with_capacity(s.tris.len());
    let mut rim: Vec<(usize, usize)> = Vec::new(); // boundary a -> b, material on the left
    for tr in &s.tris {
        let m = [f[tr[0]] <= 0.0, f[tr[1]] <= 0.0, f[tr[2]] <= 0.0];
        let cnt = m.iter().filter(|&&x| x).count();
        if cnt == 0 {
            continue;
        }
        if cnt == 3 {
            polys.push(tr.to_vec());
            continue;
        }
        let mut poly: Vec<(usize, bool)> = Vec::new();
        for k in 0..3 {
            let (a, c) = (tr[k], tr[(k + 1) % 3]);
            if m[k] {
                poly.push((a, false));
            }
            if m[k] != m[(k + 1) % 3] {
                let key = if a < c { (a, c) } else { (c, a) };
                let id = *cut.entry(key).or_insert_with(|| {
                    let (p, q) = key;
                    let tt = f[p] / (f[p] - f[q]);
                    pos.push(lerp(s.pos[p], s.pos[q], tt));
                    nrm.push(unit(lerp(g.normal[p], g.normal[q], tt)));
                    tv.push(tv[p] + (tv[q] - tv[p]) * tt);
                    body.push(body[p].min(body[q]));
                    disp.push(disp[p] + (disp[q] - disp[p]) * tt);
                    pos.len() - 1
                });
                poly.push((id, true));
            }
        }
        let k = poly.len();
        for i in 0..k {
            if poly[i].1 && poly[(i + 1) % k].1 {
                rim.push((poly[i].0, poly[(i + 1) % k].0));
            }
        }
        polys.push(poly.into_iter().map(|x| x.0).collect());
    }
    if has_border {
        let all: std::collections::HashSet<(usize, usize)> =
            polys.iter().flat_map(|p| (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))).collect();
        rim = all.iter().filter(|(a, b)| !all.contains(&(*b, *a))).cloned().collect();
        rim.sort_unstable();
    }
    // collapse rim edges shorter than ~0.6 edge (with the link test and a flip test): fewer rim
    // triangles and no needles along the rim
    {
        let mut tl: Vec<[usize; 3]> = polys.iter().flat_map(|p| split(p, &pos)).collect();
        let mut alive = vec![true; tl.len()];
        let mut vt: Vec<Vec<usize>> = vec![Vec::new(); pos.len()];
        for (i, t3) in tl.iter().enumerate() {
            for &v in t3 {
                vt[v].push(i);
            }
        }
        let mut next: HashMap<usize, usize> = HashMap::new();
        let mut prev: HashMap<usize, usize> = HashMap::new();
        for &(a, c) in &rim {
            next.insert(a, c);
            prev.insert(c, a);
        }
        let lim = 0.6 * h;
        let tnorm = |p: &[P3], t3: [usize; 3]| cross(sub(p[t3[1]], p[t3[0]]), sub(p[t3[2]], p[t3[0]]));
        let mut order: Vec<usize> = next.keys().cloned().collect();
        order.sort();
        let mut collapsed = 0usize;
        for &a0 in &order {
            let a = a0;
            loop {
                let Some(&c) = next.get(&a) else { break };
                if c == a || len(sub(pos[c], pos[a])) >= lim {
                    break;
                }
                let Some(&d) = next.get(&c) else { break };
                if d == a {
                    break; // a loop of two
                }
                // loop must keep at least 4 points
                let mut cnt = 0;
                let mut w = d;
                while w != a && cnt < 5 {
                    w = match next.get(&w) {
                        Some(&x) => x,
                        None => break,
                    };
                    cnt += 1;
                }
                if cnt < 3 {
                    break;
                }
                // link test: a and c share exactly one neighbour (one triangle on the boundary edge)
                let nb = |v: usize| -> Vec<usize> {
                    let mut r = Vec::new();
                    for &ti in &vt[v] {
                        if alive[ti] {
                            for &x in &tl[ti] {
                                if x != v && !r.contains(&x) {
                                    r.push(x);
                                }
                            }
                        }
                    }
                    r
                };
                let na = nb(a);
                let nc = nb(c);
                let shared = na.iter().filter(|x| nc.contains(x)).count();
                if shared != 1 {
                    break;
                }
                // flip test for the triangles that move
                let mut ok = true;
                for &ti in &vt[c] {
                    if !alive[ti] || tl[ti].contains(&a) {
                        continue;
                    }
                    let old = tl[ti];
                    let nw = old.map(|x| if x == c { a } else { x });
                    let n0 = tnorm(&pos, old);
                    let n1 = tnorm(&pos, nw);
                    if dot(n0, n1) <= 0.0 || dot(unit(n0), unit(n1)) < 0.5 || min_angle(pos[nw[0]], pos[nw[1]], pos[nw[2]]) < 0.05 {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
                let moving: Vec<usize> = vt[c].clone();
                for ti in moving {
                    if !alive[ti] {
                        continue;
                    }
                    if tl[ti].contains(&a) {
                        alive[ti] = false;
                        continue;
                    }
                    for x in tl[ti].iter_mut() {
                        if *x == c {
                            *x = a;
                        }
                    }
                    vt[a].push(ti);
                }
                vt[c].clear();
                next.remove(&c);
                prev.remove(&c);
                next.insert(a, d);
                prev.insert(d, a);
                collapsed += 1;
            }
        }
        if collapsed > 0 {
            polys = tl.iter().zip(&alive).filter(|(_, al)| **al).map(|(t3, _)| t3.to_vec()).collect();
            rim = next.iter().map(|(&a, &c)| (a, c)).collect();
            rim.sort();
        }
    }
    let np = pos.len();
    let mut is_rim = vec![false; np];
    for &(a, c) in &rim {
        is_rim[a] = true;
        is_rim[c] = true;
    }
    // from here on: triangles only
    if polys.iter().any(|p| p.len() != 3) {
        polys = polys.iter().flat_map(|p| split(p, &pos)).map(|t3| t3.to_vec()).collect();
    }
    let mut vp: Vec<Vec<usize>> = vec![Vec::new(); np];
    for (i, p) in polys.iter().enumerate() {
        for &v in p {
            vp[v].push(i);
        }
    }
    // a move is taken only if no triangle around the point folds or gets needle-thin
    let try_move = |v: usize, mv: P3, pos: &mut Vec<P3>| -> bool {
        let n = nrm[v];
        let mv = sub(mv, mul(n, dot(mv, n)));
        let old = pos[v];
        for frac in [1.0, 0.5, 0.25] {
            let np_ = add(old, mul(mv, frac));
            let mut ok = true;
            for &pi in &vp[v] {
                let t3 = &polys[pi];
                let q = |x: usize| if x == v { np_ } else { pos[x] };
                let (a0, b0, c0) = (pos[t3[0]], pos[t3[1]], pos[t3[2]]);
                let (a1, b1, c1) = (q(t3[0]), q(t3[1]), q(t3[2]));
                let n0 = unit(cross(sub(b0, a0), sub(c0, a0)));
                let n1 = unit(cross(sub(b1, a1), sub(c1, a1)));
                let m0 = min_angle(a0, b0, c0);
                let m1 = min_angle(a1, b1, c1);
                if dot(n0, n1) < 0.7 || m1 < m0.min(5f64.to_radians()) {
                    ok = false;
                    break;
                }
            }
            if ok {
                pos[v] = np_;
                return true;
            }
        }
        false
    };
    // smooth the rim line inside the surface (removes the zigzag of the cut)
    {
        let mut next: HashMap<usize, usize> = HashMap::new();
        let mut prev: HashMap<usize, usize> = HashMap::new();
        for &(a, c) in &rim {
            next.insert(a, c);
            prev.insert(c, a);
        }
        let mut keys: Vec<usize> = next.keys().cloned().collect();
        keys.sort();
        for _ in 0..3 {
            for &v in &keys {
                let (Some(&pv), Some(&nx)) = (prev.get(&v), next.get(&v)) else { continue };
                let target = mul(add(pos[pv], pos[nx]), 0.5);
                let mv = mul(sub(target, pos[v]), 0.4);
                try_move(v, mv, &mut pos);
            }
        }
    }
    // relax the material points next to the rim inside the surface: better triangles
    {
        let mut keys: Vec<usize> = Vec::new();
        for p in &polys {
            if p.iter().any(|&v| is_rim[v]) {
                for &v in p {
                    if !is_rim[v] && v < nv && !keys.contains(&v) {
                        keys.push(v);
                    }
                }
            }
        }
        keys.sort();
        for _ in 0..2 {
            for &v in &keys {
                let mut ns: Vec<usize> = Vec::new();
                for &pi in &vp[v] {
                    for &w in &polys[pi] {
                        if w != v && !ns.contains(&w) {
                            ns.push(w);
                        }
                    }
                }
                if ns.len() < 3 {
                    continue;
                }
                let c = mul(ns.iter().fold([0.0; 3], |acc, &w| add(acc, pos[w])), 1.0 / ns.len() as f64);
                try_move(v, mul(sub(c, pos[v]), 0.4), &mut pos);
            }
        }
    }
    // outlines: chain the rim into loops
    let mut outlines: Vec<Vec<P3>> = Vec::new();
    {
        let mut next: HashMap<usize, usize> = HashMap::new();
        for &(a, c) in &rim {
            next.insert(a, c);
        }
        let mut used: HashMap<usize, bool> = HashMap::new();
        let mut starts: Vec<usize> = next.keys().cloned().collect();
        starts.sort();
        for s0 in starts {
            if used.contains_key(&s0) {
                continue;
            }
            let mut lp = Vec::new();
            let mut v = s0;
            while !used.contains_key(&v) {
                used.insert(v, true);
                lp.push(pos[v]);
                match next.get(&v) {
                    Some(&nx) => v = nx,
                    None => break,
                }
            }
            if lp.len() >= 4 {
                outlines.push(lp);
            }
        }
    }
    // rim directions: in the surface, away from the material
    let mut out_dir: Vec<P3> = vec![[0.0; 3]; np];
    for &(a, c) in &rim {
        let dir = sub(pos[c], pos[a]);
        let nn = unit(add(nrm[a], nrm[c]));
        let right = cross(dir, nn);
        for v in [a, c] {
            out_dir[v] = add(out_dir[v], right);
        }
    }
    for v in 0..np {
        if is_rim[v] {
            let n = nrm[v];
            out_dir[v] = unit(sub(out_dir[v], mul(n, dot(out_dir[v], n))));
        }
    }
    // inner wall: where the surface bends tighter than the wall is thick, the plain offset folds over.
    // There the inner points are smoothed among their neighbours (the wall stays thick); only if that
    // does not untangle them is the wall made thinner.
    // Near the ground the inside keeps its distance from the standing surface, or the wall ends in nothing there.
    let low: Vec<f64> = (0..np)
        .map(|v| {
            let z = pos[v][2] - zmin;
            let zone = st.base.min(3.0 * tv[v]);
            if zone < 1.3 * tv[v] || is_rim[v] || z >= zone {
                return 0.0;
            }
            tv[v] * (1.0 - z / zone) * (1.0 - smoothstep(0.1, 0.6, nrm[v][2]))
        })
        .collect();
    let mut ip: Vec<P3> = (0..np)
        .map(|v| {
            let mut p = sub(pos[v], mul(nrm[v], tv[v]));
            p[2] = p[2].max(if low[v] > 0.0 { pos[v][2] + low[v] } else { zmin });
            p
        })
        .collect();
    let ftris: Vec<[usize; 3]> = polys.iter().flat_map(|p| split(p, &pos)).collect();
    let mut inb: Vec<Vec<usize>> = vec![Vec::new(); np];
    for tri in &ftris {
        for k in 0..3 {
            let (a, c) = (tri[k], tri[(k + 1) % 3]);
            if !inb[a].contains(&c) {
                inb[a].push(c);
            }
            if !inb[c].contains(&a) {
                inb[c].push(a);
            }
        }
    }
    let mut vtf: Vec<Vec<usize>> = vec![Vec::new(); np];
    for (i, tri) in ftris.iter().enumerate() {
        for &v in tri {
            vtf[v].push(i);
        }
    }
    let mut inverted = 0usize;
    const ROUNDS: usize = 70;
    for round in 0..ROUNDS {
        let mut bad = vec![false; np];
        let mut nbad = 0usize;
        for tri in &ftris {
            let [a, b2, c] = *tri;
            let no = cross(sub(pos[b2], pos[a]), sub(pos[c], pos[a]));
            let ni = cross(sub(ip[b2], ip[a]), sub(ip[c], ip[a]));
            if dot(no, ni) <= 0.0 {
                nbad += 1;
                for v in [a, b2, c] {
                    bad[v] = true;
                }
            }
        }
        inverted = nbad;
        #[cfg(not(target_arch = "wasm32"))]
        if round == ROUNDS - 1 {
            for tri in ftris.iter().filter(|tri| {
                let [a, b2, c] = **tri;
                dot(cross(sub(pos[b2], pos[a]), sub(pos[c], pos[a])), cross(sub(ip[b2], ip[a]), sub(ip[c], ip[a]))) <= 0.0
            }).take(6) {
                eprintln!("inv {:?}", tri.map(|v| format!("({:.1},{:.1},{:.1}) tv{:.2} r{} b{:.1}", pos[v][0], pos[v][1], pos[v][2], dot(sub(pos[v], ip[v]), nrm[v]), is_rim[v], if v < nv { body[v] } else { -1.0 })));
            }
        }
        if nbad == 0 || round == ROUNDS - 1 {
            break;
        }
        // grow the region by one ring, then smooth it (rim points stay: the half-round ends there)
        let mut grow = bad.clone();
        for _ in 0..(1 + round / 10).min(6) {
            let g0 = grow.clone();
            for v in 0..np {
                if g0[v] {
                    for &w in &inb[v] {
                        grow[w] = true;
                    }
                }
            }
        }
        let old = ip.clone();
        for v in 0..np {
            if !grow[v] || inb[v].is_empty() {
                continue;
            }
            let c = mul(inb[v].iter().fold([0.0; 3], |acc, &w| add(acc, old[w])), 1.0 / inb[v].len() as f64);
            // rim points end the half-round: they move less
            let wgt = if is_rim[v] { 0.35 } else { 0.6 };
            ip[v] = add(mul(old[v], 1.0 - wgt), mul(c, wgt));
            // the inside of the standing surface stays flat: its points only move sideways
            let foot = st.base > 0.0 && pos[v][2] <= zmin + 1e-9;
            ip[v][2] = if foot && !is_rim[v] { old[v][2] } else { ip[v][2].max(if low[v] > 0.0 { pos[v][2] + 0.8 * low[v] } else { zmin }) };
        }
    }
    // last resort where folds remain: a thinner wall there (the inner point moves towards the outer one)
    for _ in 0..12 {
        if inverted == 0 {
            break;
        }
        let mut bad = vec![false; np];
        let mut nbad = 0;
        for tri in &ftris {
            let [a, b2, c] = *tri;
            let no = cross(sub(pos[b2], pos[a]), sub(pos[c], pos[a]));
            let ni = cross(sub(ip[b2], ip[a]), sub(ip[c], ip[a]));
            if dot(no, ni) <= 0.0 {
                nbad += 1;
                for v in [a, b2, c] {
                    bad[v] = true;
                }
            }
        }
        inverted = nbad;
        for v in 0..np {
            if bad[v] {
                ip[v] = add(pos[v], mul(sub(ip[v], pos[v]), 0.75));
            }
        }
    }
    for v in 0..np {
        tv[v] = dot(sub(pos[v], ip[v]), nrm[v]).max(0.0);
    }
    // relief: move the outer surface only, never so far that the wall gets too thin or a triangle folds
    if disp.iter().any(|x| *x != 0.0) {
        for v in 0..np {
            let low = pos[v][2] < zmin + st.base.max(0.5) && nrm[v][2] < -0.5;
            let floor = -(tv[v] - (0.55 * t).max(st.min_wall)).max(0.0);
            let rise = if st.base > 0.0 { smoothstep(0.3 * st.base, st.base + 0.5, pos[v][2] - zmin) } else { 1.0 };
            let rise = if st.open_top > 0.0 { rise * smoothstep(zcut, zcut - st.web - t, pos[v][2]) } else { rise };
            disp[v] = if low { 0.0 } else { (disp[v] * rise).max(floor) };
        }
        settle(&pos, &nrm, &ftris, &mut disp);
        for v in 0..np {
            pos[v] = add(pos[v], mul(nrm[v], disp[v]));
            pos[v][2] = pos[v][2].max(zmin);
            tv[v] = (tv[v] + disp[v]).max(0.0);
        }
    }
    // printed wall: where the body itself is thin, the two walls meet and the body is solid there
    let mut thin = 0usize;
    let mut min_wall = f64::INFINITY;
    let mut seen = vec![false; np];
    for p in &polys {
        for &v in p {
            if seen[v] {
                continue;
            }
            seen[v] = true;
            let mut eff = if body[v].is_finite() { tv[v].max(body[v].min(2.0 * t)) } else { tv[v] };
            if eff < st.min_wall {
                // measure for real: distance from the inner point to the outer surface
                eff = eff.max(grid.near_dist(&s.pos, &s.tris, ip[v], 2.0 * t));
            }
            min_wall = min_wall.min(eff);
            if eff < st.min_wall {
                thin += 1;
                #[cfg(not(target_arch = "wasm32"))]
                if thin % 8 == 1 {
                    eprintln!("thin v{} ({:.1},{:.1},{:.1}) tv{:.2} body{:.2} rim{} lat{:.2}", v, pos[v][0], pos[v][1], pos[v][2], tv[v], body[v], is_rim[v], len(sub(sub(pos[v], ip[v]), mul(nrm[v], tv[v]))));
                }
            }
        }
    }

    // ---- indexed output: outer vertex i, inner vertex np + i, rim ring vertices after ----
    let mut idx = vec![u32::MAX; 2 * np];
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut vid = |v: usize, inside: bool, verts: &mut Vec<[f32; 3]>| -> u32 {
        let k = if inside { np + v } else { v };
        if idx[k] == u32::MAX {
            let p = if inside { ip[v] } else { pos[v] };
            verts.push([p[0] as f32, p[1] as f32, p[2] as f32]);
            idx[k] = (verts.len() - 1) as u32;
        }
        idx[k]
    };
    for tri in &ftris {
        {
            let [a, b2, c] = *tri;
            let (oa, ob, oc) = (vid(a, false, &mut verts), vid(b2, false, &mut verts), vid(c, false, &mut verts));
            tris.push([oa, ob, oc]);
            let (ia, ib, ic) = (vid(a, true, &mut verts), vid(b2, true, &mut verts), vid(c, true, &mut verts));
            tris.push([ia, ic, ib]);
        }
    }
    let mut ring_base: HashMap<usize, u32> = HashMap::new();
    let mut ring_id = |v: usize, k: usize, verts: &mut Vec<[f32; 3]>| -> u32 {
        if k == 0 {
            return vid(v, false, verts);
        }
        if k == kk {
            return vid(v, true, verts);
        }
        let base = *ring_base.entry(v).or_insert_with(|| {
            let b0 = verts.len() as u32;
            let m = out_dir[v];
            let tw = tv[v];
            for j in 1..kk {
                let th = std::f64::consts::PI * j as f64 / kk as f64;
                let mut p = add(sub(pos[v], mul(nrm[v], 0.5 * tw * (1.0 - th.cos()))), mul(m, 0.5 * tw * th.sin()));
                p[2] = p[2].max(zmin);
                verts.push([p[0] as f32, p[1] as f32, p[2] as f32]);
            }
            b0
        });
        base + (k - 1) as u32
    };
    for &(a, c) in &rim {
        for k in 0..kk {
            let (a0, c0) = (ring_id(a, k, &mut verts), ring_id(c, k, &mut verts));
            let (a1, c1) = (ring_id(a, k + 1, &mut verts), ring_id(c, k + 1, &mut verts));
            tris.push([c0, a0, a1]);
            tris.push([c0, a1, c1]);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let nf = ftris.len() * 2;
        let vp = |i: u32| { let v = verts[i as usize]; [v[0] as f64, v[1] as f64, v[2] as f64] };
        let mut cnt = [0usize; 3];
        for (i, t) in tris.iter().enumerate() {
            if min_angle(vp(t[0]), vp(t[1]), vp(t[2])).to_degrees() < 2.0 {
                cnt[if i >= nf { 2 } else { i % 2 }] += 1;
            }
        }
        eprintln!("needles outer {} inner {} rim {} (rim segs {}, kk {})", cnt[0], cnt[1], cnt[2], rim.len(), kk);
    }
    progress(0.75, crate::tr("Netz prüfen", "Checking mesh"));
    let mut check = MeshCheck {
        inverted_inner: inverted,
        thin_wall_vertices: thin,
        min_wall_mm: if min_wall.is_finite() { min_wall } else { t },
        min_web_mm: 2.0 * hw + t,
        ..Default::default()
    };
    check_mesh(&verts, &tris, &mut check);
    let triangles = tris.len();
    Some(SkinOut { verts, tris, triangles, cells, cell_size: d, holes, outlines, need_edge: None, check, edge: h, layout: None })
}
