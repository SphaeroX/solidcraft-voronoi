//! 2D geometry and the Voronoi pattern generator (no host calls in here).

pub type V = [f64; 2];

#[inline]
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
#[inline]
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}
#[inline]
pub fn mul(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s]
}
#[inline]
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
#[inline]
pub fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
#[inline]
pub fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
#[inline]
pub fn dist(a: V, b: V) -> f64 {
    len(sub(a, b))
}

pub fn signed_area(p: &[V]) -> f64 {
    let n = p.len();
    let mut s = 0.0;
    for i in 0..n {
        s += cross(p[i], p[(i + 1) % n]);
    }
    0.5 * s
}

pub fn centroid(p: &[V]) -> V {
    let n = p.len();
    let mut a = 0.0;
    let mut c = [0.0, 0.0];
    for i in 0..n {
        let (p0, p1) = (p[i], p[(i + 1) % n]);
        let w = cross(p0, p1);
        a += w;
        c[0] += (p0[0] + p1[0]) * w;
        c[1] += (p0[1] + p1[1]) * w;
    }
    if a.abs() < 1e-12 {
        let mut m = [0.0, 0.0];
        for q in p {
            m = add(m, *q);
        }
        return mul(m, 1.0 / n.max(1) as f64);
    }
    [c[0] / (3.0 * a), c[1] / (3.0 * a)]
}

pub fn point_in_poly(p: V, poly: &[V]) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if p[0] < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Closest point on segment ab to p, with the segment parameter.
pub fn closest_on_seg(p: V, a: V, b: V) -> (V, f64) {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 < 1e-18 {
        return (a, 0.0);
    }
    let t = (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0);
    (add(a, mul(ab, t)), t)
}

/// Keep the part of the convex polygon where n·x >= c (Sutherland–Hodgman, one plane).
pub fn clip_halfplane(poly: &[V], n: V, c: f64) -> Vec<V> {
    let m = poly.len();
    let mut out = Vec::with_capacity(m + 2);
    if m == 0 {
        return out;
    }
    for i in 0..m {
        let a = poly[i];
        let b = poly[(i + 1) % m];
        let da = dot(n, a) - c;
        let db = dot(n, b) - c;
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push(add(a, mul(sub(b, a), t)));
        }
    }
    out
}

/// A closed boundary loop of the field. Material side is to the left of each directed
/// segment (outer loop counter-clockwise, holes clockwise). `margin` is the material
/// that must stay next to it.
pub struct Loop {
    pub pts: Vec<V>,
    pub margin: f64,
    pub hole: bool,
}

pub struct Field {
    pub loops: Vec<Loop>, // loops[0] is the outer loop
    pub bb_min: V,
    pub bb_max: V,
}

impl Field {
    pub fn new(mut loops: Vec<Loop>) -> Field {
        for l in loops.iter_mut() {
            let a = signed_area(&l.pts);
            if (a < 0.0) != l.hole {
                l.pts.reverse();
            }
        }
        let mut bb_min = [f64::MAX, f64::MAX];
        let mut bb_max = [f64::MIN, f64::MIN];
        for p in &loops[0].pts {
            bb_min = [bb_min[0].min(p[0]), bb_min[1].min(p[1])];
            bb_max = [bb_max[0].max(p[0]), bb_max[1].max(p[1])];
        }
        Field { loops, bb_min, bb_max }
    }

    pub fn area(&self) -> f64 {
        self.loops.iter().map(|l| signed_area(&l.pts)).sum::<f64>().abs()
    }

    pub fn inside(&self, p: V) -> bool {
        if !point_in_poly(p, &self.loops[0].pts) {
            return false;
        }
        !self.loops[1..].iter().any(|l| point_in_poly(p, &l.pts))
    }

    /// Smallest (distance to loop − loop margin) over all loops, negative when outside.
    pub fn clearance(&self, p: V) -> f64 {
        let inside = self.inside(p);
        let mut best = f64::MAX;
        for l in &self.loops {
            let n = l.pts.len();
            for i in 0..n {
                let (c, _) = closest_on_seg(p, l.pts[i], l.pts[(i + 1) % n]);
                let d = dist(p, c) - l.margin;
                if d < best {
                    best = d;
                }
            }
        }
        if inside {
            best
        } else {
            -1.0 - best.abs()
        }
    }

