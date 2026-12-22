//! Design building blocks of the skin: styles, flow directions, smooth cell distances, merged cells.

use crate::geom::Rng;
use crate::surf::{Surf, P3};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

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
pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let w = if (b - a).abs() < 1e-9 { 1e-9 } else { b - a };
    let u = ((x - a) / w).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Voronoi,
    /// round holes of different sizes
    Bubbles,
    /// seeds on a golden-angle spiral
    Sunflower,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow {
    None,
    Vertical,
    Ring,
    Spiral,
    Swirl,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fade {
    None,
    /// closed at the bottom, open at the top
    Bottom,
    Top,
    /// single closed cells
    Random,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Relief {
    None,
    Cushion,
    Veins,
    /// shallow bowls with ridges between them
    Hammered,
}

#[derive(Clone, Debug)]
pub struct Art {
    pub kind: Kind,
    pub flow: Flow,
    /// 1 = round cells, 3 = three times as long as wide
    pub stretch: f64,
    /// share of cells that melt together with a neighbour
    pub merge: f64,
    /// share of cells filled with a fine net, its cell size relative to the coarse one, and how much
    /// deeper it lies (share of the wall)
    pub lace: f64,
    pub lace_ratio: f64,
    pub recess: f64,
    pub fade: Fade,
    pub fade_amount: f64,
    /// extra web width towards the bottom (1 = twice as wide)
    pub web_grad: f64,
    pub relief: Relief,
    pub relief_height: f64,
    /// no openings at all: the body stays closed and only its surface is shaped
    pub relief_only: bool,
    /// 0 off, 1 left/right (X), 2 front/back (Y)
    pub mirror: u8,
}

impl Default for Art {
    fn default() -> Self {
        Art {
            kind: Kind::Voronoi,
            flow: Flow::None,
            stretch: 1.0,
            merge: 0.0,
            lace: 0.0,
            lace_ratio: 0.42,
            recess: 0.0,
            fade: Fade::None,
            fade_amount: 0.4,
            web_grad: 0.0,
            relief: Relief::None,
            relief_height: 0.0,
            relief_only: false,
            mirror: 0,
        }
    }
}

pub struct Look {
    pub cell: f64,
    pub web: f64,
    pub round: f64,
    pub node: f64,
    pub relax: Option<usize>,
    pub overhang: bool,
    pub min_web: f64,
    pub art: Art,
}

/// The named styles. `c` = cell size, `t` = wall thickness (mm).
pub fn look(name: &str, c: f64, t: f64) -> Look {
    let mk = |web: f64, round: f64, node: f64, art: Art| Look { cell: c, web, round, node, relax: None, overhang: false, min_web: 0.0, art };
    let a = Art::default();
    match name {
        "skin" => mk((0.36 * c).max(t * 1.5), 1.0, 0.0, a),
        "filigree" => Look { cell: 1.1 * c, ..mk((0.1 * c).max(t * 1.15), 0.3, 0.1, a) },
        "robust" => Look { overhang: true, min_web: 2.0, ..mk((0.25 * c).max(t * 1.6).max(2.4), 0.6, 0.35, a) },
        "bone" => Look { cell: 1.3 * c, ..mk((0.24 * c).max(t * 1.35), 0.8, 0.6, Art { flow: Flow::Vertical, stretch: 1.5, web_grad: 0.5, ..a }) },
        "roots" => Look { cell: 1.45 * c, ..mk((0.2 * c).max(t * 1.3), 0.45, 0.35, Art { flow: Flow::Vertical, stretch: 2.8, web_grad: 0.4, ..a }) },
        "swirl" => Look { cell: 1.35 * c, ..mk((0.18 * c).max(t * 1.3), 0.45, 0.25, Art { flow: Flow::Swirl, stretch: 2.8, ..a }) },
        "coral" => mk((0.25 * c).max(t * 1.4), 1.0, 0.2, Art { merge: 0.35, ..a }),
        "wing" => Look { cell: 1.9 * c, ..mk((0.3 * c).max(t * 1.9), 0.3, 0.1, Art { lace: 1.0, lace_ratio: 0.42, recess: 0.35, ..a }) },
        "lace" => Look { cell: 1.6 * c, ..mk((0.24 * c).max(t * 1.6), 0.5, 0.15, Art { lace: 0.5, lace_ratio: 0.44, recess: 0.3, ..a }) },
        "foam" => Look { relax: Some(1), ..mk((0.12 * c).max(t * 1.25), 0.0, 0.0, Art { kind: Kind::Bubbles, ..a }) },
        "sunflower" => mk((0.2 * c).max(t * 1.35), 0.8, 0.1, Art { kind: Kind::Sunflower, ..a }),
        "dissolve" => mk((0.2 * c).max(t * 1.35), 0.7, 0.15, Art { fade: Fade::Bottom, fade_amount: 0.35, relief: Relief::Veins, relief_height: 0.07 * c, ..a }),
        "mosaic" => mk((0.18 * c).max(t * 1.3), 0.5, 0.1, Art { fade: Fade::Random, fade_amount: 0.3, relief: Relief::Cushion, relief_height: 0.13 * c, ..a }),
        "twist" => Look { cell: 1.45 * c, ..mk((0.2 * c).max(t * 1.3), 0.45, 0.3, Art { flow: Flow::Spiral, stretch: 2.8, ..a }) },
        "marble" => Look { cell: 1.6 * c, relax: Some(1), ..mk((0.36 * c).max(t * 1.6), 0.9, 0.35, a) },
        "cushion" => mk(0.2 * c, 0.5, 0.0, Art { relief: Relief::Cushion, relief_height: 0.12 * c, relief_only: true, ..a }),
        "veins" => mk(0.2 * c, 0.5, 0.0, Art { relief: Relief::Veins, relief_height: 0.1 * c, relief_only: true, ..a }),
        "hammered" => mk(0.2 * c, 0.0, 0.0, Art { relief: Relief::Hammered, relief_height: 0.12 * c, relief_only: true, ..a }),
        _ => mk((0.17 * c).max(t * 1.3), 0.35, 0.15, a),
    }
}

/// Unit direction in the surface and the local stretch (fades to 1 where the direction is undefined).
pub fn flow_field(pos: &[P3], nrm: &[P3], art: &Art, d: f64, seed: u64) -> Vec<(P3, f64)> {
    let mut rng = Rng::new(seed.wrapping_add(31));
    let waves: Vec<(P3, P3, f64)> = (0..5)
        .map(|_| {
            let mut r = || 2.0 * rng.next() - 1.0;
            let k = [r(), r(), r()];
            let a = [r(), r(), r()];
            let k = mul(k, std::f64::consts::TAU / (6.0 * d) / len(k).max(0.2));
            (k, mul(a, 1.0 / len(a).max(0.2)), 0.0)
        })
        .enumerate()
        .map(|(i, (k, a, _))| (k, a, i as f64 * 1.7))
        .collect();
    pos.iter()
        .zip(nrm)
        .map(|(p, n)| {
            let up = if art.flow == Flow::Swirl {
                waves.iter().fold([0.0; 3], |acc, (k, a, ph)| add(acc, mul(*a, (dot(*k, *p) + ph).sin())))
            } else {
                [0.0, 0.0, 1.0]
            };
            let v = sub(up, mul(*n, dot(up, *n)));
            let l = len(v);
            let mut t = if l < 1e-9 { [1.0, 0.0, 0.0] } else { mul(v, 1.0 / l) };
            let b = cross(*n, t);
            match art.flow {
                Flow::Ring => t = b,
                Flow::Spiral => t = add(mul(t, 0.643), mul(b, 0.766)),
                _ => {}
            }
            (t, 1.0 + (art.stretch - 1.0) * smoothstep(0.1, 0.5, l))
        })
        .collect()
}

/// Length of a vector in the stretched measure.
pub fn metric_len(e: P3, f: (P3, f64)) -> f64 {
    let a = dot(e, f.0);
    let r = (dot(e, e) - a * a).max(0.0);
    (a * a / f.1 + r * f.1).sqrt()
}

pub const K: usize = 3;
/// The three nearest cells of each vertex: (distance, label).
pub type Near = Vec<[(f64, usize); K]>;

/// Smooth distances to the nearest seeds: one local fast-marching run per seed, in the stretched measure.
pub fn near_smooth(pos: &[P3], tris: &[[usize; 3]], vt: &[Vec<u32>], seeds: &[usize], reach: &[f64], flow: Option<&[(P3, f64)]>) -> Near {
    let n = pos.len();
    let mut out: Near = vec![[(f64::INFINITY, usize::MAX); K]; n];
    let mut d = vec![f64::INFINITY; n];
    let mut known = vec![false; n];
    let mut touched: Vec<usize> = Vec::new();
    let mut h = BinaryHeap::new();
    // squeeze a vector so that its plain length is the length in the stretched measure
    let sq = |e: P3, v: usize| -> P3 {
        match flow {
            Some(f) => {
                let (t, s) = f[v];
                let a = dot(e, t);
                let r = s.sqrt();
                add(mul(e, r), mul(t, a / r - a * r))
            }
            None => e,
        }
    };
    for (li, &sv) in seeds.iter().enumerate() {
        d[sv] = 0.0;
        touched.push(sv);
        h.push(Reverse((0u64, sv)));
        while let Some(Reverse((xb, v))) = h.pop() {
            let x = f64::from_bits(xb);
            if known[v] || x > d[v] {
                continue;
            }
            known[v] = true;
            if x < out[v][K - 1].0 {
                out[v][K - 1] = (x, li);
                for k in (1..K).rev() {
                    if out[v][k].0 < out[v][k - 1].0 {
                        out[v].swap(k, k - 1);
                    }
                }
            }
            if x > reach[li] {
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
                    // the corner a is the origin
                    let (wp, wq) = (sq(sub(pos[p], pos[a]), a), sq(sub(pos[q], pos[a]), a));
                    let mut c = f64::INFINITY;
                    if known[p] {
                        c = c.min(d[p] + len(wp));
                    }
                    if known[q] {
                        c = c.min(d[q] + len(wq));
                    }
                    if known[p] && known[q] {
                        let e = sub(wq, wp);
                        let l = len(e);
                        if l > 1e-12 {
                            let g = -(d[q] - d[p]) / l;
                            if g.abs() < 0.999 {
                                let u = mul(e, 1.0 / l);
                                let al = dot(wp, u);
                                let hh = len(sub(wp, mul(u, al)));
                                let s = ((g * hh / (1.0 - g * g).sqrt() - al) / l).clamp(0.0, 1.0);
                                c = c.min(d[p] + s * (d[q] - d[p]) + len(add(wp, mul(e, s))));
                            }
                        }
                    }
                    if c < d[a] {
                        if !d[a].is_finite() {
                            touched.push(a);
                        }
                        d[a] = c;
                        h.push(Reverse((c.to_bits(), a)));
                    }
                }
            }
        }
        for v in touched.drain(..) {
            d[v] = f64::INFINITY;
            known[v] = false;
        }
    }
    out
}

fn seg_dist(p: P3, a: P3, b: P3) -> f64 {
    let e = sub(b, a);
    let l2 = dot(e, e);
    let t = if l2 < 1e-18 { 0.0 } else { (dot(sub(p, a), e) / l2).clamp(0.0, 1.0) };
    len(sub(p, add(a, mul(e, t))))
}

/// Start values for the distance to the borders between groups of cells (`usize::MAX` = not part of it).
pub fn border_init(pos: &[P3], tris: &[[usize; 3]], near: &Near, group: impl Fn(usize) -> usize, use_tri: impl Fn(&[usize; 3]) -> bool) -> Vec<f64> {
    let mut init = vec![f64::INFINITY; pos.len()];
    let g_of = |v: usize| if near[v][0].1 == usize::MAX { usize::MAX } else { group(near[v][0].1) };
    let to = |v: usize, g: usize| -> Option<f64> {
        let own = near[v][0].0;
        near[v].iter().find(|x| x.1 != usize::MAX && group(x.1) == g).map(|x| x.0 - own)
    };
    for t in tris {
        let g = [g_of(t[0]), g_of(t[1]), g_of(t[2])];
        if (g[0] == g[1] && g[1] == g[2]) || g.contains(&usize::MAX) || !use_tri(t) {
            continue;
        }
        let mut cr: Vec<P3> = Vec::with_capacity(3);
        for k in 0..3 {
            let j = (k + 1) % 3;
            if g[k] != g[j] {
                let s = match (to(t[k], g[j]), to(t[j], g[k])) {
                    (Some(a), Some(b)) if a + b > 1e-12 => a / (a + b),
                    _ => 0.5,
                };
                cr.push(add(pos[t[k]], mul(sub(pos[t[j]], pos[t[k]]), s)));
            }
        }
        for &v in t {
            let x = if cr.len() == 2 {
                seg_dist(pos[v], cr[0], cr[1])
            } else {
                let c = mul(add(add(cr[0], cr[1]), cr[2]), 1.0 / 3.0);
                cr.iter().map(|q| seg_dist(pos[v], *q, c)).fold(f64::INFINITY, f64::min)
            };
            init[v] = init[v].min(x);
        }
    }
    init
}

/// Melts a share of the cells together with one neighbour (sometimes two): group number per cell.
pub fn merge_cells(near: &Near, tris: &[[usize; 3]], n: usize, share: f64, seed: u64) -> Vec<usize> {
    let mut adj: Vec<BTreeMap<usize, usize>> = vec![BTreeMap::new(); n];
    for t in tris {
        for k in 0..3 {
            let (a, b) = (near[t[k]][0].1, near[t[(k + 1) % 3]][0].1);
            if a != b && a < n && b < n {
                *adj[a].entry(b).or_default() += 1;
                *adj[b].entry(a).or_default() += 1;
            }
        }
    }
    let mut rng = Rng::new(seed.wrapping_add(47));
    let mut group: Vec<usize> = (0..n).collect();
    let mut size = vec![1usize; n];
    for i in 0..n {
        let (r, pick) = (rng.next(), rng.next());
        if r > share || size[group[i]] > 1 {
            continue;
        }
        // neighbours with a long common border: the pair becomes one bean, not two drops
        let mx = adj[i].values().cloned().max().unwrap_or(0);
        let c: Vec<usize> = adj[i].iter().filter(|(j, w)| **w * 3 > mx * 2 && size[group[**j]] < 3).map(|(j, _)| *j).collect();
        if c.is_empty() {
            continue;
        }
        let j = c[((pick * c.len() as f64) as usize).min(c.len() - 1)];
        size[group[j]] += 1;
        group[i] = group[j];
    }
    group
}

/// Seeds on a golden-angle spiral around the body's own middle line.
pub fn sunflower(s: &Surf, area: &[f64], n: usize, d: f64, phase: f64) -> Vec<usize> {
    let mut ord: Vec<usize> = (0..s.pos.len()).collect();
    ord.sort_by(|&a, &b| s.pos[a][2].partial_cmp(&s.pos[b][2]).unwrap());
    let total: f64 = area.iter().sum();
    let (z0, z1) = (s.pos[ord[0]][2], s.pos[*ord.last().unwrap()][2]);
    // middle of each slice, smoothed
    const B: usize = 24;
    let bin = |z: f64| (((z - z0) / (z1 - z0).max(1e-9) * B as f64) as usize).min(B - 1);
    let mut c = vec![[0.0f64; 3]; B];
    for &v in &ord {
        let k = bin(s.pos[v][2]);
        c[k] = add(c[k], [s.pos[v][0] * area[v], s.pos[v][1] * area[v], area[v]]);
    }
    let mid = |z: f64| {
        let x = ((z - z0) / (z1 - z0).max(1e-9) * B as f64 - 0.5).clamp(0.0, B as f64 - 1.0);
        let mut a = [0.0; 3];
        for (k, q) in c.iter().enumerate() {
            a = add(a, mul(*q, (2.5 - (k as f64 - x).abs()).max(0.0) + 1e-6));
        }
        [a[0] / a[2].max(1e-12), a[1] / a[2].max(1e-12)]
    };
    let ga = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let mut seeds: Vec<usize> = Vec::new();
    let (mut i, mut acc, mut lo) = (0usize, 0.0, 0usize);
    for (k, &v) in ord.iter().enumerate() {
        acc += area[v];
        while i < n && acc >= (i as f64 + 0.5) / n as f64 * total {
            let z = s.pos[v][2];
            let m = mid(z);
            let th = i as f64 * ga + phase;
            let dir = [th.cos(), th.sin()];
            while s.pos[ord[lo]][2] < z - 0.5 * d {
                lo += 1;
            }
            let mut best = (f64::INFINITY, v);
            for &w in ord[lo..].iter().take_while(|&&w| s.pos[w][2] <= z + 0.5 * d) {
                let q = [s.pos[w][0] - m[0], s.pos[w][1] - m[1]];
                let r = (q[0] * q[0] + q[1] * q[1]).sqrt();
                let off = (r - q[0] * dir[0] - q[1] * dir[1]) * r * 2.0; // about (sideways distance)^2
                let dz = s.pos[w][2] - z;
                let e = off + dz * dz;
                if e < best.0 {
                    best = (e, w);
                }
            }
            if seeds.iter().all(|&o| len(sub(s.pos[o], s.pos[best.1])) > 0.45 * d) {
                seeds.push(best.1);
            }
            i += 1;
        }
        let _ = k;
    }
    // flat and long bodies: the spiral leaves gaps, fill them from the widest one down
    let mut far: Vec<f64> = s.pos.iter().map(|p| seeds.iter().map(|&o| len(sub(s.pos[o], *p))).fold(f64::INFINITY, f64::min)).collect();
    while seeds.len() < n {
        let (v, x) = far.iter().enumerate().fold((0, 0.0), |b, (i, &x)| if x > b.1 { (i, x) } else { b });
        if x < 0.6 * d {
            break;
        }
        seeds.push(v);
        for (i, p) in s.pos.iter().enumerate() {
            far[i] = far[i].min(len(sub(s.pos[v], *p)));
        }
    }
    seeds
}

/// Mirrors the seeds of one half to the other. None when the body itself is not symmetric.
pub fn mirror_seeds(pos: &[P3], seeds: &[usize], axis: usize, d: f64) -> Option<Vec<usize>> {
    let lo = pos.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let hi = pos.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
    let c = 0.5 * (lo + hi);
    let nearest = |p: P3| {
        pos.iter().enumerate().fold((f64::INFINITY, 0), |b, (i, q)| {
            let e = len(sub(*q, p));
            if e < b.0 { (e, i) } else { b }
        })
    };
    let mut out = Vec::new();
    let (mut miss, mut sides) = (0, 0);
    for &v in seeds {
        let mut p = pos[v];
        let off = p[axis] - c;
        if off.abs() < 0.28 * d {
            p[axis] = c;
            out.push(nearest(p).1);
        } else if off > 0.0 {
            sides += 1;
            out.push(v);
            p[axis] = c - off;
            let (e, w) = nearest(p);
            if e > 0.3 * d { miss += 1 } else { out.push(w) }
        }
    }
    let mut keep: Vec<usize> = Vec::new();
    for v in out {
        if keep.iter().all(|&o| len(sub(pos[o], pos[v])) > 0.35 * d) {
            keep.push(v);
        }
    }
    if miss * 8 > sides || keep.len() < 4 { None } else { Some(keep) }
}

/// Makes fields symmetric: the points of one half take the values found at their mirror image.
pub fn mirror_fields(pos: &[P3], nrm: &[P3], axis: usize, h: f64, fields: &mut [&mut Vec<f64>]) {
    let lo = pos.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let hi = pos.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
    let c = 0.5 * (lo + hi);
    let r = 1.5 * h;
    let key = |p: P3| [(p[0] / r).floor() as i64, (p[1] / r).floor() as i64, (p[2] / r).floor() as i64];
    let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = std::collections::HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        if p[axis] >= c - 2.0 * r {
            grid.entry(key(*p)).or_default().push(i as u32);
        }
    }
    let old: Vec<Vec<f64>> = fields.iter().map(|f| (**f).clone()).collect();
    for v in 0..pos.len() {
        if pos[v][axis] >= c {
            continue;
        }
        let (mut q, mut n) = (pos[v], nrm[v]);
        q[axis] = 2.0 * c - q[axis];
        n[axis] = -n[axis];
        let k = key(q);
        let mut sum = vec![0.0; old.len()];
        let mut w = 0.0;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for &o in grid.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                        let o = o as usize;
                        let e = len(sub(pos[o], q));
                        if e < r && nrm[o][0] * n[0] + nrm[o][1] * n[1] + nrm[o][2] * n[2] > 0.3 {
                            let g = 1.0 / (e * e + 0.01 * h * h);
                            w += g;
                            old.iter().enumerate().for_each(|(i, f)| sum[i] += g * f[o]);
                        }
                    }
                }
            }
        }
        if w > 0.0 {
            fields.iter_mut().enumerate().for_each(|(i, f)| f[v] = sum[i] / w);
        }
    }
}
