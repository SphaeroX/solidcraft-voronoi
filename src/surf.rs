//! Voronoi lattice on a closed (or open) triangle surface, for organic bodies and meshes.
//! Geodesic Voronoi cells (multi-source Dijkstra on the mesh graph), farthest-point seeding,
//! Lloyd relaxation, then the cell borders as a graph of struts, grouped into smooth chains
//! (one host sketch curve + one pipe per chain).

use crate::geom::Rng;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

pub type P3 = [f64; 3];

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
    if l < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        mul(a, 1.0 / l)
    }
}
fn lerp(a: P3, b: P3, t: f64) -> P3 {
    add(a, mul(sub(b, a), t))
}

fn circumradius(a: P3, b: P3, c: P3) -> f64 {
    let (ab, bc, ca) = (len(sub(a, b)), len(sub(b, c)), len(sub(c, a)));
    let area2 = len(cross(sub(b, a), sub(c, a)));
    if area2 < 1e-12 {
        return if dot(sub(b, a), sub(c, b)) < 0.0 { 0.0 } else { f64::INFINITY };
    }
    ab * bc * ca / (2.0 * area2)
}

fn polylen(p: &[P3]) -> f64 {
    p.windows(2).map(|w| len(sub(w[1], w[0]))).sum()
}

/// Points at even arc-length spacing (about `spacing`), ends kept.
fn resample(p: &[P3], spacing: f64) -> Vec<P3> {
    let total = polylen(p);
    if p.len() < 2 || total < 1e-9 {
        return p.to_vec();
    }
    let segs = ((total / spacing).round() as usize).max(1);
    let mut cum = vec![0.0];
    for k in 1..p.len() {
        cum.push(cum[k - 1] + len(sub(p[k], p[k - 1])));
    }
    let mut out = vec![p[0]];
    let mut j = 0;
    for s in 1..segs {
        let target = total * s as f64 / segs as f64;
        while j + 2 < cum.len() && cum[j + 1] < target {
            j += 1;
        }
        let span = (cum[j + 1] - cum[j]).max(1e-12);
        out.push(lerp(p[j], p[j + 1], ((target - cum[j]) / span).clamp(0.0, 1.0)));
    }
    out.push(p[p.len() - 1]);
    out
}

pub struct Surf {
    pub pos: Vec<P3>,
    pub tris: Vec<[usize; 3]>,
}