    /// Distance to the outer loop only (for the edge gradient).
    pub fn dist_outer(&self, p: V) -> f64 {
        let l = &self.loops[0];
        let n = l.pts.len();
        let mut best = f64::MAX;
        for i in 0..n {
            let (c, _) = closest_on_seg(p, l.pts[i], l.pts[(i + 1) % n]);
            best = best.min(dist(p, c));
        }
        best
    }

    /// The half-plane (n, c: keep n·x >= c) that keeps clear of the boundary feature
    /// closest to q, seen from seed s.
    fn constraint_for(&self, q: V, s: V) -> Option<(V, f64)> {
        let mut best: Option<(f64, usize, usize, f64)> = None;
        for (li, l) in self.loops.iter().enumerate() {
            let n = l.pts.len();
            for i in 0..n {
                let (c, t) = closest_on_seg(q, l.pts[i], l.pts[(i + 1) % n]);
                let d = dist(q, c);
                if best.map_or(true, |b| d < b.0) {
                    best = Some((d, li, i, t));
                }
            }
        }
        let (_, li, i, t) = best?;
        let l = &self.loops[li];
        let n = l.pts.len();
        let a = l.pts[i];
        let b = l.pts[(i + 1) % n];
        let e = sub(b, a);
        let el = len(e);
        if el > 1e-12 && t > 1e-9 && t < 1.0 - 1e-9 {
            let nl = [-e[1] / el, e[0] / el]; // interior normal
            // the edge's own line, when the seed lies well on its material side
            if dot(nl, s) - dot(nl, a) >= l.margin * 1.05 {
                return Some((nl, dot(nl, a) + l.margin));
            }
        }
        // otherwise a plane square to the line from the boundary point to the seed
        let c = add(a, mul(e, t));
        let u = sub(s, c);
        let ul = len(u);
        if ul < 1e-12 {
            return None;
        }
        let u = mul(u, 1.0 / ul);
        Some((u, dot(u, c) + l.margin))
    }
}

/// Small deterministic PRNG (xorshift64*).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
    }
    pub fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Gradient {
    None,
    Linear,
    Radial,
    Edge,
}

pub struct Settings {
    pub cell: f64,
    pub web: f64,
    pub relax: u32,
    pub roundness: f64,
    pub min_opening: f64,
    pub gradient: Gradient,
    pub gradient_factor: f64,
    pub gradient_angle_deg: f64,
    pub gradient_invert: bool,
    pub seed: u64,
}

/// Local cell size function.
pub struct SizeFn {
    base: f64,
    kind: Gradient,
    factor: f64,
    dir: V,
    tmin: f64,
    tmax: f64,
    center: V,
    rmax: f64,
    emax: f64,
    invert: bool,
}

impl SizeFn {
    pub fn new(f: &Field, s: &Settings) -> SizeFn {
        let a = s.gradient_angle_deg.to_radians();
        let dir = [a.cos(), a.sin()];
        let outer = &f.loops[0].pts;
        let (mut tmin, mut tmax) = (f64::MAX, f64::MIN);
        for p in outer {
            let t = dot(*p, dir);
            tmin = tmin.min(t);
            tmax = tmax.max(t);
        }
        let center = centroid(outer);
        let rmax = outer.iter().map(|p| dist(*p, center)).fold(0.0, f64::max);
        // largest distance to the outer edge, sampled on a grid
        let mut emax: f64 = 1e-9;
        if s.gradient == Gradient::Edge {
            let k = 24;
            for i in 0..=k {
                for j in 0..=k {
                    let p = [
                        f.bb_min[0] + (f.bb_max[0] - f.bb_min[0]) * i as f64 / k as f64,
                        f.bb_min[1] + (f.bb_max[1] - f.bb_min[1]) * j as f64 / k as f64,
                    ];
                    if f.inside(p) {
                        emax = emax.max(f.dist_outer(p));
                    }
                }
            }
        }
        SizeFn {
            base: s.cell,
            kind: s.gradient,
            factor: s.gradient_factor.max(1.0),
            dir,
            tmin,
            tmax: tmax.max(tmin + 1e-9),
            center,
            rmax: rmax.max(1e-9),
            emax,
            invert: s.gradient_invert,
        }
    }
    pub fn at(&self, p: V, f: &Field) -> f64 {
        let t = match self.kind {
            Gradient::None => return self.base,
            Gradient::Linear => (dot(p, self.dir) - self.tmin) / (self.tmax - self.tmin),
            Gradient::Radial => dist(p, self.center) / self.rmax,
            Gradient::Edge => f.dist_outer(p) / self.emax,
        };
        let t = t.clamp(0.0, 1.0);
        let t = if self.invert { 1.0 - t } else { t };
        // sizes from base/sqrt(F) to base*sqrt(F)
        self.base * self.factor.powf(t - 0.5)
    }
    pub fn max(&self) -> f64 {
        if self.kind == Gradient::None {
            self.base
        } else {
            self.base * self.factor.sqrt()
        }
    }
    pub fn min(&self) -> f64 {
        if self.kind == Gradient::None {
            self.base
        } else {
            self.base / self.factor.sqrt()
        }
    }
    pub fn scale(&mut self, k: f64) {
        self.base *= k;
    }
}

