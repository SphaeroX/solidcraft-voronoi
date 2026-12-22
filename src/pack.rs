//! Hands a triangle mesh to the host as design texts, which needs no file and no permission.

fn push_num(out: &mut String, x: f32, dec: i64) {
    let v = (x as f64 * dec as f64).round() as i64;
    if v < 0 {
        out.push('-');
    }
    let v = v.abs();
    out.push_str(&(v / dec).to_string());
    let mut frac = v % dec;
    if frac != 0 {
        out.push('.');
        let mut d = dec / 10;
        while frac > 0 {
            out.push((b'0' + (frac / d) as u8) as char);
            frac %= d;
            d = (d / 10).max(1);
        }
    }
}

/// The mesh as several designs, each under the host's 1 MiB per command.
pub fn designs(name: &str, helper: &str, verts: &[[f32; 3]], tris: &[[u32; 3]]) -> Vec<String> {
    let mut map = vec![u32::MAX; verts.len()];
    let mut out = Vec::new();
    let mut todo: Vec<&[[u32; 3]]> = tris.chunks(26_000).rev().collect();
    while let Some(ch) = todo.pop() {
        let mut used: Vec<u32> = Vec::new();
        let mut lt: Vec<[u32; 3]> = Vec::with_capacity(ch.len());
        for t in ch {
            lt.push(t.map(|v| {
                if map[v as usize] == u32::MAX {
                    map[v as usize] = used.len() as u32;
                    used.push(v);
                }
                map[v as usize]
            }));
        }
        let lv: Vec<[f32; 3]> = used.iter().map(|&v| verts[v as usize]).collect();
        for &v in &used {
            map[v as usize] = u32::MAX;
        }
        let text = design(&format!("{name} {}", out.len() + 1), helper, &lv, &lt);
        // the text is quoted once more inside the command: leave room for that
        if text.len() > 960_000 && ch.len() > 100 {
            let (x, y) = ch.split_at(ch.len() / 2);
            todo.push(y);
            todo.push(x);
            continue;
        }
        out.push(text);
    }
    out
}

/// A design (as text) with the mesh as body `name`, for component.insert_design {document}.
/// The host links only designs with a solid body, so a tiny box ("helper") goes along.
fn design(name: &str, helper: &str, verts: &[[f32; 3]], tris: &[[u32; 3]]) -> String {
    let mut o = String::with_capacity(verts.len() * 24 + tris.len() * 60 + 2000);
    o.push_str("{\"format\":\"solidcraft/96\",\"name\":\"Voronoi\",\"units\":\"mm\",\"params\":[],\"features\":[");
    o.push_str(&format!("{{\"id\":3,\"name\":\"Mesh\",\"suppressed\":false,\"body_names\":[\"{name}\"],\"component\":1,\"made_component\":1,\"type\":\"mesh_import\",\"file\":\"voronoi.gltf\",\"meshes\":[{{\"name\":\"{name}\",\"positions\":["));
    for (i, v) in verts.iter().enumerate() {
        for k in 0..3 {
            if i + k > 0 {
                o.push(',');
            }
            push_num(&mut o, v[k], 100_000);
        }
    }
    o.push_str("],\"triangles\":[");
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            if i + k > 0 {
                o.push(',');
            }
            o.push_str(&t[k].to_string());
        }
    }
    o.push(']');
    let p = verts.first().copied().unwrap_or([0.0; 3]);
    o.push_str(&format!(
        "}}]}},{{\"id\":4,\"name\":\"Anchor\",\"suppressed\":false,\"body_names\":[\"{helper}\"],\"requested_body_names\":[\"{helper}\"],\"param_names\":[\"d1\",\"d2\",\"d3\"],\"type\":\"box\",\"corner\":[{:.3},{:.3},{:.3}],\"length\":\"0.01\",\"width\":\"0.01\",\"height\":\"0.01\",\"operation\":\"new_body\"}}],\"next_id\":5,\"components\":[{{\"id\":1,\"identification_color_index\":0,\"name\":\"Voronoi\",\"parent\":0}}],\"next_component_color_index\":1,\"occurrences\":[{{\"id\":2,\"component\":1,\"parent\":0,\"name\":\"Voronoi:1\",\"transform\":[[1.0,0.0,0.0,0.0],[0.0,1.0,0.0,0.0],[0.0,0.0,1.0,0.0],[0.0,0.0,0.0,1.0]],\"grounded\":true}}]}}",
        p[0], p[1], p[2]
    ));
    o
}
