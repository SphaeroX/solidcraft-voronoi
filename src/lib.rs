wit_bindgen::generate!({ world: "voronoi", path: "wit" });

mod geom;
mod art;
mod load;
mod pack;
mod skin;
mod surf;

use craft::plugin::types::{FieldFailure, PluginError};
use craft::plugin::{commands, control, files, folders, forms};
use exports::craft::plugin::entry::Guest;
use geom::*;
use serde_json::{json, Value};

type R<T> = Result<T, PluginError>;

/// Host calls of this run; the host stops a run at 256.
static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn count_call() {
    CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
fn calls_left() -> u32 {
    250u32.saturating_sub(CALLS.load(std::sync::atomic::Ordering::Relaxed))
}
fn ctl_progress(f: f32, m: &str) {
    count_call();
    control::progress(f, m);
}
fn ctl_cancelled() -> bool {
    control::cancelled()
}

fn host(cmd: &str, args: Value) -> R<Value> {
    count_call();
    let s = commands::run(cmd, &args.to_string())?;
    Ok(serde_json::from_str(&s).unwrap_or(Value::Null))
}

fn bad(field: &str, reason: impl Into<String>) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.into() })
}

fn num(p: &Value, k: &str, d: f64) -> f64 {
    p.get(k).and_then(|v| v.as_f64()).unwrap_or(d)
}
fn st<'a>(p: &'a Value, k: &str, d: &'a str) -> &'a str {
    p.get(k).and_then(|v| v.as_str()).unwrap_or(d)
}
fn flag(p: &Value, k: &str, d: bool) -> bool {
    p.get(k).and_then(|v| v.as_bool()).unwrap_or(d)
}

type V3 = [f64; 3];
fn v3(v: &Value) -> Option<V3> {
    if let Some(a) = v.as_array() {
        if a.len() == 3 {
            return Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?]);
        }
    }
    if v.is_object() {
        return Some([v.get("x")?.as_f64()?, v.get("y")?.as_f64()?, v.get("z")?.as_f64()?]);
    }
    None
}
fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm3(a: V3) -> V3 {
    let l = dot3(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// The language of the entry that runs: the "-de" entries speak German, the others English.
static GERMAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn german() -> bool {
    GERMAN.load(std::sync::atomic::Ordering::Relaxed)
}
pub(crate) fn tr(de: &'static str, en: &'static str) -> &'static str {
    if german() { de } else { en }
}
/// decimal commas: "1.6 mm" -> "1,6 mm"
pub(crate) fn commas(s: String) -> String {
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(|x| x.is_ascii_digit());
    (0..c.len()).map(|i| if c[i] == '.' && i > 0 && digit(i - 1) && digit(i + 1) { ',' } else { c[i] }).collect()
}
/// format! with a German and an English text
#[macro_export]
macro_rules! trf {
    ($de:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::german() { $crate::commas(format!($de $(, $a)*)) } else { format!($en $(, $a)*) }
    };
}

struct Pick {
    body: String,
    point: V3,
}

fn picks(p: &Value, field: &str) -> R<Vec<Pick>> {
    let mut out = Vec::new();
    let Some(arr) = p.get(field).and_then(|v| v.as_array()) else {
        return Ok(out);
    };
    for it in arr {
        let body = it
            .get("body")
            .and_then(|b| b.as_str())
            .ok_or_else(|| bad(field, crate::tr("Die Auswahl hat keinen Körper – bitte die Fläche neu anklicken.", "The selection has no body – please click the face again.")))?;
        let point = it
            .get("point")
            .and_then(v3)
            .ok_or_else(|| bad(field, crate::tr("Die Auswahl hat keinen Punkt – bitte die Fläche neu anklicken.", "The selection has no point – please click the face again.")))?;
        out.push(Pick { body: body.to_string(), point });
    }
    Ok(out)
}

/// A planar face to pattern.
struct Target {
    body: String,
    name: String,
    point: V3,
    normal: V3,
    /// material behind the clicked point before any cut
    thick: f64,
}

fn mesh_hint(e: &PluginError) -> bool {
    let s = format!("{:?}", e).to_lowercase();
    s.contains("mesh")
}

/// Which face the point is on, with its outward normal.
fn classify(body: &str, point: V3) -> R<(String, V3)> {
    let r = match host("inspect.classify_points", json!({"body": body, "points": [point]})) {
        Ok(r) => r,
        Err(e) if mesh_hint(&e) => {
            return Err(bad(
                "faces",
                crate::trf!("„{}“ ist ein Mesh-Körper. Bitte zuerst mit „Convert Mesh“ (Methode: Reconstruct) in einen Volumenkörper umwandeln und dann Voronoi anwenden – oder „Voronoi auf Körper“ verwenden, das Meshes direkt annimmt.", "“{}” is a mesh body. Please convert it to a solid first with “Convert Mesh” (method: Reconstruct), then apply Voronoi – or use “Voronoi on body”, which takes meshes directly.", body),
            ))
        }
        Err(e) => return Err(e),
    };
    let res = r.get("results").and_then(|v| v.get(0)).cloned().unwrap_or(Value::Null);
    let face = res.get("face").and_then(|v| v.as_str()).map(String::from);
    let normal = res.get("normal").and_then(v3);
    match (face, normal) {
        (Some(f), Some(n)) => Ok((f, norm3(n))),
        _ => Err(bad("faces", crate::tr("Der angeklickte Punkt liegt nicht auf einer Fläche – bitte neu anklicken.", "The clicked point is not on a face – please click again."))),
    }
}

fn faces_of(body: &str) -> R<Vec<Value>> {
    let r = host("model.faces", json!({ "body": body }))?;
    Ok(r.get("faces").and_then(|v| v.as_array()).cloned().or_else(|| r.as_array().cloned()).unwrap_or_default())
}

fn surface_type(faces: &[Value], name: &str) -> String {
    faces
        .iter()
        .find(|f| f.get("name").and_then(|v| v.as_str()) == Some(name))
        .and_then(|f| f.get("surface_type").and_then(|v| v.as_str()))
        .unwrap_or("unknown")
        .to_string()
}

fn type_name(t: &str) -> &str {
    match t {
        "cylinder" => crate::tr("zylindrisch", "cylindrical"),
        "cone" => crate::tr("kegelförmig", "conical"),
        "sphere" => crate::tr("kugelförmig", "spherical"),
        "torus" => crate::tr("eine Rundung (Torus)", "a rounding (torus)"),
        "spline" => crate::tr("eine Freiformfläche", "a freeform surface"),
        _ => crate::tr("nicht eben", "not planar"),
    }
}

/// Sketch frame on the face: x × y = outward normal.
fn frame(n: V3) -> (V3, V3) {
    let a = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let x = norm3(cross3(a, n));
    let y = cross3(n, x);
    (x, y)
}

fn p2(v: &Value) -> Option<V> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

/// Read the projected (construction) face outline back from the sketch as loops.
fn read_loops(warnings: &mut Vec<String>) -> R<Vec<Vec<V>>> {
    let ins = host("sketch.inspect", json!({}))?;
    let curves = ins.get("curves").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut pieces: Vec<Vec<V>> = Vec::new();
    let mut closed: Vec<Vec<V>> = Vec::new();
    let mut approx = false;
    for c in &curves {
        let ty = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match ty {
            "line" => {
                if let (Some(a), Some(b)) = (c.get("start_at").and_then(p2), c.get("end_at").and_then(p2)) {
                    pieces.push(vec![a, b]);
                }
            }
            "arc" => {
                let (Some(ctr), Some(a), Some(b)) =
                    (c.get("center_at").and_then(p2), c.get("start_at").and_then(p2), c.get("end_at").and_then(p2))
                else {
                    continue;
                };
                let r = c.get("radius").and_then(|v| v.as_f64()).unwrap_or(dist(a, ctr));
                let a0 = (a[1] - ctr[1]).atan2(a[0] - ctr[0]);
                let mut a1 = (b[1] - ctr[1]).atan2(b[0] - ctr[0]);
                let cw = c.get("clockwise").and_then(|v| v.as_bool()).unwrap_or(false);
                if cw {
                    while a1 > a0 {
                        a1 -= std::f64::consts::TAU;
                    }
                } else {
                    while a1 < a0 {
                        a1 += std::f64::consts::TAU;
                    }
                }
                let steps = arc_steps(r, (a1 - a0).abs());
                let mut pts = vec![a];
                for k in 1..steps {
                    let t = a0 + (a1 - a0) * k as f64 / steps as f64;
                    pts.push([ctr[0] + r * t.cos(), ctr[1] + r * t.sin()]);
                }
                pts.push(b);
                pieces.push(pts);
            }
            "circle" => {
                let (Some(ctr), Some(r)) = (c.get("center_at").and_then(p2), c.get("radius").and_then(|v| v.as_f64())) else {
                    continue;
                };
                let steps = arc_steps(r, std::f64::consts::TAU).max(12);
                closed.push((0..steps).map(|k| {
                    let t = std::f64::consts::TAU * k as f64 / steps as f64;
                    [ctr[0] + r * t.cos(), ctr[1] + r * t.sin()]
                }).collect());
            }
            _ => {
                // ellipse, spline, …: use sample points when given, else the chord
                let samples: Option<Vec<V>> = c
                    .get("points_at")
                    .or_else(|| c.get("samples"))
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(p2).collect());
                if let Some(s) = samples.filter(|s| s.len() >= 2) {
                    pieces.push(s);
                } else if let (Some(a), Some(b)) = (c.get("start_at").and_then(p2), c.get("end_at").and_then(p2)) {
                    pieces.push(vec![a, b]);
                    approx = true;
                }
            }
        }
    }
    if approx {
        warnings.push(crate::tr("Die Fläche hat Freiform-Kanten; der Rand wurde vereinfacht (Rahmen ggf. etwas größer wählen).", "The face has freeform edges; its outline was simplified (use a slightly wider frame if needed).").into());
    }
    // chain open pieces into loops
    let tol = 1e-3;
    while let Some(mut chain) = pieces.pop() {
        loop {
            let end = *chain.last().unwrap();
            if chain.len() > 2 && dist(end, chain[0]) < tol {
                chain.pop();
                break;
            }
            let mut found = None;
            for (k, pc) in pieces.iter().enumerate() {
                if dist(pc[0], end) < tol {
                    found = Some((k, false));
                    break;
                }
                if dist(*pc.last().unwrap(), end) < tol {
                    found = Some((k, true));
                    break;
                }
            }
            match found {
                Some((k, rev)) => {
                    let mut pc = pieces.swap_remove(k);
                    if rev {
                        pc.reverse();
                    }
                    chain.extend_from_slice(&pc[1..]);
                }
                None => break, // open chain: ignore below if not closed
            }
        }
        if chain.len() >= 3 {
            closed.push(chain);
        }
    }
    Ok(closed)
}

fn arc_steps(r: f64, sweep: f64) -> usize {
    // chord error <= 0.02 mm, at most 10° per step
    let max_ang = if r > 0.02 { 2.0 * (1.0 - 0.02 / r).clamp(-1.0, 1.0).acos() } else { 1.0 };
    let max_ang = max_ang.min(10f64.to_radians()).max(1e-3);
    ((sweep / max_ang).ceil() as usize).clamp(2, 720)
}

struct Style {
    web: f64,
    relax: u32,
    roundness: f64,
    min_opening: f64,
}

fn style(p: &Value, preset: &str, d: f64) -> Style {
    match preset {
        "pebble" => Style { web: (0.20 * d).max(2.0), relax: 4, roundness: 0.9, min_opening: 2.0 },
        "light" => Style { web: (0.10 * d).max(1.2), relax: 6, roundness: 0.2, min_opening: 2.0 },
        "fine" => Style { web: 1.2, relax: 3, roundness: 0.3, min_opening: 1.5 },
        "crystal" => Style { web: (0.13 * d).max(1.6), relax: 1, roundness: 0.0, min_opening: 2.0 },
        "coarse" => Style { web: (0.15 * d).max(3.0), relax: 10, roundness: 0.1, min_opening: 3.0 },
        "custom" => Style {
            web: num(p, "web", 2.0),
            relax: num(p, "relax", 3.0).max(0.0) as u32,
            roundness: num(p, "roundness", 0.35),
            min_opening: num(p, "min_opening", 2.0),
        },
        _ => Style { web: (0.15 * d).max(1.6), relax: 2, roundness: 0.55, min_opening: 2.0 },
    }
}