struct Grid {
    size: f64,
    origin: V,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<usize>>,
}
impl Grid {
    fn new(min: V, max: V, size: f64) -> Grid {
        let nx = (((max[0] - min[0]) / size).ceil() as usize + 1).min(4000);
        let ny = (((max[1] - min[1]) / size).ceil() as usize + 1).min(4000);
        let size = size.max((max[0] - min[0]) / nx as f64).max((max[1] - min[1]) / ny as f64);
        Grid { size, origin: min, nx, ny, cells: vec![Vec::new(); nx * ny] }
    }
    fn key(&self, p: V) -> (i64, i64) {
        (
            ((p[0] - self.origin[0]) / self.size).floor() as i64,
            ((p[1] - self.origin[1]) / self.size).floor() as i64,
        )
    }
    fn insert(&mut self, p: V, idx: usize) {
        let (i, j) = self.key(p);
        let i = i.clamp(0, self.nx as i64 - 1) as usize;
        let j = j.clamp(0, self.ny as i64 - 1) as usize;
        self.cells[j * self.nx + i].push(idx);
    }
    fn query(&self, p: V, r: f64, out: &mut Vec<usize>) {
        out.clear();
        let k = (r / self.size).ceil() as i64;
        let (ci, cj) = self.key(p);
        for j in (cj - k).max(0)..=(cj + k).min(self.ny as i64 - 1) {
            for i in (ci - k).max(0)..=(ci + k).min(self.nx as i64 - 1) {
                out.extend_from_slice(&self.cells[j as usize * self.nx + i as usize]);
            }
        }
    }
}

/// Poisson-disk style seeding with variable radius (dart throwing on a grid).
pub fn seed_points(f: &Field, sf: &SizeFn, rng: &mut Rng, cap: usize) -> Vec<V> {
    let rmin = 0.8 * sf.min();
    let rmax = 0.8 * sf.max();
    let mut grid = Grid::new(f.bb_min, f.bb_max, rmin.max(1e-3));
    let mut pts: Vec<V> = Vec::new();
    let area = f.area();
    let expected = (area / (0.75 * sf.min() * sf.min())) as usize + 10;
    let max_tries = (expected * 40).clamp(2000, 400_000);
    let mut fails = 0;
    let mut near = Vec::new();
    let w = sub(f.bb_max, f.bb_min);
    for _ in 0..max_tries {
        if pts.len() > cap {
            break;
        }
        let p = [f.bb_min[0] + rng.next() * w[0], f.bb_min[1] + rng.next() * w[1]];
        let dp = sf.at(p, f);
        if f.clearance(p) < 0.2 * dp {
            fails += 1;
            if fails > 4000 {
                break;
            }
            continue;
        }
        let rp = 0.8 * dp;
        grid.query(p, rp.max(rmax), &mut near);
        let ok = near.iter().all(|&j| {
            let q = pts[j];
            let rq = 0.8 * sf.at(q, f);
            dist(p, q) >= 0.5 * (rp + rq)
        });
        if ok {
            grid.insert(p, pts.len());
            pts.push(p);
            fails = 0;
        } else {
            fails += 1;
            if fails > 4000 {
                break;
            }
        }
    }
    pts
}