impl Surf {
    pub fn area(&self) -> f64 {
        self.tris
            .iter()
            .map(|t| {
                let (u, v) = (sub(self.pos[t[1]], self.pos[t[0]]), sub(self.pos[t[2]], self.pos[t[0]]));
                0.5 * len([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
            })
            .sum()
    }

    /// Split every edge longer than `maxlen` (repeatedly) until none is. If that needs more than `vlimit`
    /// vertices, the length grows until it fits. Returns the length reached.
    pub fn refine(&mut self, maxlen: f64, vlimit: usize) -> f64 {
        let mut maxlen = maxlen;
        for _ in 0..50 {
            let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
            let key = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
            // mark
            for t in &self.tris {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    if len(sub(self.pos[a], self.pos[b])) > maxlen {
                        let kk = key(a, b);
                        if !mid.contains_key(&kk) {
                            mid.insert(kk, usize::MAX);
                        }
                    }
                }
            }
            if mid.is_empty() {
                return maxlen;
            }
            if self.pos.len() + mid.len() > vlimit {
                maxlen *= 1.12;
                continue;
            }
            let mut keys: Vec<(usize, usize)> = mid.keys().cloned().collect();
            keys.sort();
            for kk in keys {
                let p = lerp(self.pos[kk.0], self.pos[kk.1], 0.5);
                self.pos.push(p);
                mid.insert(kk, self.pos.len() - 1);
            }
            let mut nt = Vec::with_capacity(self.tris.len() * 2);
            for t in &self.tris {
                let m: Vec<Option<usize>> = (0..3).map(|k| mid.get(&key(t[k], t[(k + 1) % 3])).cloned()).collect();
                let cnt = m.iter().filter(|x| x.is_some()).count();
                match cnt {
                    0 => nt.push(*t),
                    3 => {
                        let (a, b, c) = (t[0], t[1], t[2]);
                        let (ab, bc, ca) = (m[0].unwrap(), m[1].unwrap(), m[2].unwrap());
                        nt.push([a, ab, ca]);
                        nt.push([ab, b, bc]);
                        nt.push([ca, bc, c]);
                        nt.push([ab, bc, ca]);
                    }
                    1 => {
                        let k = (0..3).find(|&k| m[k].is_some()).unwrap();
                        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        let mm = m[k].unwrap();
                        nt.push([a, mm, c]);
                        nt.push([mm, b, c]);
                    }
                    _ => {
                        // two split edges: rotate so the unsplit edge is c-a
                        let k = (0..3).find(|&k| m[k].is_none()).unwrap();
                        // edge k (t[k]-t[k+1]) is unsplit; start at t[k+1]
                        let a = t[(k + 1) % 3];
                        let b = t[(k + 2) % 3];
                        let c = t[k];
                        let m1 = m[(k + 1) % 3].unwrap(); // a-b
                        let m2 = m[(k + 2) % 3].unwrap(); // b-c
                        nt.push([m1, b, m2]);
                        nt.push([a, m1, m2]);
                        nt.push([a, m2, c]);
                    }
                }
            }
            self.tris = nt;
        }
        maxlen
    }
}

pub(crate) struct Graph {
    pub nb: Vec<Vec<(usize, f64)>>,
    pub area: Vec<f64>,
    pub normal: Vec<P3>,
}

pub(crate) fn build_graph(s: &Surf) -> Graph {
    let n = s.pos.len();
    let mut nb: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut area = vec![0.0; n];
    let mut normal = vec![[0.0; 3]; n];
    for t in &s.tris {
        let c = cross(sub(s.pos[t[1]], s.pos[t[0]]), sub(s.pos[t[2]], s.pos[t[0]]));
        let a = 0.5 * len(c);
        for k in 0..3 {
            area[t[k]] += a / 3.0;
            normal[t[k]] = add(normal[t[k]], c);
            let (u, v) = (t[k], t[(k + 1) % 3]);
            let l = len(sub(s.pos[u], s.pos[v]));
            if !nb[u].iter().any(|x| x.0 == v) {
                nb[u].push((v, l));
            }
            if !nb[v].iter().any(|x| x.0 == u) {
                nb[v].push((u, l));
            }
        }
    }
    for nrm in normal.iter_mut() {
        *nrm = unit(*nrm);
    }
    Graph { nb, area, normal }
}

/// Relax distances from `sources` into dist/label (only where shorter).
pub(crate) fn dijkstra(g: &Graph, sources: &[(usize, usize)], dist: &mut [f64], label: &mut [usize]) {
    let mut h = BinaryHeap::new();
    for &(v, l) in sources {
        dist[v] = 0.0;
        label[v] = l;
        h.push(Reverse((0u64, v)));
    }
    while let Some(Reverse((db, v))) = h.pop() {
        let d = f64::from_bits(db);
        if d > dist[v] {
            continue;
        }
        for &(w, l) in &g.nb[v] {
            let nd = d + l;
            if nd < dist[w] {
                dist[w] = nd;
                label[w] = label[v];
                h.push(Reverse((nd.to_bits(), w)));
            }
        }
    }
}

pub struct LatticeOut {
    pub chains: Vec<Vec<P3>>,
    pub cells: usize,
    pub cell_size: f64,
    pub struts: usize,
    pub nodes: usize,
}

pub struct LatticeSettings {
    pub cell_size: f64,
    pub diameter: f64,
    pub relax: usize,
    pub seed: u64,
    pub max_cells: usize,
    pub max_chains: usize,
    /// how far the strut centre line sits below the surface (mm)
    pub inset: f64,
    pub smooth: bool,
}

/// Build the lattice. `warn` collects German notes for the user.
pub fn lattice(
    s: &Surf,
    st: &LatticeSettings,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32, &str),
    warn: &mut Vec<String>,
) -> Option<LatticeOut> {
    let g = build_graph(s);
    let nv = s.pos.len();
    let total_area: f64 = g.area.iter().sum();
    let mut d = st.cell_size;
    let mut n = ((total_area / (0.866 * d * d)).round() as usize).max(4);
    if n > st.max_cells {
        n = st.max_cells;
        let nd = (total_area / (0.866 * n as f64)).sqrt();
        warn.push(crate::trf!(
            "Zellgröße {:.1} mm ergäbe zu viele Zellen; verwendet wird {:.1} mm ({} Zellen).", "A cell size of {:.1} mm would give too many cells; {:.1} mm is used ({} cells).",
            d, nd, n
        ));
        d = nd;
    }
    for attempt in 0..5 {
        if cancel() {
            return None;
        }
        progress(0.1 + 0.05 * attempt as f32, crate::tr("Zellen verteilen", "Distributing cells"));
        let out = build(s, &g, nv, n, d, st, cancel, progress, warn)?;
        if out.chains.len() <= st.max_chains {
            return Some(out);
        }
        let shrink = (st.max_chains as f64 / out.chains.len() as f64) * 0.95;
        let nn = ((n as f64) * shrink).floor() as usize;
        let nd = (total_area / (0.866 * nn.max(4) as f64)).sqrt();
        warn.push(crate::trf!(
            "Zu viele Strebenzüge ({}); Zellgröße auf {:.1} mm vergrößert ({} Zellen).", "Too many strut runs ({}); cell size increased to {:.1} mm ({} cells).",
            out.chains.len(),
            nd,
            nn
        ));
        n = nn.max(4);
        d = nd;
    }
    None
}