/// Is this run the dialog's live preview?
fn is_preview() -> bool {
    host("plugin.preview", json!({}))
        .ok()
        .and_then(|v| v.as_bool().or_else(|| v.get("preview").and_then(|b| b.as_bool())))
        .unwrap_or(false)
}

fn voronoi_face(p: &Value) -> R<Value> {
    let preview = is_preview();
    let mut warnings: Vec<String> = Vec::new();

    // ---- settings
    let preset = st(p, "preset", "organic");
    let face_picks = picks(p, "faces")?;
    if face_picks.is_empty() {
        return Err(bad("faces", crate::tr("Bitte mindestens eine ebene Fläche anklicken.", "Please click at least one planar face.")));
    }
    // how fine the pattern is follows the size of the clicked face, unless a cell size is given
    let default = if p.get("cell_size").is_some() { "custom" } else { "medium" };
    let count = match st(p, "fineness", default) {
        "coarse" => Some(20.0),
        "medium" => Some(50.0),
        "fine" => Some(110.0),
        _ => None,
    };
    let cell = match count {
        Some(n) => {
            let (name, _) = classify(&face_picks[0].body, face_picks[0].point)?;
            let area = faces_of(&face_picks[0].body)?
                .iter()
                .find(|f| f.get("name").and_then(|v| v.as_str()) == Some(name.as_str()))
                .and_then(|f| f.get("area").and_then(|v| v.as_f64()))
                .unwrap_or(0.0);
            // below 5 mm hardly any opening is left between printable webs
            if area > 0.0 { ((area / (0.866 * n)).sqrt() * 10.0).round() / 10.0 } else { 12.0 }.clamp(5.0, 60.0)
        }
        None => num(p, "cell_size", 12.0),
    };
    if !(cell > 0.5) {
        return Err(bad("cell_size", crate::tr("Zellgröße muss größer als 0,5 mm sein.", "The cell size must be larger than 0.5 mm.")));
    }
    let sty = style(p, preset, cell);
    let gradient = match st(p, "gradient", "none") {
        "linear" => Gradient::Linear,
        "radial" => Gradient::Radial,
        "edge" => Gradient::Edge,
        _ => Gradient::None,
    };
    let settings = Settings {
        cell,
        web: sty.web,
        relax: sty.relax.min(20),
        roundness: sty.roundness,
        min_opening: sty.min_opening,
        gradient,
        gradient_factor: num(p, "gradient_factor", 2.0),
        gradient_angle_deg: num(p, "gradient_angle", 0.0),
        gradient_invert: flag(p, "gradient_invert", false),
        seed: num(p, "seed", 1.0).max(0.0) as u64,
    };
    let margin = num(p, "margin", 3.0).max(0.0);
    let protect = flag(p, "protect_holes", true);
    let hole_margin = num(p, "hole_margin", 3.0).max(0.0);
    let mode = st(p, "mode", "through");
    let depth = num(p, "depth", 1.2);
    let max_cells = (num(p, "max_cells", 200.0) as usize).clamp(10, 220);
    let preview_mode = st(p, "preview_mode", "auto");
    let preview_cut_cap = 160usize;

    if settings.web < 1.2 {
        warnings.push(crate::trf!("Stegbreite {:.1} mm ist für FDM-Druck sehr dünn (empfohlen ≥ 1,2 mm).", "A web width of {:.1} mm is very thin for FDM printing (1.2 mm or more recommended).", settings.web));
    }
    if settings.web > 0.45 * cell {
        warnings.push(crate::tr("Stegbreite ist im Verhältnis zur Zellgröße groß – es bleiben nur kleine Öffnungen.", "The web width is large compared to the cell size – only small openings remain.").into());
    }
    if (mode == "pocket" || mode == "raised") && depth <= 0.0 {
        return Err(bad("depth", crate::tr("Tiefe/Höhe muss größer als 0 sein.", "Depth/height must be greater than 0.")));
    }

    // ---- targets
    let scope = st(p, "scope", "selected");
    let mut targets: Vec<Target> = Vec::new();
    let mut skipped = 0usize;
    let mut twins = 0usize;
    if scope == "all_planar" {
        let body = face_picks[0].body.clone();
        let excl: Vec<String> = picks(p, "exclude_faces")?
            .iter()
            .filter_map(|e| classify(&e.body, e.point).ok().map(|x| x.0))
            .collect();
        let min_area = num(p, "min_face_area", 400.0);
        // the largest faces first: a run cannot do any number of them
        let mut faces = faces_of(&body)?;
        let ar = |f: &Value| f.get("area").and_then(|v| v.as_f64()).unwrap_or(0.0);
        faces.sort_by(|a, b| ar(b).partial_cmp(&ar(a)).unwrap());
        let mut late = 0;
        for f in faces {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if f.get("surface_type").and_then(|v| v.as_str()) != Some("plane") || excl.contains(&name) {
                continue;
            }
            let area = f.get("area").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if area < min_area {
                skipped += 1;
                continue;
            }
            if calls_left() < 170 {
                late += 1;
                continue;
            }
            let Some(pt) = f.get("point").and_then(v3) else { continue };
            let (fname, n) = classify(&body, pt)?;
            // a through cut from the other side of the same wall already opens this face
            let mut thick = 0.0;
            if mode == "through" {
                if let Some(th) = probe_thickness(&body, &[pt], n) {
                    thick = th;
                    // the probe steps get coarser with depth
                    let tol = if th < 16.0 { 0.3 } else if th < 150.0 { 2.1 } else { 15.1 };
                    let back = [pt[0] - n[0] * th, pt[1] - n[1] * th, pt[2] - n[2] * th];
                    let twin = targets.iter().any(|o| {
                        dot3(o.normal, n) < -0.999
                            && (dot3(o.normal, back) - dot3(o.normal, o.point)).abs() <= tol
                    });
                    if twin {
                        twins += 1;
                        continue;
                    }
                }
            }
            targets.push(Target { body: body.clone(), name: fname, point: pt, normal: n, thick });
        }
        if late > 0 {
            warnings.push(crate::trf!("{} weitere Fläche(n) nicht bearbeitet: Das sind zu viele für einen Lauf. Die größten kamen zuerst; bitte den Rest danach einzeln anklicken.", "{} more face(s) not processed: too many for one run. The largest came first; please click the rest one by one afterwards.", late));
        }
        if twins > 0 {
            warnings.push(crate::trf!(
                "{} Fläche(n) ausgelassen: Rückseite einer Wand, die schon von der anderen Seite durchbrochen wird.", "{} face(s) left out: the back of a wall that is already cut through from the other side.",
                twins
            ));
        }
        if skipped > 0 {
            warnings.push(crate::trf!("{} kleine Fläche(n) übersprungen (kleiner als {:.0} mm²).", "{} small face(s) skipped (smaller than {:.0} mm²).", skipped, min_area));
        }
        if targets.is_empty() {
            return Err(bad("faces", crate::tr("Keine passende ebene Fläche an diesem Körper gefunden.", "No suitable planar face found on this body.")));
        }
    } else {
        for pk in &face_picks {
            let (name, n) = classify(&pk.body, pk.point)?;
            let faces = faces_of(&pk.body)?;
            let t = surface_type(&faces, &name);
            if t != "plane" && t != "unknown" {
                return Err(bad(
                    "faces",
                    crate::trf!("Die gewählte Fläche ist {}. Dieser Befehl funktioniert nur auf ebenen Flächen – für gekrümmte Formen „Voronoi auf Körper“ verwenden.", "The selected face is {}. This command works on planar faces only – for curved shapes use “Voronoi on body”.", type_name(&t)),
                ));
            }
            if !targets.iter().any(|x| x.body == pk.body && x.name == name) {
                let thick = if mode == "through" { probe_thickness(&pk.body, &[pk.point], n).unwrap_or(0.0) } else { 0.0 };
                targets.push(Target { body: pk.body.clone(), name, point: pk.point, normal: n, thick });
            }
        }
    }

    // tunnels crossing inside a thick body are more than the CAD kernel can do, and a failed cut ends the
    // whole run: keep one direction there (thin walls are cut from all sides)
    if mode == "through" {
        let all = std::mem::take(&mut targets);
        let n0 = all.len();
        for a in all {
            let cross = a.thick > 12.0
                && targets.iter().any(|b| b.thick > 12.0 && a.body == b.body && dot3(a.normal, b.normal).abs() < 0.99);
            if !cross {
                targets.push(a);
            }
        }
        if targets.len() < n0 {
            warnings.push(crate::trf!(
                "{} Fläche(n) ausgelassen: In einem dicken Körper würden sich die Durchbrüche kreuzen, das kann SolidCraft nicht schneiden. Von allen Seiten geht es mit „Vertiefung“ – oder luftig mit „Voronoi auf Körper“.", "{} face(s) left out: in a thick body the openings would cross each other, which SolidCraft cannot cut. All sides work with “Recess” – or use “Voronoi on body” for an airy lattice.",
                n0 - targets.len()
            ));
        }
    }

    // ---- per face
    let nt = targets.len();
    // (every cell is one command and a run has 256: a coarser pattern where they do not suffice)
    let mut reports = Vec::new();
    let mut lines_only_note = false;
    for (ti, t) in targets.iter().enumerate() {
        if calls_left() < 24 {
            warnings.push(crate::trf!("{} Fläche(n) nicht bearbeitet: Das sind zu viele für einen Lauf. Die größten kamen zuerst; bitte den Rest danach einzeln anklicken.", "{} face(s) not processed: too many for one run. The largest came first; please click the rest one by one afterwards.", nt - ti));
            break;
        }
        let base = ti as f32 / nt as f32;
        let span = 1.0 / nt as f32;
        let prog = |f: f32, m: &str| ctl_progress(base + span * f, m);
        if ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        prog(0.02, crate::tr("Fläche lesen", "Reading face"));
        let (x, y) = frame(t.normal);
        let sk = host("sketch.create", json!({"plane": {"x_dir": x, "y_dir": y, "origin": t.point}}))?;
        let sketch_id = sk.get("sketch").cloned().unwrap_or(Value::Null);
        host(
            "sketch.project",
            json!({"refs": [{"face": t.point, "body": t.body}], "construction": true, "projection_link": false}),
        )?;
        let raw = read_loops(&mut warnings)?;
        if raw.is_empty() {
            host("sketch.finish", json!({}))?;
            warnings.push(crate::trf!("Fläche {}: Rand konnte nicht gelesen werden, übersprungen.", "Face {}: the outline could not be read, skipped.", ti + 1));
            continue;
        }
        // outer = largest loop
        let mut idx: Vec<usize> = (0..raw.len()).collect();
        idx.sort_by(|a, b| signed_area(&raw[*b]).abs().partial_cmp(&signed_area(&raw[*a]).abs()).unwrap());
        let mut loops = Vec::new();
        for (k, &i) in idx.iter().enumerate() {
            let hole = k > 0;
            let m = if hole { if protect { hole_margin } else { 0.0 } } else { margin };
            loops.push(Loop { pts: raw[i].clone(), margin: m.max(1e-3), hole });
        }
        let field = Field::new(loops);
        prog(0.15, crate::tr("Muster berechnen", "Computing pattern"));
        let rest = (nt - ti) as u32;
        let budget = (calls_left().saturating_sub(24 * rest) / rest) as usize;
        let max_cells = max_cells.min(budget.max(10));
        let cancel = || ctl_cancelled();
        let pr = |f: f32, m: &str| prog(f, m);
        let Some(pat) = generate(&field, &settings, max_cells, &cancel, &pr, &mut warnings) else {
            if ctl_cancelled() {
                return Err(PluginError::Cancelled);
            }
            host("sketch.finish", json!({}))?;
            warnings.push(crate::trf!("Fläche {}: zu klein für Zellgröße und Rahmen – übersprungen.", "Face {}: too small for this cell size and frame – skipped.", ti + 1));
            continue;
        };
        if pat.cells.is_empty() {
            host("sketch.finish", json!({}))?;
            warnings.push(crate::trf!(
                "Fläche {}: keine Zelle passt hinein – Zellgröße, Rahmen oder Stegbreite verkleinern.", "Face {}: no cell fits – reduce the cell size, frame or web width.",
                ti + 1
            ));
            continue;
        }
        if pat.dropped_small * 5 > pat.seeds {
            warnings.push(crate::trf!(
                "Fläche {}: {} kleine Zellen bleiben geschlossen (Kleinste Öffnung) – Zellgröße erhöhen oder Stegbreite verringern.", "Face {}: {} small cells stay closed (smallest opening) – increase the cell size or reduce the web width.",
                ti + 1,
                pat.dropped_small
            ));
        }

        // ---- draw
        let cut = !(preview && (preview_mode == "lines" || (preview_mode == "auto" && pat.cells.len() > preview_cut_cap)));
        if !cut && preview {
            lines_only_note = true;
        }
        let nc = pat.cells.len();
        if ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        prog(0.5, &crate::trf!("{} Zellen zeichnen", "Drawing {} cells", nc));
        draw_cells(&pat.cells, settings.roundness)?;
        host("sketch.finish", json!({}))?;
        let open_pct = 100.0 * pat.cells.iter().map(|c| c.area).sum::<f64>() / field.area().max(1e-9);
        let fname = format!("Voronoi {}", ti + 1);
        if !cut {
            // the app's preview shows bodies, not sketch lines
            let r = host("surface.patch", json!({"sketch": sketch_id, "body_name": crate::tr("Muster", "Pattern")}))?;
            if let Some(b) = r.get("created_bodies").filter(|b| b.is_array()) {
                host("appearance.assign", json!({"bodies": b, "color": "#2b2e33"}))?;
            }
        }
        if cut {
            prog(0.88, crate::tr("Schneiden", "Cutting"));
            match mode {
                "pocket" => {
                    host("solid.extrude", json!({"operation": "cut", "distance": depth, "direction": "negative", "targets": [t.body], "name": fname}))?;
                }
                "raised" => {
                    host("solid.extrude", json!({"operation": "join", "distance": depth, "direction": "positive", "targets": [t.body], "name": fname}))?;
                }
                _ => {
                    // measure the material under the cells and cut exactly through it
                    let world = |c: &V| {
                        [
                            t.point[0] + x[0] * c[0] + y[0] * c[1],
                            t.point[1] + x[1] * c[0] + y[1] * c[1],
                            t.point[2] + x[2] * c[0] + y[2] * c[1],
                        ]
                    };
                    let samples: Vec<V3> = probe_cells(&pat.cells).iter().map(world).collect();
                    // (earlier cuts may already have opened the body here: the thickness measured before them counts too)
                    let mut depth = probe_thickness(&t.body, &samples, t.normal).map(|x| x.max(t.thick));
                    // are all cells through? (thicker spots behind the face: bosses, ribs)
                    let all: Vec<V3> = pat.cells.iter().take(256).map(|c| world(&centroid(&c.poly))).collect();
                    for round in 0..3 {
                        let Some(th) = depth else { break };
                        let blind = still_inside(&t.body, &all, t.normal, th + 0.1);
                        if blind.is_empty() {
                            break;
                        }
                        if round == 2 {
                            warnings.push(crate::trf!("Fläche {}: {} Zelle(n) bleiben hinten geschlossen, das Material ist dort dicker.", "Face {}: {} cell(s) stay closed at the back, the material is thicker there.", ti + 1, blind.len()));
                            break;
                        }
                        let step = blind.len().div_ceil(4);
                        let some: Vec<V3> = blind.iter().step_by(step).cloned().collect();
                        depth = probe_thickness(&t.body, &some, t.normal).map(|x| x.max(th)).or(Some(th));
                    }
                    match depth {
                        Some(th) => {
                            host("solid.extrude", json!({"operation": "cut", "distance": th, "direction": "negative", "targets": [t.body], "name": fname}))?;
                        }
                        None => {
                            host("solid.extrude", json!({"operation": "cut", "through_all": true, "direction": "negative", "targets": [t.body], "name": fname}))?;
                            warnings.push(crate::trf!(
                                "Fläche {}: Materialdicke nicht messbar – es wurde durch den ganzen Körper geschnitten.", "Face {}: material thickness could not be measured – cut through the whole body.",
                                ti + 1
                            ));
                        }
                    }
                }
            }
        }
        reports.push(json!({
            "face": ti + 1,
            "body": t.body,
            "cells": nc,
            "cell_size_mm": (pat.cell_size * 10.0).round() / 10.0,
            "web_mm": settings.web,
            "open_area_percent": (open_pct * 10.0).round() / 10.0,
        }));
    }
    ctl_progress(1.0, crate::tr("Fertig", "Done"));
    if lines_only_note {
        warnings.push(crate::trf!(
            "Vorschau zeigt die Öffnungen nur als dunkle Flächen; mit „Muster erstellen“ wird geschnitten.", "The preview only shows the openings as dark areas; “Create pattern” cuts them."
        ));
    }
    let total: u64 = reports.iter().filter_map(|r| r["cells"].as_u64()).sum();
    let summary = crate::trf!("Voronoi: {} Zellen auf {} Fläche(n).", "Voronoi: {} cells on {} face(s).", total, reports.len());
    Ok(json!({
        "ok": true,
        "note": summary,
        "faces": reports,
        "warning": if warnings.is_empty() { Value::Null } else { Value::String(warnings.join(" ")) },
        "warnings": warnings,
    }))
}