/// The cell of seed i: Voronoi region shrunk by web/2 towards each neighbour and kept
/// clear of the boundary loops by their margins. None when nothing printable is left.
fn cell_of(i: usize, pts: &[V], grid: &Grid, sf: &SizeFn, f: &Field, half_web: f64, near: &mut Vec<usize>) -> Option<Vec<V>> {
    let p = pts[i];
    let di = sf.at(p, f);
    let h = 1.6 * di.max(sf.min());
    let mut poly = vec![[p[0] - h, p[1] - h], [p[0] + h, p[1] - h], [p[0] + h, p[1] + h], [p[0] - h, p[1] + h]];
    grid.query(p, 2.0 * h * 1.5 + 2.0 * half_web, near);
    let mut cand: Vec<(f64, usize)> = near.iter().filter(|&&j| j != i).map(|&j| (dist(p, pts[j]), j)).collect();
    cand.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for (d, j) in cand {
        let rmax = poly.iter().map(|q| dist(*q, p)).fold(0.0, f64::max);
        if d > 2.0 * rmax + 2.0 * half_web {
            break;
        }
        if d < 1e-9 {
            continue;
        }
        let q = pts[j];
        let n = mul(sub(p, q), 1.0 / d); // points from neighbour to p
        let m = mul(add(p, q), 0.5);
        poly = clip_halfplane(&poly, n, dot(n, m) + half_web);
        if poly.len() < 3 {
            return None;
        }
    }
    // keep clear of the boundary: add constraints for the worst violations
    for _ in 0..48 {
        let mut worst: Option<(f64, V)> = None;
        let m = poly.len();
        for k in 0..m {
            let a = poly[k];
            let b = poly[(k + 1) % m];
            for s in 0..4 {
                let q = add(a, mul(sub(b, a), s as f64 / 4.0));
                let c = f.clearance(q);
                if c < -1e-6 && worst.map_or(true, |w| c < w.0) {
                    worst = Some((c, q));
                }
            }
        }
        match worst {
            None => return if poly.len() >= 3 { Some(poly) } else { None },
            Some((_, q)) => {
                let (n, c) = f.constraint_for(q, p)?;
                // never cut the seed itself away
                if dot(n, p) < c {
                    return None;
                }
                poly = clip_halfplane(&poly, n, c + 1e-6);
                if poly.len() < 3 {
                    return None;
                }
            }
        }
    }
    None
}

/// Density-weighted centroid (weight 1/d²) via a fan triangulation.
fn weighted_centroid(poly: &[V], sf: &SizeFn, f: &Field) -> V {
    let c0 = centroid(poly);
    let mut wsum = 0.0;
    let mut acc = [0.0, 0.0];
    let n = poly.len();
    for k in 0..n {
        let a = poly[k];
        let b = poly[(k + 1) % n];
        let area = 0.5 * cross(sub(a, c0), sub(b, c0)).abs();
        let g = mul(add(add(a, b), c0), 1.0 / 3.0);
        let d = sf.at(g, f);
        let w = area / (d * d);
        wsum += w;
        acc = add(acc, mul(g, w));
    }
    if wsum < 1e-18 {
        c0
    } else {
        mul(acc, 1.0 / wsum)
    }
}

pub struct Cell {
    pub poly: Vec<V>,
    pub area: f64,
    pub inradius: f64,
}

pub struct Pattern {
    pub cells: Vec<Cell>,
    pub seeds: usize,
    pub dropped_small: usize,
    pub cell_size: f64,
}

pub fn inradius_estimate(poly: &[V]) -> f64 {
    let c = centroid(poly);
    let n = poly.len();
    let mut r = f64::MAX;
    for k in 0..n {
        let a = poly[k];
        let b = poly[(k + 1) % n];
        let e = sub(b, a);
        let el = len(e);
        if el < 1e-12 {
            continue;
        }
        r = r.min(cross(e, sub(c, a)).abs() / el);
    }
    if r == f64::MAX {
        0.0
    } else {
        r
    }
}