/// Geodesic Voronoi partition: farthest-point seeds, Lloyd relaxation -> (seeds, distance to own seed, label).
#[allow(clippy::too_many_arguments)]
pub(crate) fn partition(
    s: &Surf,
    g: &Graph,
    nv: usize,
    n: usize,
    d: f64,
    relax: usize,
    seed: u64,
    size: Option<&[f64]>,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32, &str),
) -> Option<(Vec<usize>, Vec<f64>, Vec<usize>)> {
    // a cell-size field: distances are measured in units of the local size, so the seeds come out
    // evenly spaced in that measure and therefore denser where the cells are to be smaller
    let scaled;
    let g: &Graph = match size {
        Some(sz) => {
            scaled = Graph {
                nb: g.nb.iter().enumerate().map(|(u, l)| l.iter().map(|&(w, len)| (w, 2.0 * len / (sz[u] + sz[w]))).collect()).collect(),
                area: g.area.iter().enumerate().map(|(u, a)| a / (sz[u] * sz[u])).collect(),
                normal: Vec::new(),
            };
            &scaled
        }
        None => g,
    };
    let mut rng = Rng::new(seed.wrapping_add(7));
    // ---- farthest point seeding (with a little randomness) ----
    let mut dist = vec![f64::INFINITY; nv];
    let mut label = vec![usize::MAX; nv];
    let mut seeds: Vec<usize> = Vec::new();
    let first = ((rng.next() * nv as f64) as usize).min(nv - 1);
    seeds.push(first);
    dijkstra(g, &[(first, 0)], &mut dist, &mut label);
    while seeds.len() < n {
        let mx = dist.iter().cloned().filter(|x| x.is_finite()).fold(0.0, f64::max);
        let unreached = dist.iter().position(|x| !x.is_finite());
        let pick = if let Some(u) = unreached {
            u // a separate shell: give it a seed
        } else {
            if mx < 0.35 * d {
                break;
            }
            let start = ((rng.next() * nv as f64) as usize).min(nv - 1);
            let thr = mx * (0.88 + 0.08 * rng.next());
            let mut p = None;
            for k in 0..nv {
                let v = (start + k) % nv;
                if dist[v] >= thr {
                    p = Some(v);
                    break;
                }
            }
            p.unwrap_or(0)
        };
        let l = seeds.len();
        seeds.push(pick);
        dijkstra(g, &[(pick, l)], &mut dist, &mut label);
    }
    // ---- Lloyd relaxation ----
    for it in 0..relax {
        if cancel() {
            return None;
        }
        progress(0.2 + 0.3 * (it as f32 / relax.max(1) as f32), crate::tr("Zellen glätten", "Relaxing cells"));
        let k = seeds.len();
        let mut acc = vec![[0.0; 3]; k];
        let mut w = vec![0.0; k];
        for v in 0..nv {
            let l = label[v];
            if l < k {
                acc[l] = add(acc[l], mul(s.pos[v], g.area[v]));
                w[l] += g.area[v];
            }
        }
        let cent: Vec<P3> = (0..k).map(|i| if w[i] > 0.0 { mul(acc[i], 1.0 / w[i]) } else { s.pos[seeds[i]] }).collect();
        let mut best = vec![(f64::INFINITY, usize::MAX); k];
        for v in 0..nv {
            let l = label[v];
            if l < k {
                let dd = len(sub(s.pos[v], cent[l]));
                if dd < best[l].0 {
                    best[l] = (dd, v);
                }
            }
        }
        for i in 0..k {
            if best[i].1 != usize::MAX {
                seeds[i] = best[i].1;
            }
        }
        dist.iter_mut().for_each(|x| *x = f64::INFINITY);
        label.iter_mut().for_each(|x| *x = usize::MAX);
        let src: Vec<(usize, usize)> = seeds.iter().enumerate().map(|(i, &v)| (v, i)).collect();
        dijkstra(g, &src, &mut dist, &mut label);
    }
    if relax == 0 {
        dist.iter_mut().for_each(|x| *x = f64::INFINITY);
        label.iter_mut().for_each(|x| *x = usize::MAX);
        let src: Vec<(usize, usize)> = seeds.iter().enumerate().map(|(i, &v)| (v, i)).collect();
        dijkstra(g, &src, &mut dist, &mut label);
    }
    Some((seeds, dist, label))
}