/// One closed curve per cell. None of these commands needs a permission, and a smooth cell gets a single
/// seamless wall instead of a dozen facets, which also cuts twice as fast.
fn draw_cells(cells: &[Cell], roundness: f64) -> R<()> {
    let r4 = |v: V| json!([(v[0] * 10000.0).round() / 10000.0, (v[1] * 10000.0).round() / 10000.0]);
    for (i, c) in cells.iter().enumerate() {
        if i % 16 == 15 && ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        let cs = corner_arcs(&c.poly, roundness, c.inradius);
        if cs.len() < 3 {
            continue;
        }
        if cs.iter().all(|k| k.2 <= 0.0) {
            let pts: Vec<Value> = cs.iter().map(|k| r4(k.0)).collect();
            host("sketch.line", json!({"points": pts, "closed": true, "connect": false}))?;
            continue;
        }
        // control points of a closed cubic: all inside the cell, so the webs keep at least their width
        let mut pts: Vec<Value> = Vec::with_capacity(cs.len() * 3);
        let poly = {
            let mut p = c.poly.clone();
            if signed_area(&p) < 0.0 {
                p.reverse();
            }
            p
        };
        for (k, &(a, b, r)) in cs.iter().enumerate() {
            if r <= 0.0 {
                pts.push(r4(a));
                continue;
            }
            // the curve passes the corner at (a + 4q + b) / 6: put it on the arc's middle
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let half = dist(a, b) / 2.0;
            let sag = r - (r * r - half * half).max(0.0).sqrt();
            let dir = sub(poly[k], m);
            let l = dist(poly[k], m).max(1e-9);
            pts.push(r4(a));
            pts.push(r4(add(m, mul(dir, (1.5 * sag / l).min(1.0)))));
            pts.push(r4(b));
        }
        host("sketch.spline.control_point", json!({"points": pts, "periodic": true}))?;
    }
    Ok(())
}

/// Up to four cell centroids spread over the pattern, in sketch coordinates.
fn probe_cells(cells: &[Cell]) -> Vec<V> {
    let n = cells.len();
    let mut idx = vec![0, n / 3, (2 * n) / 3, n.saturating_sub(1)];
    idx.dedup();
    idx.into_iter().filter(|&i| i < n).map(|i| centroid(&cells[i].poly)).collect()
}

/// The points that are still in material `depth` below the face.
fn still_inside(body: &str, pts: &[V3], n: V3, depth: f64) -> Vec<V3> {
    let q: Vec<V3> = pts.iter().map(|s| std::array::from_fn(|k| s[k] - n[k] * depth)).collect();
    let Ok(r) = host("inspect.classify_points", json!({"body": body, "points": q})) else { return Vec::new() };
    let Some(res) = r.get("results").and_then(|v| v.as_array()) else { return Vec::new() };
    pts.iter().zip(res).filter(|(_, c)| c.get("class").and_then(|v| v.as_str()) == Some("inside")).map(|(p, _)| *p).collect()
}

/// Largest material thickness below the face at the sample points (along −normal),
/// rounded up to the probe step. None when it could not be measured.
fn probe_thickness(body: &str, samples: &[V3], n: V3) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    let mut found: Vec<Option<f64>> = vec![None; samples.len()];
    for (start, step) in [(0.05, 0.25), (16.0, 2.0), (150.0, 15.0)] {
        let open: Vec<usize> = (0..samples.len()).filter(|&i| found[i].is_none()).collect();
        if open.is_empty() {
            break;
        }
        let per = (256 / open.len()).min(64);
        let mut pts = Vec::new();
        for &si in &open {
            let s = samples[si];
            for k in 0..per {
                let dd = start + step * k as f64;
                pts.push([s[0] - n[0] * dd, s[1] - n[1] * dd, s[2] - n[2] * dd]);
            }
        }
        let r = host("inspect.classify_points", json!({"body": body, "points": pts})).ok()?;
        let res = r.get("results")?.as_array()?;
        for (oi, &si) in open.iter().enumerate() {
            for k in 0..per {
                let cls = res.get(oi * per + k).and_then(|v| v.get("class")).and_then(|v| v.as_str()).unwrap_or("");
                if cls == "outside" {
                    found[si] = Some(start + step * k as f64);
                    break;
                }
            }
        }
    }
    if found.iter().all(|f| f.is_some()) {
        Some(found.iter().map(|f| f.unwrap()).fold(0.1, f64::max))
    } else {
        None
    }
}

/// The body to work on: a face pick on it, or its name.
fn body_param(p: &Value) -> R<String> {
    if let Some(s) = p.get("body").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return Ok(s.to_string());
        }
    }
    // a body picked in the browser or handed over by “Load mesh” comes without a point
    if let Some(n) = p.get("body").and_then(|v| v.get(0)).filter(|k| k.get("body").is_none()).and_then(|k| k.get("name")).and_then(|v| v.as_str()) {
        return Ok(n.to_string());
    }
    let ps = picks(p, "body")?;
    ps.into_iter()
        .next()
        .map(|k| k.body)
        .ok_or_else(|| bad("body", crate::tr("Bitte einen Körper oder ein Mesh anklicken.", "Please click a body or a mesh.")))
}

fn parse_mesh(r: &Value) -> Option<surf::Surf> {
    let pos: Vec<[f64; 3]> = r.get("positions")?.as_array()?.iter().filter_map(v3).collect();
    let tris: Vec<[usize; 3]> = r
        .get("triangles")?
        .as_array()?
        .iter()
        .filter_map(|t| {
            let a = t.as_array()?;
            if a.len() != 3 {
                return None;
            }
            Some([a[0].as_u64()? as usize, a[1].as_u64()? as usize, a[2].as_u64()? as usize])
        })
        .filter(|t| t.iter().all(|&i| i < usize::MAX))
        .collect();
    if pos.len() < 4 || tris.is_empty() || tris.iter().any(|t| t.iter().any(|&i| i >= pos.len())) {
        return None;
    }
    Some(surf::Surf { pos, tris })
}

/// Largest mesh the host hands over in one piece, and the largest it can reduce within the run's 30 s.
const MESH_MAX: u64 = 16_384;
const REDUCE_MAX: u64 = 220_000;