pub fn generate(
    f: &Field,
    s: &Settings,
    max_cells: usize,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32, &str),
    warnings: &mut Vec<String>,
) -> Option<Pattern> {
    let mut sf = SizeFn::new(f, s);
    let mut rng;
    let mut pts;
    let mut tries = 0;
    loop {
        rng = Rng::new(s.seed);
        pts = seed_points(f, &sf, &mut rng, max_cells * 3);
        if pts.len() <= max_cells || tries >= 5 {
            break;
        }
        let k = (pts.len() as f64 / max_cells as f64).sqrt() * 1.04;
        sf.scale(k);
        tries += 1;
    }
    if tries > 0 {
        warnings.push(crate::trf!(
            "Zu viele Zellen für die Fläche: Zellgröße automatisch auf {:.1} mm vergrößert (Grenze {} Zellen, unter Erweitert änderbar).", "Too many cells for this face: cell size increased to {:.1} mm automatically (limit {} cells, can be changed under Advanced).",
            sf.base, max_cells
        ));
    }
    if pts.is_empty() {
        return None;
    }
    let gsz = (0.8 * sf.min()).max(1e-3);
    let mut near = Vec::new();
    for it in 0..s.relax {
        // (each of the two is a host call, and a run has only 256 of them)
        if it % 5 == 0 {
            if cancelled() {
                return None;
            }
            progress(0.2 + 0.2 * it as f32 / s.relax.max(1) as f32, crate::tr("Muster entspannen", "Relaxing pattern"));
        }
        let mut grid = Grid::new(f.bb_min, f.bb_max, gsz);
        for (k, p) in pts.iter().enumerate() {
            grid.insert(*p, k);
        }
        let mut next = pts.clone();
        for i in 0..pts.len() {
            if let Some(poly) = cell_of(i, &pts, &grid, &sf, f, 0.0, &mut near) {
                let c = weighted_centroid(&poly, &sf, f);
                if f.clearance(c) > 0.05 * sf.at(c, f) {
                    next[i] = c;
                }
            }
        }
        pts = next;
    }
    let mut grid = Grid::new(f.bb_min, f.bb_max, gsz);
    for (k, p) in pts.iter().enumerate() {
        grid.insert(*p, k);
    }
    let mut cells = Vec::new();
    let mut dropped_small = 0;
    for i in 0..pts.len() {
        if i % 20 == 0 && cancelled() {
            return None;
        }
        let Some(poly) = cell_of(i, &pts, &grid, &sf, f, 0.5 * s.web, &mut near) else {
            continue;
        };
        let poly = dedupe(poly, 1e-3);
        if poly.len() < 3 {
            continue;
        }
        let area = signed_area(&poly).abs();
        let r_in = inradius_estimate(&poly);
        let d = sf.at(pts[i], f);
        let perim: f64 = (0..poly.len()).map(|k| dist(poly[k], poly[(k + 1) % poly.len()])).sum();
        let compact = 4.0 * std::f64::consts::PI * area / (perim * perim).max(1e-12);
        if 2.0 * r_in < s.min_opening.max(0.3 * d) || area < 0.1 * d * d || compact < 0.6 {
            dropped_small += 1;
            continue;
        }
        cells.push(Cell { poly, area, inradius: r_in });
    }
    Some(Pattern { cells, seeds: pts.len(), dropped_small, cell_size: sf.base })
}

pub fn dedupe(poly: Vec<V>, tol: f64) -> Vec<V> {
    let mut out: Vec<V> = Vec::with_capacity(poly.len());
    for p in poly {
        if out.last().map_or(true, |q| dist(*q, p) > tol) {
            out.push(p);
        }
    }
    while out.len() > 2 && dist(out[0], *out.last().unwrap()) <= tol {
        out.pop();
    }
    out
}

/// Corners of the rounded convex cell, counter-clockwise: (tangent in, tangent out,
/// radius); radius 0 is a sharp corner at tangent in = tangent out.
pub fn corner_arcs(poly: &[V], roundness: f64, inradius: f64) -> Vec<(V, V, f64)> {
    let mut p = poly.to_vec();
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let r_target = roundness.clamp(0.0, 1.0) * inradius * 0.97;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = p[(i + n - 1) % n];
        let cur = p[i];
        let nxt = p[(i + 1) % n];
        let (l1, l2) = (dist(prev, cur), dist(nxt, cur));
        if r_target < 0.02 || l1 < 1e-9 || l2 < 1e-9 {
            out.push((cur, cur, 0.0));
            continue;
        }
        let u1 = mul(sub(prev, cur), 1.0 / l1);
        let u2 = mul(sub(nxt, cur), 1.0 / l2);
        let theta = dot(u1, u2).clamp(-1.0, 1.0).acos();
        let tan_half = (theta * 0.5).tan();
        if tan_half < 1e-6 || theta > std::f64::consts::PI - 1e-3 {
            out.push((cur, cur, 0.0));
            continue;
        }
        // leave a tiny straight piece between neighbouring arcs
        let r = r_target.min(tan_half * l1.min(l2) * 0.49);
        if r < 0.02 {
            out.push((cur, cur, 0.0));
            continue;
        }
        let t = r / tan_half;
        out.push((add(cur, mul(u1, t)), add(cur, mul(u2, t)), r));
    }
    out
}

