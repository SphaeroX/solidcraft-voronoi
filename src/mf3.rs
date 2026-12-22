//! Minimal 3MF writer: one mesh object in a deflated zip package (smallest file the host reads).

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// Append a number with at most 3 decimals, trailing zeros removed.
fn push_num(out: &mut Vec<u8>, x: f32) {
    let mut v = (x as f64 * 1000.0).round() as i64;
    if v < 0 {
        out.push(b'-');
        v = -v;
    }
    let int = v / 1000;
    let mut frac = v % 1000;
    out.extend_from_slice(int.to_string().as_bytes());
    if frac != 0 {
        out.push(b'.');
        let mut digits = 3;
        while frac % 10 == 0 {
            frac /= 10;
            digits -= 1;
        }
        let s = format!("{:0width$}", frac, width = digits);
        out.extend_from_slice(s.as_bytes());
    }
}

fn model_xml(name: &str, verts: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<u8> {
    let mut o: Vec<u8> = Vec::with_capacity(verts.len() * 40 + tris.len() * 36 + 1024);
    o.extend_from_slice(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n<resources>\n<object id=\"1\" type=\"model\" name=\"");
    o.extend_from_slice(name.as_bytes());
    o.extend_from_slice(b"\">\n<mesh>\n<vertices>\n");
    for v in verts {
        o.extend_from_slice(b"<vertex x=\"");
        push_num(&mut o, v[0]);
        o.extend_from_slice(b"\" y=\"");
        push_num(&mut o, v[1]);
        o.extend_from_slice(b"\" z=\"");
        push_num(&mut o, v[2]);
        o.extend_from_slice(b"\"/>\n");
    }
    o.extend_from_slice(b"</vertices>\n<triangles>\n");
    for t in tris {
        o.extend_from_slice(b"<triangle v1=\"");
        o.extend_from_slice(t[0].to_string().as_bytes());
        o.extend_from_slice(b"\" v2=\"");
        o.extend_from_slice(t[1].to_string().as_bytes());
        o.extend_from_slice(b"\" v3=\"");
        o.extend_from_slice(t[2].to_string().as_bytes());
        o.extend_from_slice(b"\"/>\n");
    }
    o.extend_from_slice(b"</triangles>\n</mesh>\n</object>\n</resources>\n<build>\n<item objectid=\"1\"/>\n</build>\n</model>\n");
    o
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n";
const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";

fn u16le(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn u32le(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// The 3MF package bytes.
/// Order for better packing: each triangle starts at its smallest index, triangles sorted by it,
/// vertices numbered in the order the triangles first use them (the text repeats more, deflate likes that).
fn reorder(verts: &[[f32; 3]], tris: &[[u32; 3]]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let rot = |t: [u32; 3]| {
        let k = (0..3).min_by_key(|&k| t[k]).unwrap();
        [t[k], t[(k + 1) % 3], t[(k + 2) % 3]]
    };
    let mut t1: Vec<[u32; 3]> = tris.iter().map(|&t| rot(t)).collect();
    t1.sort_unstable();
    let mut map = vec![u32::MAX; verts.len()];
    let mut nv: Vec<[f32; 3]> = Vec::with_capacity(verts.len());
    for t in t1.iter_mut() {
        for i in t.iter_mut() {
            if map[*i as usize] == u32::MAX {
                map[*i as usize] = nv.len() as u32;
                nv.push(verts[*i as usize]);
            }
            *i = map[*i as usize];
        }
    }
    let mut t2: Vec<[u32; 3]> = t1.into_iter().map(rot).collect();
    t2.sort_unstable();
    (nv, t2)
}

pub fn write(name: &str, verts: &[[f32; 3]], tris: &[[u32; 3]], level: u8) -> Vec<u8> {
    let (verts, tris) = reorder(verts, tris);
    let model = model_xml(name, &verts, &tris);
    let files: [(&str, Vec<u8>); 3] = [
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes().to_vec()),
        ("_rels/.rels", RELS.as_bytes().to_vec()),
        ("3D/3dmodel.model", model),
    ];
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (fname, data) in files.iter() {
        let crc = crc32(data);
        let comp = miniz_oxide::deflate::compress_to_vec(data, level);
        let offset = out.len() as u32;
        u32le(&mut out, 0x0403_4b50);
        u16le(&mut out, 20);
        u16le(&mut out, 0);
        u16le(&mut out, 8);
        u16le(&mut out, 0);
        u16le(&mut out, 0x21); // 1980-01-01
        u32le(&mut out, crc);
        u32le(&mut out, comp.len() as u32);
        u32le(&mut out, data.len() as u32);
        u16le(&mut out, fname.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(fname.as_bytes());
        out.extend_from_slice(&comp);
        u32le(&mut central, 0x0201_4b50);
        u16le(&mut central, 20);
        u16le(&mut central, 20);
        u16le(&mut central, 0);
        u16le(&mut central, 8);
        u16le(&mut central, 0);
        u16le(&mut central, 0x21);
        u32le(&mut central, crc);
        u32le(&mut central, comp.len() as u32);
        u32le(&mut central, data.len() as u32);
        u16le(&mut central, fname.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend_from_slice(fname.as_bytes());
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, files.len() as u16);
    u16le(&mut out, files.len() as u16);
    u32le(&mut out, cd_len);
    u32le(&mut out, cd_off);
    u16le(&mut out, 0);
    out
}