/// Read the body's surface in world coordinates. A mesh too big for model.mesh is reduced to a helper
/// copy first; that takes seconds, so the reduced surface is kept in the folder for the next runs.
fn read_surface(body: &str, preview: bool, warnings: &mut Vec<String>) -> R<(surf::Surf, bool)> {
    // ask for the size first: a refused command would end the whole run
    let m = host("inspect.measure", json!({"bodies": [body]}))?;
    let info = m.get("bodies").and_then(|v| v.get(0)).cloned().unwrap_or(Value::Null);
    let count = |k: &str| info.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let is_mesh = info.get("face_types").and_then(|v| v.get("mesh")).is_some();
    let lo = info.get("bbox").and_then(|b| b.get("min")).and_then(v3);
    let hi = info.get("bbox").and_then(|b| b.get("max")).and_then(v3);
    let curved: u64 = match info.get("face_types").and_then(|v| v.as_object()) {
        Some(o) if !is_mesh => o.iter().filter(|(k, _)| k.as_str() != "plane").filter_map(|(_, v)| v.as_u64()).sum(),
        _ => 0,
    };
    let unreadable = || bad("body", crate::tr("Die Oberfläche des Körpers ließ sich nicht lesen.", "The surface of this body could not be read."));
    let mut s = if is_mesh && (count("faces") > MESH_MAX || count("vertices") > 8192) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for k in ["faces", "vertices", "area_mm2", "volume_mm3", "bbox", "center_of_mass"] {
            fnv(&mut h, info.get(k).map(|v| v.to_string()).unwrap_or_default().as_bytes());
        }
        let cache = format!("Voronoi-helper-{:016x}.bin", h);
        warnings.push(crate::trf!(
            "Das Mesh ist sehr fein ({} Dreiecke); gerechnet wird mit einer vereinfachten Kopie (16000 Dreiecke). Das Original bleibt unverändert.", "The mesh is very fine ({} triangles); a simplified copy (16000 triangles) is used for the calculation. The original stays unchanged.",
            count("faces")
        ));
        match if preview { None } else { files::read_file("meshes", &cache).ok().and_then(|b| unpack_surface(&b)) } {
            Some(s) => s,
            None => {
                if count("faces") > REDUCE_MAX {
                    return Err(bad("body", crate::trf!(
                        "Dieses Mesh hat {} Dreiecke – zu viele zum Vereinfachen in einem Lauf. Bitte zuerst im Mesh-Bereich mit „Reduce“ auf höchstens 200000 Dreiecke (am besten 16000) verkleinern und dann die kleinere Kopie anklicken.", "This mesh has {} triangles – too many to simplify in one run. Please reduce it to at most 200000 triangles (ideally 16000) with “Reduce” in the Mesh tab first, then click the smaller copy.",
                        count("faces")
                    )));
                }
                ctl_progress(0.03, crate::tr("Feines Mesh vereinfachen (nur beim ersten Mal)", "Simplifying fine mesh (first time only)"));
                let red = host("mesh.reduce", json!({"body": body, "triangle_count": 16000, "name": crate::tr("Voronoi Hilfsnetz", "Voronoi helper mesh")}))?;
                let helper = red
                    .get("created_bodies")
                    .and_then(|v| v.get(0))
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .ok_or_else(|| bad("body", crate::tr("Das verkleinerte Hilfsnetz wurde nicht gefunden.", "The reduced helper mesh was not found.")))?;
                let got = red.get("achieved_triangles").and_then(|v| v.as_u64()).unwrap_or(0);
                if got > MESH_MAX {
                    return Err(bad("body", crate::tr("Das Mesh ließ sich nicht genug vereinfachen (oft sind Löcher oder sehr viele Einzelteile der Grund). Bitte zuerst reparieren.", "The mesh could not be simplified enough (often because of holes or very many separate parts). Please repair it first.")));
                }
                let r = host("model.mesh", json!({"body": helper}))?;
                if let Some(f) = red.get("feature") {
                    host("timeline.delete", json!({"feature": f}))?;
                }
                let mut s = parse_mesh(&r).ok_or_else(unreadable)?;
                if let (Some(a), Some(b)) = (lo, hi) {
                    to_world(&mut s, r.get("component"), a, b)?;
                }
                if !preview {
                    let _ = files::write_file("meshes", &cache, &pack_surface(&s));
                }
                s
            }
        }
    } else {
        // solids: the chord error follows the size of the part, the skin is smoothed afterwards anyway
        let diag = match (lo, hi) {
            (Some(a), Some(b)) => ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt(),
            _ => 0.0,
        };
        let tol = if is_mesh { 0.05 } else { (diag / 1500.0).max(0.05) * if count("faces") > 400 { 3.0 } else { 1.0 } };
        // many curved faces need coarser facets: the host refuses more than 16384 triangles
        let tol = match curved {
            0..=60 => tol,
            61..=300 => tol.max(0.4),
            301..=1200 => tol.max(1.0),
            _ if is_mesh => tol,
            _ => return Err(bad("body", crate::trf!("Dieser Körper hat {} gekrümmte Flächen – zu viele zum direkten Einlesen. Bitte zuerst in ein Mesh umwandeln und das Mesh anklicken.", "This body has {} curved faces – too many to read directly. Please convert it to a mesh first and click the mesh.", curved))),
        };
        let r = host("model.mesh", json!({"body": body, "tolerance": tol}))?;
        let mut s = parse_mesh(&r).ok_or_else(unreadable)?;
        if let (Some(a), Some(b)) = (lo, hi) {
            to_world(&mut s, r.get("component"), a, b)?;
        }
        s
    };
    // model.mesh speaks the component's own coordinates; the picked points and the result are in the world
    if let (Some(a), Some(b)) = (lo, hi) {
        if !place(&mut s, a, b) {
            warnings.push(crate::tr("Der Körper liegt in einer gedrehten Komponente; das Ergebnis erscheint in deren eigener Lage und muss eventuell ausgerichtet werden.", "The body is in a rotated component; the result appears in the component's own position and may need to be aligned.").into());
        }
    }
    Ok((s, !is_mesh))
}

/// Component coordinates -> world, with the real position of the component. With several copies of the
/// component, the one whose box matches the body's box is taken.
fn to_world(s: &mut surf::Surf, component: Option<&Value>, lo: V3, hi: V3) -> R<()> {
    let id = component.and_then(|v| v.as_u64()).unwrap_or(0);
    if id == 0 {
        return Ok(());
    }
    let list = host("component.list", json!({}))?;
    let empty = Vec::new();
    let comps = list.get("components").and_then(|v| v.as_array()).unwrap_or(&empty);
    type M = [[f64; 4]; 4]; // columns
    fn worlds(comps: &[Value], id: u64, depth: usize, out: &mut Vec<M>) {
        if id == 0 || depth > 12 {
            out.push(std::array::from_fn(|c| std::array::from_fn(|r| if r == c { 1.0 } else { 0.0 })));
            return;
        }
        let Some(c) = comps.iter().find(|c| c.get("id").and_then(|v| v.as_u64()) == Some(id)) else { return };
        for o in c.get("occurrences").and_then(|v| v.as_array()).into_iter().flatten() {
            let t: Option<Vec<Vec<f64>>> = o.get("transform").and_then(|v| serde_json::from_value(v.clone()).ok());
            let Some(t) = t.filter(|t| t.len() == 4 && t.iter().all(|c| c.len() == 4)) else { continue };
            let mut up = Vec::new();
            worlds(comps, o.get("parent").and_then(|v| v.as_u64()).unwrap_or(0), depth + 1, &mut up);
            for p in up {
                out.push(std::array::from_fn(|c| std::array::from_fn(|r| (0..4).map(|k| p[k][r] * t[c][k]).sum())));
            }
        }
    }
    let mut ms = Vec::new();
    worlds(comps, id, 0, &mut ms);
    let app = |m: &M, p: V3| -> V3 { std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]) };
    let mut best: Option<(f64, M)> = None;
    for m in ms {
        let (mut a, mut b) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &s.pos {
            let q = app(&m, *p);
            for k in 0..3 {
                a[k] = a[k].min(q[k]);
                b[k] = b[k].max(q[k]);
            }
        }
        let e = (0..3).map(|k| (a[k] - lo[k]).abs().max((b[k] - hi[k]).abs())).fold(0.0, f64::max);
        if best.map_or(true, |x| e < x.0) {
            best = Some((e, m));
        }
    }
    let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    if let Some((e, m)) = best {
        if e < 0.02 * size + 0.05 {
            s.pos.iter_mut().for_each(|p| *p = app(&m, *p));
        }
    }
    Ok(())
}

/// Moves the surface onto the body's box in the world (a shift, or a quarter turn about X as for glTF files).
fn place(s: &mut surf::Surf, lo: V3, hi: V3) -> bool {
    let range = |s: &surf::Surf| {
        let mut a = [f64::INFINITY; 3];
        let mut b = [f64::NEG_INFINITY; 3];
        for p in &s.pos {
            for k in 0..3 {
                a[k] = a[k].min(p[k]);
                b[k] = b[k].max(p[k]);
            }
        }
        (a, b)
    };
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let tol = 0.02 * size.iter().cloned().fold(0.0, f64::max) + 0.05;
    let fits = |a: V3, b: V3| (0..3).all(|k| (b[k] - a[k] - size[k]).abs() < tol);
    let (mut a, mut b) = range(s);
    if !fits(a, b) {
        for p in s.pos.iter_mut() {
            *p = [p[0], -p[2], p[1]];
        }
        (a, b) = range(s);
        if !fits(a, b) {
            for p in s.pos.iter_mut() {
                *p = [p[0], p[2], -p[1]];
            }
            return false;
        }
    }
    let shift: V3 = std::array::from_fn(|k| 0.5 * (lo[k] + hi[k] - a[k] - b[k]));
    // less than the reduction itself can move the box: leave the coordinates exactly as they are
    if shift.iter().any(|x| x.abs() > 0.25 * tol) {
        for p in s.pos.iter_mut() {
            for k in 0..3 {
                p[k] += shift[k];
            }
        }
    }
    true
}

fn pack_surface(s: &surf::Surf) -> Vec<u8> {
    let mut o = (s.pos.len() as u32).to_le_bytes().to_vec();
    for p in &s.pos {
        p.iter().for_each(|x| o.extend_from_slice(&(*x as f32).to_le_bytes()));
    }
    for t in &s.tris {
        t.iter().for_each(|x| o.extend_from_slice(&(*x as u32).to_le_bytes()));
    }
    o
}

fn unpack_surface(b: &[u8]) -> Option<surf::Surf> {
    let w: Vec<[u8; 4]> = b.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    let n = u32::from_le_bytes(*w.first()?) as usize;
    let (p, t) = (w.get(1..1 + 3 * n)?, w.get(1 + 3 * n..)?);
    let pos: Vec<V3> = p.chunks_exact(3).map(|c| std::array::from_fn(|k| f32::from_le_bytes(c[k]) as f64)).collect();
    let tris: Vec<[usize; 3]> = t.chunks_exact(3).map(|c| std::array::from_fn(|k| u32::from_le_bytes(c[k]) as usize)).collect();
    if tris.is_empty() || t.len() % 3 != 0 || tris.iter().flatten().any(|&v| v >= n) { None } else { Some(surf::Surf { pos, tris }) }
}

/// The folder approved for the meshes ("meshes"), as the host's grants name it.
fn mesh_folder() -> R<String> {
    let g = host("plugin.grants", json!({}))?;
    let grants = g.get("grants").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for gr in grants {
        if gr.get("id").and_then(|v| v.as_str()) != Some("voronoi") {
            continue;
        }
        for f in gr.get("folders").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            if f.get("name").and_then(|v| v.as_str()) == Some("meshes") && f.get("write").and_then(|v| v.as_bool()) != Some(false) {
                if let Some(p) = f.get("folder").and_then(|v| v.as_str()) {
                    return Ok(p.trim_end_matches(['/', '\\']).to_string());
                }
            }
        }
    }
    Err(PluginError::PermissionDenied(
        crate::tr("Für die organische Ausführung braucht das Plugin einen Ordner für die erzeugten Netze. Bitte das Plugin neu installieren und den Ordner „meshes“ freigeben – oder unter „Erweitert“ die Ausführung „Rohrstreben“ wählen.", "The organic type needs a folder for the generated meshes. Please reinstall the plugin and allow the folder “meshes” – or choose the type “Tube struts” under Advanced.").into(),
    ))
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
}

