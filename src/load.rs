//! Reads mesh files (STL binary and text, OBJ) into welded triangles.

use std::collections::HashMap;

pub struct Mesh {
    pub verts: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

struct Weld {
    map: HashMap<[u32; 3], u32>,
    out: Mesh,
}

impl Weld {
    fn new() -> Self {
        Weld { map: HashMap::new(), out: Mesh { verts: Vec::new(), tris: Vec::new() } }
    }
    fn vertex(&mut self, p: [f32; 3]) -> u32 {
        // (adding 0.0 turns -0.0 into 0.0)
        let key = p.map(|c| (c + 0.0).to_bits());
        let verts = &mut self.out.verts;
        *self.map.entry(key).or_insert_with(|| {
            verts.push(p);
            verts.len() as u32 - 1
        })
    }
    fn triangle(&mut self, t: [u32; 3]) {
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            self.out.tris.push(t);
        }
    }
    fn done(self) -> Option<Mesh> {
        let ok = !self.out.tris.is_empty() && self.out.verts.iter().flatten().all(|c| c.is_finite());
        ok.then_some(self.out)
    }
}

/// None when the file holds no readable triangles.
pub fn read(name: &str, data: &[u8]) -> Option<Mesh> {
    if name.to_lowercase().ends_with(".obj") {
        return obj(data);
    }
    binary_stl(data).or_else(|| text_stl(data))
}

fn binary_stl(d: &[u8]) -> Option<Mesh> {
    let n = u32::from_le_bytes(d.get(80..84)?.try_into().ok()?) as usize;
    let body = d.get(84..84usize.checked_add(n.checked_mul(50)?)?)?;
    let mut w = Weld::new();
    for t in body.chunks_exact(50) {
        let f = |i: usize| f32::from_le_bytes([t[i], t[i + 1], t[i + 2], t[i + 3]]);
        let v = [12usize, 24, 36].map(|o| w.vertex([f(o), f(o + 4), f(o + 8)]));
        w.triangle(v);
    }
    w.done()
}

fn point<'a>(it: &mut impl Iterator<Item = &'a str>) -> Option<[f32; 3]> {
    Some([it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?])
}

fn text_stl(d: &[u8]) -> Option<Mesh> {
    let text = String::from_utf8_lossy(d);
    let mut w = Weld::new();
    let mut loop_: Vec<u32> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_ascii_whitespace();
        match it.next().unwrap_or("").to_ascii_lowercase().as_str() {
            "outer" => loop_.clear(),
            "vertex" => {
                let p = point(&mut it)?;
                loop_.push(w.vertex(p));
            }
            "endloop" if loop_.len() == 3 => w.triangle([loop_[0], loop_[1], loop_[2]]),
            _ => {}
        }
    }
    w.done()
}

fn obj(d: &[u8]) -> Option<Mesh> {
    let text = String::from_utf8_lossy(d);
    let mut w = Weld::new();
    let mut ids: Vec<u32> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_ascii_whitespace();
        match it.next() {
            Some("v") => {
                let p = point(&mut it)?;
                ids.push(w.vertex(p));
            }
            Some("f") => {
                let mut poly: Vec<u32> = Vec::new();
                for c in it {
                    // 1-based, or counted back from the last vertex when negative
                    let i: i64 = c.split('/').next()?.parse().ok()?;
                    let k = if i < 0 { ids.len() as i64 + i } else { i - 1 };
                    poly.push(*ids.get(usize::try_from(k).ok()?)?);
                }
                for k in 2..poly.len() {
                    w.triangle([poly[0], poly[k - 1], poly[k]]);
                }
            }
            _ => {}
        }
    }
    w.done()
}