/// Rounded outline of a convex cell (counter-clockwise). `corner_segs` segments per
/// corner arc; `edge_step` > 0 adds points along straight edges (for spline fitting).
#[allow(dead_code)]
pub fn rounded(poly: &[V], roundness: f64, inradius: f64, corner_segs: usize, edge_step: f64) -> Vec<V> {
    let mut p = poly.to_vec();
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let r_target = roundness.clamp(0.0, 1.0) * inradius * 0.97;
    if r_target < 1e-3 || corner_segs == 0 {
        return densify(&p, edge_step);
    }
    // corner data: tangent points and arc
    let mut corners: Vec<(V, V, V, f64)> = Vec::with_capacity(n); // (t_in, t_out, center, r)
    for i in 0..n {
        let prev = p[(i + n - 1) % n];
        let cur = p[i];
        let nxt = p[(i + 1) % n];
        let e1 = sub(prev, cur);
        let e2 = sub(nxt, cur);
        let l1 = len(e1);
        let l2 = len(e2);
        if l1 < 1e-9 || l2 < 1e-9 {
            corners.push((cur, cur, cur, 0.0));
            continue;
        }
        let u1 = mul(e1, 1.0 / l1);
        let u2 = mul(e2, 1.0 / l2);
        let cos_t = dot(u1, u2).clamp(-1.0, 1.0);
        let theta = cos_t.acos(); // interior angle
        let tan_half = (theta * 0.5).tan();
        if tan_half < 1e-6 || theta > std::f64::consts::PI - 1e-4 {
            corners.push((cur, cur, cur, 0.0));
            continue;
        }
        let r = r_target.min(tan_half * l1.min(l2) * 0.5);
        let t = r / tan_half;
        let tin = add(cur, mul(u1, t));
        let tout = add(cur, mul(u2, t));
        let bis = add(u1, u2);
        let bl = len(bis);
        let center = add(cur, mul(bis, (r / (theta * 0.5).sin()) / bl));
        corners.push((tin, tout, center, r));
    }
    let mut out = Vec::new();
    for i in 0..n {
        let (tin, tout, c, r) = corners[i];
        if r <= 1e-9 {
            out.push(p[i]);
        } else {
            let a0 = (tin[1] - c[1]).atan2(tin[0] - c[0]);
            let mut a1 = (tout[1] - c[1]).atan2(tout[0] - c[0]);
            while a1 < a0 {
                a1 += std::f64::consts::TAU;
            }
            while a1 - a0 > std::f64::consts::TAU {
                a1 -= std::f64::consts::TAU;
            }
            for k in 0..=corner_segs {
                let a = a0 + (a1 - a0) * k as f64 / corner_segs as f64;
                out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
            }
        }
        // straight run to the next corner
        if edge_step > 0.0 {
            let from = *out.last().unwrap();
            let to = corners[(i + 1) % n].0;
            let l = dist(from, to);
            let k = (l / edge_step).floor() as usize;
            for s in 1..k {
                out.push(add(from, mul(sub(to, from), s as f64 / k as f64)));
            }
        }
    }
    dedupe(out, 1e-3)
}

fn densify(p: &[V], step: f64) -> Vec<V> {
    if step <= 0.0 {
        return p.to_vec();
    }
    let n = p.len();
    let mut out = Vec::new();
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        let k = ((dist(a, b) / step).floor() as usize).max(1);
        for s in 0..k {
            out.push(add(a, mul(sub(b, a), s as f64 / k as f64)));
        }
    }
    out
}