/// Preview of openings: each becomes a flat patch just above the surface. (The app's preview shows bodies, not
/// sketches, and grants no permission: a mesh cannot be brought in.)
/// The loops run clockwise seen from outside. `surface` tells how far the body bulges out of the loop's plane.
fn draw_patches(outlines: &[Vec<V3>], surface: &[V3], color: &str) -> R<usize> {
    let mut order: Vec<&Vec<V3>> = outlines.iter().filter(|l| l.len() >= 3).collect();
    order.sort_by_key(|lp| std::cmp::Reverse(lp.len()));
    let budget = calls_left().saturating_sub(16) as usize;
    let mut flat: Vec<Vec<V3>> = Vec::new();
    for lp in order.into_iter().take(budget) {
        let n = lp.len() as f64;
        let mut c = [0.0; 3];
        let mut nn = [0.0; 3];
        for (i, a) in lp.iter().enumerate() {
            let b = lp[(i + 1) % lp.len()];
            let x = cross3(b, *a);
            for k in 0..3 {
                c[k] += a[k] / n;
                nn[k] += x[k];
            }
        }
        if dot3(nn, nn) < 1e-6 {
            continue;
        }
        let nn = norm3(nn);
        let rel = |q: &V3| [q[0] - c[0], q[1] - c[1], q[2] - c[2]];
        let radius = lp.iter().map(|q| dot3(rel(q), rel(q)).sqrt()).fold(0.0, f64::max);
        let mut lift = lp.iter().map(|q| dot3(rel(q), nn)).fold(0.0, f64::max);
        for q in surface {
            let d = rel(q);
            let h = dot3(d, nn);
            if h > lift && h < 0.5 * radius && dot3(d, d) - h * h < 0.7 * radius * radius {
                lift = h;
            }
        }
        // (each at its own height: patches of one plane must not touch)
        let lift = lift.min(0.35 * radius) + 0.02 * radius + 0.05 + 0.001 * flat.len() as f64;
        let u = norm3(cross3(nn, if nn[2].abs() < 0.8 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }));
        let w = cross3(nn, u);
        let step = (lp.len() / 30).max(1);
        let mut pts: Vec<V> = Vec::new();
        for q in lp.iter().step_by(step) {
            let q = [dot3(rel(q), u), dot3(rel(q), w)];
            if pts.last().is_none_or(|b| (b[0] - q[0]).hypot(b[1] - q[1]) > 0.02 * radius) {
                pts.push(q);
            }
        }
        while pts.len() > 3 && (pts[0][0] - pts[pts.len() - 1][0]).hypot(pts[0][1] - pts[pts.len() - 1][1]) < 0.02 * radius {
            pts.pop();
        }
        if crosses_itself(&pts) {
            pts = hull(pts);
        }
        if pts.len() < 3 {
            continue;
        }
        flat.push(pts.iter().map(|q| [0, 1, 2].map(|k| c[k] + u[k] * q[0] + w[k] * q[1] + nn[k] * lift)).collect());
    }
    // the host takes at most 128 loops per command
    for (k, part) in flat.chunks(100).enumerate() {
        let sk = host("sketch.create3d", json!({"name": crate::trf!("Voronoi Vorschau {}", "Voronoi preview {}", k + 1)}))?;
        let sk = sk.get("sketch").cloned().unwrap_or(Value::Null);
        for (i, lp) in part.iter().enumerate() {
            if i % 16 == 15 && ctl_cancelled() {
                return Err(PluginError::Cancelled);
            }
            let mut pts = lp.clone();
            pts.push(lp[0]);
            host("sketch.line3d", json!({ "points": pts }))?;
        }
        host("sketch.finish", json!({}))?;
        let r = host("surface.patch", json!({"sketch": sk, "profiles_3d": (0..part.len()).collect::<Vec<_>>(), "body_name": crate::tr("Muster", "Pattern")}))?;
        if let Some(b) = r.get("created_bodies").filter(|b| b.is_array()) {
            host("appearance.assign", json!({"bodies": b, "color": color}))?;
        }
    }
    Ok(flat.len())
}

fn turn(a: V, b: V, c: V) -> f64 {
    cross(sub(b, a), sub(c, a))
}

fn crosses_itself(p: &[V]) -> bool {
    let n = p.len();
    (0..n).any(|i| {
        let (a, b) = (p[i], p[(i + 1) % n]);
        (i + 2..n).any(|j| {
            let (c, d) = (p[j], p[(j + 1) % n]);
            (j + 1) % n != i && turn(a, b, c) * turn(a, b, d) <= 0.0 && turn(c, d, a) * turn(c, d, b) <= 0.0
        })
    })
}