#[allow(clippy::too_many_arguments)]
fn build(
    s: &Surf,
    g: &Graph,
    nv: usize,
    n: usize,
    d: f64,
    st: &LatticeSettings,
    cancel: &dyn Fn() -> bool,
    progress: &dyn Fn(f32, &str),
    _warn: &mut Vec<String>,
) -> Option<LatticeOut> {
    let (seeds, dist, label) = partition(s, g, nv, n, d, st.relax, st.seed, None, cancel, progress)?;
    let mut rng = Rng::new(st.seed.wrapping_add(11));
    progress(0.55, crate::tr("Stege bestimmen", "Finding webs"));

    // ---- border graph ----
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Key {
        E(usize, usize),
        T(usize),
    }
    let mut idx: HashMap<Key, usize> = HashMap::new();
    let mut ppos: Vec<P3> = Vec::new();
    let mut pnrm: Vec<P3> = Vec::new();
    let mut adj: Vec<Vec<usize>> = Vec::new();
    let mut node = |k: Key, p: P3, nrm: P3, ppos: &mut Vec<P3>, pnrm: &mut Vec<P3>, adj: &mut Vec<Vec<usize>>| -> usize {
        if let Some(&i) = idx.get(&k) {
            return i;
        }
        ppos.push(p);
        pnrm.push(nrm);
        adj.push(Vec::new());
        idx.insert(k, ppos.len() - 1);
        ppos.len() - 1
    };
    let edge_point = |u: usize, v: usize| -> (P3, P3) {
        let l = len(sub(s.pos[u], s.pos[v])).max(1e-9);
        let t = ((dist[v] - dist[u] + l) / (2.0 * l)).clamp(0.05, 0.95);
        (lerp(s.pos[u], s.pos[v], t), unit(lerp(g.normal[u], g.normal[v], t)))
    };
    let link = |a: usize, b: usize, adj: &mut Vec<Vec<usize>>| {
        if a != b && !adj[a].contains(&b) {
            adj[a].push(b);
            adj[b].push(a);
        }
    };
    for (ti, t) in s.tris.iter().enumerate() {
        let l = [label[t[0]], label[t[1]], label[t[2]]];
        if l[0] == l[1] && l[1] == l[2] {
            continue;
        }
        let mut ends = Vec::new();
        for k in 0..3 {
            let (u, v) = (t[k], t[(k + 1) % 3]);
            if label[u] != label[v] {
                let kk = if u < v { Key::E(u, v) } else { Key::E(v, u) };
                let (p, nr) = edge_point(u, v);
                ends.push(node(kk, p, nr, &mut ppos, &mut pnrm, &mut adj));
            }
        }
        if ends.len() == 2 {
            link(ends[0], ends[1], &mut adj);
        } else if ends.len() == 3 {
            let c = mul(add(add(ppos[ends[0]], ppos[ends[1]]), ppos[ends[2]]), 1.0 / 3.0);
            let nr = unit(add(add(pnrm[ends[0]], pnrm[ends[1]]), pnrm[ends[2]]));
            let ci = node(Key::T(ti), c, nr, &mut ppos, &mut pnrm, &mut adj);
            for &e in &ends {
                link(ci, e, &mut adj);
            }
        }
    }
    if cancel() {
        return None;
    }
    // ---- trace border polylines between junctions ----
    let np = ppos.len();
    let is_junction = |i: usize, adj: &Vec<Vec<usize>>| adj[i].len() != 2;
    let mut seen_step: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut polys: Vec<Vec<usize>> = Vec::new();
    for i in 0..np {
        if !is_junction(i, &adj) {
            continue;
        }
        for &nx in &adj[i] {
            if seen_step.contains(&(i, nx)) {
                continue;
            }
            let mut pl = vec![i];
            let (mut prev, mut cur) = (i, nx);
            seen_step.insert((i, nx));
            loop {
                pl.push(cur);
                if is_junction(cur, &adj) {
                    seen_step.insert((cur, prev));
                    break;
                }
                let next = if adj[cur][0] == prev { adj[cur][1] } else { adj[cur][0] };
                seen_step.insert((cur, next));
                seen_step.insert((cur, prev));
                prev = cur;
                cur = next;
                if pl.len() > np + 2 {
                    break;
                }
            }
            polys.push(pl);
        }
    }
    // closed loops without any junction (a cell surrounded by exactly one other)
    let mut on_poly = vec![false; np];
    for pl in &polys {
        for &q in pl {
            on_poly[q] = true;
        }
    }
    for i in 0..np {
        if on_poly[i] || adj[i].len() != 2 {
            continue;
        }
        let mut pl = vec![i];
        on_poly[i] = true;
        let (mut prev, mut cur) = (i, adj[i][0]);
        while cur != i && !on_poly[cur] {
            pl.push(cur);
            on_poly[cur] = true;
            let next = if adj[cur][0] == prev { adj[cur][1] } else { adj[cur][0] };
            prev = cur;
            cur = next;
        }
        if pl.len() >= 4 {
            // split into two open halves joined at both ends
            let h = pl.len() / 2;
            let mut a: Vec<usize> = pl[..=h].to_vec();
            let mut b: Vec<usize> = pl[h..].to_vec();
            b.push(pl[0]);
            a.dedup();
            b.dedup();
            polys.push(a);
            polys.push(b);
        }
    }

    // ---- junction graph, with short struts collapsed ----
    let mut jid: HashMap<usize, usize> = HashMap::new();
    let mut jpos: Vec<P3> = Vec::new();
    let mut jnrm: Vec<P3> = Vec::new();
    for pl in &polys {
        for &e in [pl[0], *pl.last().unwrap()].iter() {
            if !jid.contains_key(&e) {
                jid.insert(e, jpos.len());
                jpos.push(ppos[e]);
                jnrm.push(pnrm[e]);
            }
        }
    }
    let nj = jpos.len();
    let mut parent: Vec<usize> = (0..nj).collect();
    fn find(p: &mut Vec<usize>, x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut y = x;
        while p[y] != r {
            let nx = p[y];
            p[y] = r;
            y = nx;
        }
        r
    }
    let poly_len = |pl: &Vec<usize>| -> f64 { pl.windows(2).map(|w| len(sub(ppos[w[1]], ppos[w[0]]))).sum() };
    let short = 0.18 * d;
    for pl in &polys {
        if poly_len(pl) < short {
            let a = find(&mut parent, jid[&pl[0]]);
            let b = find(&mut parent, jid[pl.last().unwrap()]);
            if a != b {
                parent[a] = b;
            }
        }
    }
    let mut gsum: HashMap<usize, (P3, P3, f64)> = HashMap::new();
    for j in 0..nj {
        let r = find(&mut parent, j);
        let e = gsum.entry(r).or_insert(([0.0; 3], [0.0; 3], 0.0));
        e.0 = add(e.0, jpos[j]);
        e.1 = add(e.1, jnrm[j]);
        e.2 += 1.0;
    }
    let mut root_pos: HashMap<usize, (P3, P3)> = HashMap::new();
    for (r, (p, nr, c)) in gsum {
        root_pos.insert(r, (mul(p, 1.0 / c), unit(nr)));
    }

    struct Strut {
        a: usize,
        b: usize,
        pts: Vec<(P3, P3)>,
    }
    let mut struts: Vec<Strut> = Vec::new();
    let step = (0.3 * d).max(st.diameter);
    for pl in &polys {
        let ja = find(&mut parent, jid[&pl[0]]);
        let jb = find(&mut parent, jid[pl.last().unwrap()]);
        let l = poly_len(pl);
        if ja == jb && l < short * 2.0 {
            continue; // collapsed
        }
        // smooth interior
        let mut pts: Vec<(P3, P3)> = pl.iter().map(|&q| (ppos[q], pnrm[q])).collect();
        let last = pts.len() - 1;
        pts[0] = root_pos[&ja];
        pts[last] = root_pos[&jb];
        for _ in 0..4 {
            let old = pts.clone();
            for k in 1..last {
                pts[k].0 = mul(add(add(old[k - 1].0, old[k + 1].0), mul(old[k].0, 2.0)), 0.25);
                pts[k].1 = unit(add(add(old[k - 1].1, old[k + 1].1), old[k].1));
            }
        }
        // resample by arc length
        let mut cum = vec![0.0];
        for k in 1..pts.len() {
            let c = cum[k - 1] + len(sub(pts[k].0, pts[k - 1].0));
            cum.push(c);
        }
        let total = *cum.last().unwrap();
        let segs = ((total / step).round() as usize).clamp(1, 12);
        let mut out = vec![pts[0]];
        let mut j = 0;
        for sgi in 1..segs {
            let target = total * sgi as f64 / segs as f64;
            while j + 1 < cum.len() - 1 && cum[j + 1] < target {
                j += 1;
            }
            let span = (cum[j + 1] - cum[j]).max(1e-12);
            let t = ((target - cum[j]) / span).clamp(0.0, 1.0);
            out.push((lerp(pts[j].0, pts[j + 1].0, t), unit(lerp(pts[j].1, pts[j + 1].1, t))));
        }
        out.push(pts[last]);
        if ja == jb && out.len() < 3 {
            continue;
        }
        struts.push(Strut { a: ja, b: jb, pts: out });
    }
    if cancel() {
        return None;
    }
    progress(0.65, crate::tr("Strebenzüge bilden", "Building strut runs"));

    // ---- chains: walk through junctions, going as straight as possible ----
    let mut jadj: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, s2) in struts.iter().enumerate() {
        jadj.entry(s2.a).or_default().push(i);
        if s2.b != s2.a {
            jadj.entry(s2.b).or_default().push(i);
        }
    }
    let nodes = jadj.len();
    let mut used = vec![false; struts.len()];
    let free_deg = |j: usize, used: &Vec<bool>, jadj: &HashMap<usize, Vec<usize>>| -> usize {
        jadj.get(&j).map(|v| v.iter().filter(|&&e| !used[e]).count()).unwrap_or(0)
    };
    // oriented points of strut e leaving junction j
    let leaving = |e: usize, j: usize| -> Vec<(P3, P3)> {
        let s2 = &struts[e];
        if s2.a == j {
            s2.pts.clone()
        } else {
            let mut v = s2.pts.clone();
            v.reverse();
            v
        }
    };
    let other = |e: usize, j: usize| -> usize { if struts[e].a == j { struts[e].b } else { struts[e].a } };
    let mut order: Vec<usize> = jadj.keys().cloned().collect();
    order.sort();
    struct Chain {
        pts: Vec<(P3, P3)>,
        /// (point index, junction) for every junction the chain touches, ends included
        js: Vec<(usize, usize)>,
    }
    let mut raw: Vec<Chain> = Vec::new();
    loop {
        // start: a junction with an odd number of free struts, else any with free struts
        let mut start = None;
        for &j in &order {
            if free_deg(j, &used, &jadj) % 2 == 1 {
                start = Some(j);
                break;
            }
        }
        if start.is_none() {
            for &j in &order {
                if free_deg(j, &used, &jadj) > 0 {
                    start = Some(j);
                    break;
                }
            }
        }
        let Some(j0) = start else { break };
        let mut visited = vec![j0];
        let mut cur = j0;
        let mut pts: Vec<(P3, P3)> = Vec::new();
        let mut js: Vec<(usize, usize)> = vec![(0, j0)];
        let mut dir: Option<P3> = None;
        loop {
            let cands: Vec<usize> = jadj.get(&cur).map(|v| v.iter().cloned().filter(|&e| !used[e]).collect()).unwrap_or_default();
            let mut best: Option<(f64, usize)> = None;
            for e in cands {
                let o = other(e, cur);
                if o == cur && !pts.is_empty() {
                    continue;
                }
                if o != cur && visited.contains(&o) {
                    continue;
                }
                let lv = leaving(e, cur);
                let sd = unit(sub(lv[1].0, lv[0].0));
                let score = match dir {
                    None => 0.0,
                    Some(dv) => dot(dv, sd),
                };
                if dir.is_some() && score < 0.2 {
                    continue;
                }
                if best.map_or(true, |b| score > b.0) {
                    best = Some((score, e));
                }
            }
            let Some((_, e)) = best else { break };
            used[e] = true;
            let lv = leaving(e, cur);
            let o = other(e, cur);
            if pts.is_empty() {
                pts.extend(lv.iter().cloned());
            } else {
                pts.extend(lv.iter().skip(1).cloned());
            }
            js.push((pts.len() - 1, o));
            let nlast = lv.len() - 1;
            dir = Some(unit(sub(lv[nlast].0, lv[nlast - 1].0)));
            if o == cur {
                break;
            }
            visited.push(o);
            cur = o;
        }
        if pts.len() >= 2 {
            raw.push(Chain { pts, js });
        }
    }
    progress(0.72, crate::tr("Streben vorbereiten", "Preparing struts"));

    // ---- smooth each chain (ends fixed), inset below the surface ----
    let smooth_iter = if st.smooth { 4 } else { 2 };
    let mut sm: Vec<Vec<P3>> = Vec::new();
    for c in &raw {
        let mut p: Vec<P3> = c.pts.iter().map(|(q, nr)| sub(*q, mul(*nr, st.inset))).collect();
        if !st.smooth {
            // straight struts: points laid on the line between the nodes, corners rounded a little below
            for w in c.js.windows(2) {
                let (k0, k1) = (w[0].0, w[1].0);
                for k in k0 + 1..k1 {
                    p[k] = lerp(p[k0], p[k1], (k - k0) as f64 / (k1 - k0) as f64);
                }
            }
        }
        for _ in 0..smooth_iter {
            let old = p.clone();
            for k in 1..p.len().saturating_sub(1) {
                p[k] = mul(add(add(old[k - 1], old[k + 1]), mul(old[k], 2.0)), 0.25);
            }
        }
        sm.push(p);
    }
    // where a chain runs through a junction, that smoothed point is the joint for the others
    let mut joint: HashMap<usize, P3> = HashMap::new();
    for (ci, c) in raw.iter().enumerate() {
        let last = c.pts.len() - 1;
        for &(k, j) in &c.js {
            if k != 0 && k != last {
                joint.entry(j).or_insert(sm[ci][k]);
            }
        }
    }
    let ext = 0.3 * st.diameter;
    let rmin = 1.7 * st.diameter;
    let mut chains: Vec<Vec<P3>> = Vec::new();
    for (ci, c) in raw.iter().enumerate() {
        let mut p = sm[ci].clone();
        let last = p.len() - 1;
        let (j_a, j_b) = (c.js[0].1, c.js[c.js.len() - 1].1);
        let ea = jadj.get(&j_a).map_or(false, |v| v.len() >= 2);
        let eb = jadj.get(&j_b).map_or(false, |v| v.len() >= 2);
        // a strut ending in a tube of the same size: axes that meet make a singular (Steinmetz)
        // intersection the boolean cannot close, so the end sits a little off the other axis
        let skew = 0.2 * st.diameter;
        if let Some(q) = joint.get(&j_a) {
            let s = if rng.next() < 0.5 { -skew } else { skew };
            p[0] = add(*q, mul(c.pts[0].1, s));
        }
        if let Some(q) = joint.get(&j_b) {
            let s = if rng.next() < 0.5 { -skew } else { skew };
            p[last] = add(*q, mul(c.pts[last].1, s));
        }
        let mut q: Vec<P3> = p;
        q.dedup_by(|a, b| len(sub(*a, *b)) < 0.25 * st.diameter);
        if q.len() < 2 || polylen(&q) < 0.5 * st.diameter {
            continue;
        }
        // split where the bend is tighter than the pipe allows
        let mut pieces: Vec<(Vec<P3>, bool, bool)> = Vec::new();
        let mut startk = 0;
        let mut ext_a = ea;
        {
            for k in 1..q.len().saturating_sub(1) {
                if circumradius(q[k - 1], q[k], q[k + 1]) < rmin {
                    pieces.push((q[startk..=k].to_vec(), ext_a, true));
                    // the next piece starts a little off this one's end: no two caps in one place
                    let off = mul(c.pts[c.pts.len() / 2].1, 0.2 * st.diameter);
                    q[k] = add(q[k], off);
                    startk = k;
                    ext_a = true;
                }
            }
        }
        pieces.push((q[startk..].to_vec(), ext_a, eb));
        for (mut q, ea, eb) in pieces {
            if q.len() < 2 || polylen(&q) < 0.5 * st.diameter {
                continue;
            }
            // uneven stretch into the joint: no two pipe ends meet in exactly the same place
            if ea {
                let t = unit(sub(q[0], q[1]));
                q[0] = add(q[0], mul(t, ext * (0.7 + 0.8 * rng.next())));
            }
            let m = q.len() - 1;
            if eb {
                let t = unit(sub(q[m], q[m - 1]));
                q[m] = add(q[m], mul(t, ext * (0.7 + 0.8 * rng.next())));
            }
            chains.push(q);
        }
    }
    let _ = &resample;
    Some(LatticeOut { chains, cells: seeds.len(), cell_size: d, struts: struts.len(), nodes })
}