fn hull(mut p: Vec<V>) -> Vec<V> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let half = |it: &mut dyn Iterator<Item = &V>| {
        let mut h: Vec<V> = Vec::new();
        for &q in it {
            while h.len() > 1 && turn(h[h.len() - 2], h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut h = half(&mut p.iter());
    h.extend(half(&mut p.iter().rev()));
    h
}

/// Edge lines off (they make a fine mesh look dirty) and the chosen surface finish.
fn finish_look(b: &Value, p: &Value) -> R<()> {
    if !b.is_string() {
        return Ok(());
    }
    host("body.edge_lines", json!({"body": b, "show": false}))?;
    let (color, metal, rough) = match st(p, "finish", "white") {
        "none" => return Ok(()),
        "black" => ("#26282b", 0.0, 0.5),
        "gold" => ("#d8a847", 1.0, 0.28),
        "bronze" => ("#9a6a3c", 1.0, 0.38),
        "silver" => ("#c9ccd1", 1.0, 0.25),
        "terracotta" => ("#b9603f", 0.0, 0.75),
        "sage" => ("#8fa58c", 0.0, 0.6),
        _ => ("#ece8df", 0.0, 0.55),
    };
    host(
        "appearance.assign",
        json!({"bodies": [b], "color": color, "pbr": {"metallic": metal, "roughness": rough, "dielectric_ior": 1.5}}),
    )?;
    Ok(())
}

fn voronoi_skin(p: &Value, preview: bool, body: String) -> R<Value> {
    let mut warnings: Vec<String> = Vec::new();
    // The app runs a dialog's live preview without any of the plugin's permissions, and a refused command ends
    // the run: a preview must not touch files. For the real run ask for the folder first: when the approval
    // is missing, that message tells the user what to do.
    if !preview {
        count_call();
        let _ = files::read_file("meshes", "permission.txt");
    }
    ctl_progress(0.02, crate::tr("Oberfläche lesen", "Reading surface"));
    let (s, solid) = read_surface(&body, preview, &mut warnings)?;
    // how fine the pattern is follows the size of the body, unless a cell size is given
    let default = if p.get("cell_size").is_some() { "custom" } else { "medium" };
    let count = match st(p, "fineness", default) {
        "coarse" => Some(60.0),
        "medium" => Some(120.0),
        "fine" => Some(220.0),
        _ => None,
    };
    let cell = match count {
        Some(n) => ((s.area() / (0.866 * n)).sqrt() * 10.0).round() / 10.0,
        None => num(p, "cell_size", 12.0),
    };
    if !(cell >= 2.0) {
        return Err(bad("cell_size", crate::tr("Die Zellen werden kleiner als 2 mm. Bitte eine gröbere Musterfeinheit wählen oder den Körper vergrößern.", "The cells would be smaller than 2 mm. Please choose a coarser “Pattern size” or scale the body up.")));
    }
    let t = num(p, "thickness", 1.6);
    if !(t >= 0.3) || t > cell * 0.5 {
        return Err(bad("thickness", crate::tr("Die Wandstärke muss zwischen 0,3 mm und der halben Zellgröße liegen. Dünnere Wand oder gröbere „Musterfeinheit“ wählen.", "The wall thickness must be between 0.3 mm and half the cell size. Choose a thinner wall or a coarser “Pattern size”.")));
    }
    let look = st(p, "look", "struts");
    // the filigree style needs a thinner skin: the half-round rims add the wall thickness to every web
    let t = if look == "filigree" { t.min((0.6 * t).max(0.8)) } else { t };
    // style: web width, rounding, thicker nodes and the design elements; single settings can override it
    let mut lk = art::look(look, cell, t);
    if look == "custom" {
        lk.web = num(p, "web", 3.0);
        lk.round = num(p, "roundness", 0.4).clamp(0.0, 1.0);
        lk.node = num(p, "node_boost", 0.15).clamp(0.0, 1.0);
        lk.relax = Some(num(p, "relax", 3.0).clamp(0.0, 10.0) as usize);
        lk.art.merge = num(p, "merge_cells", 0.0).clamp(0.0, 100.0) / 100.0;
        lk.art.lace = num(p, "lace", 0.0).clamp(0.0, 100.0) / 100.0;
        lk.art.recess = if lk.art.lace > 0.0 { 0.3 } else { 0.0 };
        lk.art.web_grad = num(p, "web_grad", 0.0).clamp(0.0, 100.0) / 100.0;
        lk.art.kind = match st(p, "arrangement", "voronoi") {
            "bubbles" => art::Kind::Bubbles,
            "sunflower" => art::Kind::Sunflower,
            _ => art::Kind::Voronoi,
        };
    }
    let flow = match st(p, "flow", "style") {
        "none" => Some(art::Flow::None),
        "vertical" => Some(art::Flow::Vertical),
        "ring" => Some(art::Flow::Ring),
        "spiral" => Some(art::Flow::Spiral),
        "swirl" => Some(art::Flow::Swirl),
        _ => None,
    };
    if let Some(fl) = flow {
        lk.art.flow = fl;
        lk.art.stretch = num(p, "stretch", 2.2).clamp(1.0, 3.5);
    }
    let amount = num(p, "fade_amount", 35.0).clamp(5.0, 95.0) / 100.0;
    match st(p, "openings", "style") {
        "all" => {
            lk.art.fade = art::Fade::None;
            lk.art.relief_only = false;
        }
        "bottom" => (lk.art.fade, lk.art.fade_amount, lk.art.relief_only) = (art::Fade::Bottom, amount, false),
        "top" => (lk.art.fade, lk.art.fade_amount, lk.art.relief_only) = (art::Fade::Top, amount, false),
        "random" => (lk.art.fade, lk.art.fade_amount, lk.art.relief_only) = (art::Fade::Random, amount, false),
        "closed" => {
            lk.art.relief_only = true;
            if lk.art.relief == art::Relief::None {
                (lk.art.relief, lk.art.relief_height) = (art::Relief::Cushion, 0.12 * cell);
            }
        }
        _ => {}
    }
    let relief = match st(p, "relief", "style") {
        "none" => Some(art::Relief::None),
        "cushion" => Some(art::Relief::Cushion),
        "veins" => Some(art::Relief::Veins),
        "hammered" => Some(art::Relief::Hammered),
        _ => None,
    };
    if let Some(rl) = relief {
        lk.art.relief = rl;
        let own = num(p, "relief_height", 0.0);
        lk.art.relief_height = if own > 0.0 { own.min(0.35 * cell) } else { 0.12 * cell };
        if rl == art::Relief::None && lk.art.relief_only {
            return Err(bad("relief", crate::tr("Ohne Öffnungen und ohne Relief bliebe der Körper unverändert. Bitte ein Relief oder Öffnungen wählen.", "Without openings and without relief the body would stay unchanged. Please choose a relief or openings.")));
        }
    }
    lk.art.mirror = match st(p, "mirror", "off") {
        "x" => 1,
        "y" => 2,
        _ => 0,
    };
    let relief_only = lk.art.relief_only;
    let (cell, web, round, node) = (lk.cell, lk.web * num(p, "web_factor", 1.0).clamp(0.4, 2.5), lk.round, lk.node);
    let gmode: u8 = match st(p, "gradient", "off") {
        "up" => 1,
        "down" => 2,
        "point" => 3,
        "detail" => 4,
        "waves" => 5,
        _ => 0,
    };
    let gfactor = num(p, "gradient_factor", 2.5).clamp(1.0, 8.0);
    let keep_points: Vec<[f64; 3]> = picks(p, "keep")?.into_iter().map(|k| k.point).collect();
    let keep_radius = num(p, "keep_radius", 10.0).clamp(0.0, 500.0);
    let overhang = flag(p, "overhang", false) || lk.overhang;
    let attractors: Vec<[f64; 3]> = if gmode == 3 { picks(p, "attractor")?.into_iter().map(|k| k.point).collect() } else { Vec::new() };
    let min_web = num(p, "min_web", 1.2).clamp(0.2, 10.0).max(lk.min_web);
    // the slider of a named style simply ends where the openings would close
    let web = if look == "custom" { web } else { web.min(0.8 * cell).max(min_web.max(0.5)) };
    if !(web >= 0.5) || web > cell * 0.8 {
        return Err(bad("web", crate::tr("Die Stegbreite muss zwischen 0,5 mm und 80 % der Zellgröße liegen.", "The web width must be between 0.5 mm and 80 % of the cell size.")));
    }
    let seed = num(p, "seed", 1.0).max(0.0) as u64;
    let relax = lk.relax.unwrap_or(3);
    let open_top = if relief_only { 0.0 } else { num(p, "open_top", 0.0).clamp(0.0, 200.0) };
    let budget = match st(p, "quality", "standard") {
        "draft" => 60_000,
        "fine" => 180_000,
        _ => 120_000,
    };
    let frame = flag(p, "edge_frame", true);
    let crisp = solid || skin::technical(&s);
    let max_cells = (num(p, "skin_max_cells", 500.0) as usize).clamp(8, 2000);
    let smooth = num(p, "smooth_surface", 3.0).clamp(0.0, 20.0) as usize;
    let hide_original = flag(p, "hide_original", true);
    let (zlo, zhi) = s.pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |b, q| (b.0.min(q[2]), b.1.max(q[2])));
    let height = zhi - zlo;
    // floor: closed (with a solid foot of base_height) or cut like every other side
    let floor_pattern = st(p, "floor", "closed") == "pattern";
    let floor_open = floor_pattern && !relief_only;
    let mut base = if floor_open { 0.0 } else { num(p, "base_height", 3.0).clamp(0.5, 50.0) };
    if base > 0.0 && base >= height - 0.5 * cell && height > 4.0 * base.min(3.0) {
        return Err(bad("base_height", crate::trf!("Der massive Sockel ({:.1} mm) ist fast so hoch wie der Körper ({:.1} mm). Bitte kleiner wählen.", "The solid foot ({:.1} mm) is almost as tall as the body ({:.1} mm). Please choose a smaller one.", base, height)));
    }
    if height < 4.0 * base && base > 0.15 * height {
        base = 0.15 * height;
        warnings.push(crate::trf!("Der Körper ist nur {:.1} mm hoch, der massive Sockel wurde auf {:.1} mm verkleinert.", "The body is only {:.1} mm tall, so the solid foot was reduced to {:.1} mm.", height, base));
    }
    if open_top > 0.0 && open_top > height - base - 0.5 * cell {
        return Err(bad("open_top", crate::trf!("„Oben offen“ ist zu groß: Der Körper ist nur {:.0} mm hoch, möglich sind höchstens {:.0} mm.", "“Open top” is too large: the body is only {:.0} mm tall, at most {:.0} mm is possible.", height, (height - base - 0.5 * cell).max(0.0).floor())));
    }
    if relief_only && skin::open_border(&s) {
        return Err(bad("body", crate::tr("Dieses Mesh hat offene Ränder. Reliefs ohne Löcher brauchen einen geschlossenen Körper – bitte das Mesh zuerst reparieren oder einen Stil mit Öffnungen wählen.", "This mesh has open borders. Reliefs without holes need a closed body – please repair the mesh first or choose a style with openings.")));
    }
    if relief_only && floor_pattern {
        warnings.push(tr("Ohne Öffnungen bleibt die Unterseite glatt, damit das Teil flach steht.", "Without openings the underside stays smooth, so the part stands flat.").into());
    }
    let min_wall = num(p, "min_wall", 0.8).clamp(0.2, 10.0);
    if gmode == 3 && attractors.is_empty() {
        warnings.push(crate::tr("Für den Verlauf „Fein an angeklickten Punkten“ bitte unter „Feine Stellen“ einen oder mehrere Punkte auf dem Körper anklicken – ohne Punkt sind alle Zellen gleich groß.", "For the gradient “Fine at clicked points” please click one or more points on the body under “Fine spots” – without a point all cells have the same size.").into());
    }
    if t < min_wall {
        warnings.push(crate::trf!("Wandstärke {:.1} mm ist kleiner als die Mindestwand {:.1} mm.", "The wall thickness of {:.1} mm is below the minimum wall of {:.1} mm.", t, min_wall));
    }
    let folder = if preview { String::new() } else { mesh_folder()? };
    // the same body and settings give the same file: the preview's file is reused by OK
    let mut hsh: u64 = 0xcbf2_9ce4_8422_2325;
    fnv(&mut hsh, b"voronoi-skin-31");
    for q in &s.pos {
        for c in q {
            fnv(&mut hsh, &(((c * 1e4).round()) as i64).to_le_bytes());
        }
    }
    fnv(&mut hsh, &(s.tris.len() as u64).to_le_bytes());
    for x in [cell, web, t, round, base, min_web, min_wall, node, gfactor, gmode as f64] {
        fnv(&mut hsh, &x.to_bits().to_le_bytes());
    }
    fnv(&mut hsh, &keep_radius.to_bits().to_le_bytes());
    fnv(&mut hsh, &[overhang as u8, german() as u8]);
    fnv(&mut hsh, format!("{:?} {} {} {} {}", lk.art, open_top, budget, crisp, frame).as_bytes());
    for a in attractors.iter().chain([[1e9, 0.0, 0.0]].iter()).chain(keep_points.iter()) {
        for c in a {
            fnv(&mut hsh, &(((c * 100.0).round()) as i64).to_le_bytes());
        }
    }
    for x in [relax as u64, seed, max_cells as u64, smooth as u64] {
        fnv(&mut hsh, &x.to_le_bytes());
    }
    let stem = format!("Voronoi-{:016x}", hsh);
    let file = format!("{}.stl", stem);
    let insert = |warnings: &Vec<String>, note: String| -> R<Value> {
        ctl_progress(0.92, crate::tr("Netz einfügen", "Inserting mesh"));
        let r = host(
            "file.insert_mesh",
            json!({"path": format!("{}/{}", folder, file), "name": "Voronoi", "crease_angle_degrees": 60}),
        )?;
        let mut new_body = r.get("created_bodies").and_then(|v| v.get(0)).cloned().unwrap_or(Value::Null);
        // (the body comes in named after the file)
        if let Some(b) = new_body.as_str().map(String::from) {
            new_body = json!(rename(&b, "Voronoi")?);
        }
        finish_look(&new_body, p)?;
        if hide_original {
            host("browser.visibility", json!({"items": [body.clone()], "visible": false}))?;
        }
        ctl_progress(1.0, crate::tr("Fertig", "Done"));
        Ok(json!({
            "ok": true,
            "note": note,
            "body": new_body,
            "file": file,
            "warning": if warnings.is_empty() { Value::Null } else { Value::String(warnings.join(" ")) },
            "warnings": warnings,
        }))
    };
    let report_file = format!("{}.json", stem);
    // (the report is written last and only by a run that went well: the mesh is there when it is)
    if !preview {
        if let Ok(bytes) = files::read_file("meshes", &report_file) {
            let rep: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let mut w = warnings.clone();
            if let Some(a) = rep.get("warnings").and_then(|v| v.as_array()) {
                for x in a.iter().filter_map(|x| x.as_str()) {
                    if !w.iter().any(|y| y == x) {
                        w.push(x.to_string());
                    }
                }
            }
            let note = rep.get("note").and_then(|v| v.as_str()).unwrap_or(crate::tr("Voronoi organisch: berechnetes Netz eingefügt.", "Organic Voronoi: computed mesh inserted.")).to_string();
            let mut out = insert(&w, note)?;
            for k in ["mesh_check", "cells", "holes", "triangles"] {
                out[k] = rep.get(k).cloned().unwrap_or(Value::Null);
            }
            return Ok(out);
        }
    }
    let mut ss = skin::SkinSettings {
        crisp,
        frame,
        cell_size: cell,
        web,
        thickness: t,
        relax,
        seed,
        max_cells,
        round,
        smooth,
        max_vertices: 200_000,
        rim_segments: 5,
        edge: 0.0,
        base,
        min_web,
        min_wall,
        tri_budget: budget,
        grad_mode: gmode,
        grad_factor: gfactor,
        attractors: attractors.clone(),
        node_boost: node,
        keep_points: keep_points.clone(),
        keep_radius,
        overhang,
        open_top,
        art: lk.art.clone(),
    };
    let surface_parts = skin::shells(&s);
    let no_holes = || {
        if !keep_points.is_empty() {
            bad("keep_radius", crate::tr("Keine Öffnungen entstanden: Der geschlossene Bereich deckt den Körper ab. Bitte den Radius verkleinern.", "No openings were created: the closed area covers the body. Please reduce the radius."))
        } else if look == "custom" {
            bad("web", crate::tr("Keine Öffnungen entstanden – Stegbreite kleiner oder gröbere „Musterfeinheit“ wählen.", "No openings were created – choose a smaller web width or a coarser “Pattern size”."))
        } else {
            bad("web_factor", crate::tr("Keine Öffnungen entstanden – Stegstärke kleiner oder gröbere „Musterfeinheit“ wählen.", "No openings were created – choose a smaller web thickness or a coarser “Pattern size”."))
        }
    };
    let fine = skin::auto_edge(&ss);
    let cancel = || ctl_cancelled();
    let mut result: Option<(skin::SkinOut, Vec<String>)> = None;
    let mut second = false;
    let s = skin::even_out(&s);
    let pr0 = |f: f32, m: &str| ctl_progress(0.04 + 0.2 * f, m);
    let Some(layout) = skin::plan(&s, &ss, &cancel, &pr0, &mut warnings) else {
        if ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        return Err(bad("cell_size", crate::tr("Aus dieser Oberfläche ließ sich kein Muster bilden. Zellgröße ändern.", "No pattern could be formed on this surface. Change the cell size.")));
    };
    ss.edge = layout.edge;
    for attempt in 0..6 {
        let pr = |f: f32, m: &str| ctl_progress((0.25 + 0.6 * f + 0.05 * attempt as f32).min(0.87), m);
        let mut w2: Vec<String> = Vec::new();
        let Some(out) = skin::skin(&s, &ss, &layout, &cancel, &pr, &mut w2) else {
            if ctl_cancelled() {
                return Err(PluginError::Cancelled);
            }
            return Err(bad("cell_size", crate::tr("Aus dieser Oberfläche ließ sich kein Muster bilden. Zellgröße ändern.", "No pattern could be formed on this surface. Change the cell size.")));
        };
        if let Some(e) = out.need_edge {
            // too many triangles: the estimate gives the edge length directly
            ss.edge = e;
            continue;
        }
        if out.holes == 0 && !relief_only {
            return Err(no_holes());
        }
        // a flawed triangle depends on where the mesh points happen to lie: a second mesh is almost always clean
        let flaws = |o: &skin::SkinOut| o.check.open_edges + o.check.bad_edges + o.check.degenerate + o.check.inverted_inner;
        let n = flaws(&out);
        if result.as_ref().map_or(true, |(b, _)| n < flaws(b)) {
            result = Some((out, w2));
        }
        if n == 0 || second {
            break;
        }
        second = true;
        ss.edge *= 1.06;
    }
    let Some((out, w2)) = result else {
        return Err(bad("cell_size", crate::tr("Das Netz wird zu groß. Zellgröße größer oder „Max. Zellen“ kleiner wählen.", "The mesh gets too large. Choose a larger cell size or fewer “Max. cells”.")));
    };
    warnings.extend(w2);
    if out.holes == 0 && !relief_only {
        return Err(no_holes());
    }
    if out.tris.is_empty() {
        return Err(no_holes());
    }
    if ss.edge > fine * 2.2 {
        warnings.push(crate::trf!(
            "Das Netz wurde vergröbert (Kantenlänge {:.2} statt {:.2} mm). Größere Zellen ergeben glattere Stege.", "The mesh was made coarser (edge length {:.2} instead of {:.2} mm). Larger cells give smoother webs.",
            ss.edge, fine
        ));
    }
    let c = &out.check;
    if c.min_web_mm > 1.4 * web.max(min_web) {
        warnings.push(crate::trf!(
            "Die Stege sind breiter als gewünscht ({:.1} statt {:.1} mm), weil das Netz sonst zu groß würde. Größere Zellen ergeben die gewünschten feinen Stege.", "The webs are wider than requested ({:.1} instead of {:.1} mm), or the mesh would get too large. Larger cells give the fine webs you want.",
            c.min_web_mm, web.max(min_web)
        ));
    }
    let clean = c.open_edges == 0 && c.bad_edges == 0 && c.degenerate == 0 && c.inverted_inner == 0 && c.volume_mm3 > 0.0;
    // (hollow closed shells count twice: outside and inside)
    if c.outer_parts > surface_parts {
        warnings.push(crate::trf!("Das Netz besteht aus {} getrennten Teilen.", "The mesh consists of {} separate parts.", c.outer_parts));
    }
    if !clean {
        warnings.push(crate::trf!(
            "Netzprüfung auffällig: {} offene, {} fehlerhafte Kanten, {} entartete und {} umgeklappte Dreiecke. Wandstärke kleiner oder Zellgröße größer wählen.", "Mesh check found problems: {} open and {} faulty edges, {} degenerate and {} flipped triangles. Choose a thinner wall or a larger cell size.",
            c.open_edges, c.bad_edges, c.degenerate, c.inverted_inner
        ));
    }
    if c.thin_wall_vertices > 0 && c.min_wall_mm < min_wall - 0.02 {
        warnings.push(crate::trf!(
            "Der Körper ist an {} Punkten dünner als die Mindestwand {:.1} mm (dünnste Stelle {:.2} mm, z. B. Ohrspitzen oder Pfotenrand) – dort wird es beim Druck kritisch. Das Teil größer skalieren hilft.", "The body is thinner than the minimum wall of {1:.1} mm at {0} points (thinnest spot {2:.2} mm, e.g. ear tips or the edges of paws) – these spots may not print well. Scaling the part up helps.",
            c.thin_wall_vertices, min_wall, c.min_wall_mm
        ));
    }
    let mesh_check = json!({
        "clean": clean,
        "parts": c.outer_parts,
        "open_edges": c.open_edges,
        "bad_edges": c.bad_edges,
        "degenerate_triangles": c.degenerate,
        "duplicate_points": c.duplicate_vertices,
        "flipped_inner_triangles": c.inverted_inner,
        "smallest_angle_deg": (c.min_angle_deg * 10.0).round() / 10.0,
        "share_below_10_deg_percent": (c.share_below_10deg * 1000.0).round() / 10.0,
        "volume_mm3": c.volume_mm3.round(),
        "mass_pla_g": (c.volume_mm3 * 1.24e-3 * 10.0).round() / 10.0,
        "visible_web_mm": (c.min_web_mm * 100.0).round() / 100.0,
        "thinnest_wall_mm": (c.min_wall_mm * 100.0).round() / 100.0,
        "points_below_min_wall": c.thin_wall_vertices,
        "triangles": out.triangles,
        "edge_length_mm": (out.edge * 100.0).round() / 100.0,
        "foot_mm": base,
    });
    let state = if clean { crate::tr("geschlossen und sauber", "closed and clean") } else { crate::tr("auffällig (siehe Hinweis)", "has problems (see note)") };
    let note = if relief_only {
        crate::trf!(
            "Voronoi-Relief: {} Zellen (≈ {:.1} mm), Oberfläche geschlossen, Körper massiv (Füllung stellt der Slicer ein), {} Dreiecke. Netzprüfung: {}.", "Voronoi relief: {} cells (≈ {:.1} mm), closed surface, solid body (the slicer sets the infill), {} triangles. Mesh check: {}.",
            out.cells, out.cell_size, out.triangles, state
        )
    } else {
        crate::trf!(
            "Voronoi organisch: {} Zellen (≈ {:.1} mm), {} Öffnungen, Stege ≈ {:.1} mm, Wand {:.1} mm, {} Dreiecke, ≈ {:.0} g PLA. Netzprüfung: {}.", "Organic Voronoi: {} cells (≈ {:.1} mm), {} openings, webs ≈ {:.1} mm, wall {:.1} mm, {} triangles, ≈ {:.0} g PLA. Mesh check: {}.",
            out.cells, out.cell_size, out.holes, c.min_web_mm, t, out.triangles, c.volume_mm3 * 1.24e-3, state
        )
    };
    if !preview {
        // Files a plugin writes itself are on disk only after its run, an exported one at once: so the mesh goes
        // in as pieces, out as one STL and back in as one closed body.
        ctl_progress(0.86, crate::tr("Netz zusammensetzen", "Assembling mesh"));
        assemble(&out.verts, &out.tris, &format!("{}/{}", folder, file))?;
        let mut done = insert(&warnings, note.clone())?;
        let rep = json!({"note": note, "warnings": warnings, "mesh_check": mesh_check, "cells": out.cells, "holes": out.holes, "triangles": out.triangles});
        files::write_file("meshes", &report_file, rep.to_string().as_bytes())?;
        for (k, v) in [("mesh_check", mesh_check), ("cells", json!(out.cells)), ("holes", json!(out.holes)), ("triangles", json!(out.triangles))] {
            done[k] = v;
        }
        return Ok(done);
    }
    // Preview: the app grants it no permission, and every command that brings in a mesh needs one.
    // Patches in place of the openings need none.
    ctl_progress(0.92, crate::tr("Vorschau zeichnen", "Drawing preview"));
    let shown = draw_patches(&out.outlines, &s.pos, if relief_only { "#b9ad98" } else { "#2b2e33" })?;
    finish_look(&json!(body), p)?;
    let note = crate::trf!("Vorschau: Die Flächen zeigen das Muster. „Muster erstellen“ baut den fertigen Körper. {note}", "Preview: the areas show the pattern. “Create pattern” builds the finished body. {note}");
    ctl_progress(1.0, crate::tr("Fertig", "Done"));
    Ok(json!({
        "ok": true,
        "note": note,
        "outlines": out.outlines.len(),
        "shown": shown,
        "mesh_check": mesh_check,
        "cells": out.cells,
        "holes": out.holes,
        "triangles": out.triangles,
        "cell_size_mm": (out.cell_size * 10.0).round() / 10.0,
        "warning": if warnings.is_empty() { Value::Null } else { Value::String(warnings.join(" ")) },
        "warnings": warnings,
    }))
}

fn voronoi_body(p: &Value) -> R<Value> {
    let preview = is_preview();
    let body = body_param(p)?;
    if st(p, "style", "skin") != "tubes" {
        return voronoi_skin(p, preview, body);
    }
    let cell = num(p, "cell_size", 12.0);
    let diameter = num(p, "strut", 2.0);
    if !(cell >= 2.0) {
        return Err(bad("cell_size", crate::tr("Die Zellgröße muss mindestens 2 mm sein.", "The cell size must be at least 2 mm.")));
    }
    if !(diameter >= 0.4) || diameter > cell * 0.6 {
        return Err(bad("strut", crate::tr("Die Strebendicke muss zwischen 0,4 mm und 60 % der Zellgröße liegen.", "The strut thickness must be between 0.4 mm and 60 % of the cell size.")));
    }
    let relax = num(p, "relax", 3.0).clamp(0.0, 10.0) as usize;
    let seed = num(p, "seed", 1.0).max(0.0) as u64;
    let max_cells = (num(p, "max_cells", 100.0) as usize).clamp(8, 115);
    let smooth = st(p, "strut_shape", "smooth") != "straight";
    let inset = match st(p, "placement", "flush") {
        "center" => 0.0,
        "inside" => diameter,
        _ => diameter * 0.5,
    };
    let hide_original = flag(p, "hide_original", true);
    let pipes_in_preview = st(p, "preview_mode", "lines") == "full";

    let mut warnings: Vec<String> = Vec::new();
    ctl_progress(0.02, crate::tr("Oberfläche lesen", "Reading surface"));
    let (mut s, _) = read_surface(&body, preview, &mut warnings)?;
    let maxlen = (cell / 6.0).max(0.4);
    s.refine(maxlen, 60000);
    if ctl_cancelled() {
        return Err(PluginError::Cancelled);
    }
    let ls = surf::LatticeSettings {
        cell_size: cell,
        diameter,
        relax,
        seed,
        max_cells,
        max_chains: 98,
        inset,
        smooth,
    };
    let cancel = || ctl_cancelled();
    let pr = |f: f32, m: &str| ctl_progress(f * 0.6, m);
    let Some(lat) = surf::lattice(&s, &ls, &cancel, &pr, &mut warnings) else {
        if ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        return Err(bad("cell_size", crate::tr("Aus dieser Oberfläche ließ sich kein Gitter bilden. Zellgröße ändern.", "No lattice could be formed on this surface. Change the cell size.")));
    };
    if lat.chains.is_empty() {
        return Err(bad("cell_size", crate::tr("Keine Streben entstanden – Zellgröße kleiner wählen.", "No struts were created – choose a smaller cell size.")));
    }

    ctl_progress(0.62, crate::tr("Linien zeichnen", "Drawing lines"));
    if preview && !pipes_in_preview {
        // struts as flat strips on the surface
        let nrm = {
            let mut n = vec![[0.0; 3]; s.pos.len()];
            for t in &s.tris {
                let e = |a: usize, b: usize| [s.pos[b][0] - s.pos[a][0], s.pos[b][1] - s.pos[a][1], s.pos[b][2] - s.pos[a][2]];
                let x = cross3(e(t[0], t[1]), e(t[0], t[2]));
                for &v in t {
                    for k in 0..3 {
                        n[v][k] += x[k];
                    }
                }
            }
            n
        };
        let dist = |a: &V3, b: &V3| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let total: f64 = lat.chains.iter().map(|c| c.windows(2).map(|w| dist(&w[0], &w[1])).sum::<f64>()).sum();
        let budget = calls_left().saturating_sub(20) as f64 - lat.chains.len() as f64;
        let seg = (total / budget.max(20.0)).max(diameter);
        let mut strips: Vec<Vec<V3>> = Vec::new();
        for c in &lat.chains {
            let mut a = c[0];
            let mut run = 0.0;
            for i in 1..c.len() {
                run += dist(&c[i - 1], &c[i]);
                if run < seg && i + 1 < c.len() {
                    continue;
                }
                let b = c[i];
                let m = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
                let near = (0..s.pos.len()).min_by(|&x, &y| dist(&s.pos[x], &m).total_cmp(&dist(&s.pos[y], &m))).unwrap_or(0);
                let up = norm3(nrm[near]);
                let side = norm3(cross3(up, [b[0] - a[0], b[1] - a[1], b[2] - a[2]]));
                // onto the surface: struts may lie below it
                let lift = dot3([s.pos[near][0] - m[0], s.pos[near][1] - m[1], s.pos[near][2] - m[2]], up).max(0.0);
                let at = |q: V3, w: f64| [0, 1, 2].map(|k| q[k] + side[k] * w + up[k] * lift);
                let w = 0.5 * diameter;
                strips.push(vec![at(a, w), at(b, w), at(b, -w), at(a, -w)]);
                a = b;
                run = 0.0;
            }
        }
        draw_patches(&strips, &s.pos, "#ece8df")?;
        ctl_progress(1.0, crate::tr("Fertig", "Done"));
        let note = crate::trf!(
            "Vorschau: Streifen zeigen die Streben. Voronoi-Gitter: {} Zellen (≈ {:.1} mm), {} Streben, Ø {:.1} mm.", "Preview: strips show the struts. Voronoi lattice: {} cells (≈ {:.1} mm), {} struts, Ø {:.1} mm.",
            lat.cells, lat.cell_size, lat.struts, diameter
        );
        warnings.push(crate::tr("Mit „Muster erstellen“ werden die Rohre gebaut.", "“Create pattern” builds the tubes.").into());
        return Ok(json!({"ok": true, "note": note, "cells": lat.cells, "struts": lat.struts, "chains": lat.chains.len(),
            "warning": warnings.join(" "), "warnings": warnings}));
    }
    let sk = host("sketch.create3d", json!({"name": crate::tr("Voronoi-Gitter Linien", "Voronoi lattice lines")}))?;
    let sk_id = sk.get("sketch").cloned().unwrap_or(Value::Null);
    let mut curves: Vec<Vec<Value>> = Vec::new();
    let r6 = |v: f64| (v * 10000.0).round() / 10000.0;
    for (ci, c) in lat.chains.iter().enumerate() {
        if ci % 8 == 7 && ctl_cancelled() {
            return Err(PluginError::Cancelled);
        }
        let pts: Vec<Value> = c.iter().map(|q| json!([r6(q[0]), r6(q[1]), r6(q[2])])).collect();
        let cmd = if c.len() >= 3 { "sketch.spline3d" } else { "sketch.line3d" };
        let r = host(cmd, json!({ "points": pts }))?;
        let ids = r.get("curves").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        curves.push(ids);
    }
    host("sketch.finish", json!({}))?;

    let make_pipes = true;
    let mut lattice_body: Option<String> = None;
    let mut pieces: Vec<String> = Vec::new();
    let merge = match st(p, "merge", "combine") {
        "join" => "join",
        "separate" => "separate",
        _ => "combine",
    };
    let mut failed = 0usize;
    if make_pipes {
        let n = curves.len();
        for (i, ids) in curves.iter().enumerate() {
            if ids.is_empty() {
                continue;
            }
            if i % 4 == 3 && ctl_cancelled() {
                return Err(PluginError::Cancelled);
            }
            if i % 4 == 0 { ctl_progress(0.65 + 0.33 * (i as f32 / n as f32), &crate::trf!("Strebe {} von {}", "Strut {} of {}", i + 1, n)); }
            let mut args = json!({
                "path_sketch": sk_id,
                "path": ids,
                // a few percent apart: equal tubes meeting give singular intersections
                "diameter": (diameter * (1.0 + 0.07 * (((i * 7919) % 11) as f64 / 5.0 - 1.0)) * 1000.0).round() / 1000.0,
                "name": crate::trf!("Voronoi-Strebe {}", "Voronoi strut {}", i + 1),
            });
            match (&lattice_body, merge) {
                (Some(b), "join") => {
                    args["operation"] = json!("join");
                    args["targets"] = json!([b]);
                }
                _ => {
                    args["operation"] = json!("new");
                    args["body_name"] = json!(if lattice_body.is_none() { crate::tr("Voronoi-Gitter", "Voronoi lattice").to_string() } else { crate::trf!("Voronoi-Strebe {}", "Voronoi strut {}", i + 1) });
                }
            }
            match host("solid.pipe", args) {
                Ok(r) => {
                    let nb = r.get("created_bodies").and_then(|v| v.get(0)).and_then(|v| v.as_str()).map(String::from);
                    if lattice_body.is_none() {
                        lattice_body = nb;
                    } else if let Some(b) = nb {
                        pieces.push(b);
                    }
                }
                Err(_) => failed += 1,
            }
        }
        if lattice_body.is_none() {
            return Err(bad("strut", crate::tr("Keine Strebe ließ sich als Rohr bauen. Strebendicke kleiner oder Zellgröße größer wählen.", "No strut could be built as a tube. Choose thinner struts or a larger cell size.")));
        }
        if merge == "combine" && !pieces.is_empty() {
            ctl_progress(0.98, crate::tr("Streben vereinen", "Joining struts"));
            // a failed host command ends the whole run, so there is no fallback here
            host(
                "solid.combine",
                json!({"target": lattice_body, "tools": pieces, "operation": "join", "name": crate::tr("Voronoi-Gitter vereinen", "Join Voronoi lattice")}),
            )?;
        }
        if failed > 0 {
            warnings.push(crate::trf!("{} von {} Strebenzügen ließen sich nicht bauen und fehlen.", "{} of {} strut runs could not be built and are missing.", failed, n));
        }
        if hide_original {
            let _ = host("browser.visibility", json!({"items": [body], "visible": false}));
        }
    } else {
    }
    ctl_progress(1.0, crate::tr("Fertig", "Done"));
    let note = crate::trf!(
        "Voronoi-Gitter: {} Zellen (≈ {:.1} mm), {} Streben in {} Zügen, Ø {:.1} mm.", "Voronoi lattice: {} cells (≈ {:.1} mm), {} struts in {} runs, Ø {:.1} mm.",
        lat.cells, lat.cell_size, lat.struts, lat.chains.len(), diameter
    );
    Ok(json!({
        "ok": true,
        "note": note,
        "body": lattice_body,
        "cells": lat.cells,
        "cell_size_mm": (lat.cell_size * 10.0).round() / 10.0,
        "struts": lat.struts,
        "chains": lat.chains.len(),
        "nodes": lat.nodes,
        "failed_chains": failed,
        "warning": if warnings.is_empty() { Value::Null } else { Value::String(warnings.join(" ")) },
        "warnings": warnings,
    }))
}

/// The body's new name; the host adds a number when the name is taken.
fn rename(body: &str, name: &str) -> R<String> {
    let r = host("body.rename", json!({"bodies": [body], "name": name}))?;
    let new = r.get("bodies").and_then(|v| v.get(0)).and_then(|b| b.as_str()).or_else(|| r.get("name").and_then(|b| b.as_str()));
    Ok(new.unwrap_or(body).to_string())
}

/// Writes a mesh as one STL file into the approved folder.
fn assemble(verts: &[[f32; 3]], tris: &[[u32; 3]], path: &str) -> R<()> {
    let mut parts: Vec<Value> = Vec::new();
    let mut comps: Vec<Value> = Vec::new();
    for doc in pack::designs("Voronoi piece", "Voronoi anchor", verts, tris) {
        let r = host("component.insert_design", json!({"document": doc, "name": "Voronoi piece"}))?;
        for b in r.get("created_bodies").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            if !b.as_str().is_some_and(|x| x.contains("anchor")) {
                parts.push(b);
            }
        }
        comps.extend(r.get("component").cloned());
    }
    host("file.export_stl", json!({"path": path, "bodies": parts}))?;
    for c in comps {
        host("component.delete", json!({"component": c}))?;
    }
    Ok(())
}

/// Brings a mesh file into the design and opens the Voronoi dialog on it.
fn voronoi_load(p: &Value, next: &str) -> R<Value> {
    const TYPES: [&str; 6] = [".stl", ".obj", ".ply", ".3mf", ".glb", ".gltf"];
    let name = st(p, "file", "").trim().trim_matches('"').trim().to_string();
    let lower = name.to_lowercase();
    if name.is_empty() {
        return Err(bad("file", tr("Bitte den Namen der Mesh-Datei eingeben, z. B. katze.stl.", "Please enter the name of the mesh file, e.g. cat.stl.")));
    }
    if name.contains(['/', '\\', ':']) {
        return Err(bad("file", tr("Bitte nur den Dateinamen eingeben und den Ordner im Feld darüber wählen.", "Please enter the file name only and choose the folder in the field above.")));
    }
    if !TYPES.iter().any(|t| lower.ends_with(t)) {
        return Err(bad("file", tr("Bitte den Namen mit Endung eingeben: STL, OBJ, PLY, 3MF, GLB oder GLTF.", "Please enter the name with its ending: STL, OBJ, PLY, 3MF, GLB or GLTF.")));
    }
    // the live preview runs without permissions and cannot open files
    if is_preview() {
        return Ok(json!({"ok": true, "note": tr("Vorschau gibt es erst nach dem Laden.", "The preview starts once the mesh is loaded.")}));
    }
    let target = mesh_folder()?;
    let units = st(p, "units", "mm");
    let has_units = lower.ends_with(".stl") || lower.ends_with(".obj") || lower.ends_with(".ply");
    let path = if st(p, "folder", "").trim().is_empty() {
        format!("{}/{}", target, name)
    } else {
        if !(lower.ends_with(".stl") || lower.ends_with(".obj")) {
            return Err(bad("file", tr("Aus einem anderen Ordner lassen sich STL und OBJ laden. Dateien im Format PLY, 3MF, GLB und GLTF bitte in den Ordner „meshes“ des Plugins legen und das Feld „Ordner“ leer lassen.", "STL and OBJ files can be loaded from any folder. Please put PLY, 3MF, GLB and GLTF files into the plugin's “meshes” folder and leave “Folder” empty.")));
        }
        count_call();
        let size = folders::size("folder", &name)?.ok_or_else(|| bad("file", trf!("„{}“ gibt es in diesem Ordner nicht.", "There is no “{}” in this folder.", name)))?;
        if size > 40_000_000 {
            return Err(bad("file", tr("Die Datei ist größer als 40 MB. Bitte zuerst verkleinern.", "The file is larger than 40 MB. Please reduce it first.")));
        }
        let mut data: Vec<u8> = Vec::with_capacity(size as usize);
        while (data.len() as u64) < size {
            count_call();
            let part = folders::read("folder", &name, data.len() as u64, 1 << 20)?;
            if part.is_empty() {
                break;
            }
            data.extend(part);
        }
        ctl_progress(0.2, tr("Mesh lesen", "Reading mesh"));
        let m = load::read(&name, &data).ok_or_else(|| bad("file", tr("In dieser Datei wurden keine lesbaren Dreiecke gefunden.", "No readable triangles were found in this file.")))?;
        drop(data);
        if m.tris.len() > REDUCE_MAX as usize {
            return Err(bad("file", trf!("Dieses Mesh hat {} Dreiecke, möglich sind höchstens {}. Bitte zuerst verkleinern.", "This mesh has {} triangles, at most {} are possible. Please reduce it first.", m.tris.len(), REDUCE_MAX)));
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        fnv(&mut h, name.as_bytes());
        let file = format!("{}/Voronoi-input-{:016x}.stl", target, h);
        assemble(&m.verts, &m.tris, &file)?;
        file
    };
    ctl_progress(0.7, tr("Mesh einfügen", "Inserting mesh"));
    let label = name.rsplit_once('.').map(|x| x.0).unwrap_or(&name).to_string();
    let mut args = json!({"path": path, "name": label, "origin": true});
    if has_units {
        args["units"] = json!(units);
    }
    let r = host("file.insert_mesh", args)?;
    let mut bodies: Vec<String> = r.get("created_bodies").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|b| b.as_str().map(String::from)).collect()).unwrap_or_default();
    if let [one] = &mut bodies[..] {
        *one = rename(one, &label)?;
    }
    let first = bodies.first().cloned().ok_or_else(|| bad("file", tr("Die Datei enthält keinen Mesh-Körper.", "The file contains no mesh body.")))?;
    // (a program that runs this command has no window: it switches this off and goes on with the body in the reply)
    if flag(p, "choose_pattern", true) {
        count_call();
        forms::open(next, &json!({"body": [{"type": "body", "name": first}]}).to_string())?;
    }
    let note = if bodies.len() > 1 {
        trf!("{} Körper geladen. Das Muster kommt auf „{}“; die anderen danach einzeln anklicken.", "{} bodies loaded. The pattern goes on “{}”; click the others one by one afterwards.", bodies.len(), first)
    } else {
        trf!("„{}“ geladen.", "“{}” loaded.", first)
    };
    ctl_progress(1.0, tr("Fertig", "Done"));
    Ok(json!({"ok": true, "note": note, "bodies": bodies, "body": first}))
}

struct P;
impl Guest for P {
    fn execute(entry: String, params: String) -> R<String> {
        let p: Value = serde_json::from_str(&params).unwrap_or(json!({}));
        GERMAN.store(entry.ends_with("-de"), std::sync::atomic::Ordering::Relaxed);
        let out = match entry.trim_end_matches("-de") {
            "voronoi-face" => voronoi_face(&p)?,
            "voronoi-body" => voronoi_body(&p)?,
            "voronoi-load" => voronoi_load(&p, if entry.ends_with("-de") { "voronoi-body-de" } else { "voronoi-body" })?,
            other => return Err(PluginError::Unsupported(format!("unknown entry {}", other))),
        };
        Ok(out.to_string())
    }
}
export!(P);
