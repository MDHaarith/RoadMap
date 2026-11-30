// Reads a design file the learner uploads and lists what is in it: sizes, counts, widths, nets, open edges.
// The AI reviews only these facts, never the file. `problems` are things the app can tell for certain on its own.
use crate::*;
use std::collections::{HashMap, HashSet};
use std::io::Read;

pub(crate) const DESIGN_MAX: usize = 40 << 20;

#[derive(Default)]
struct Facts {
    format: String,
    facts: Vec<(String, String)>,
    problems: Vec<String>,
}
impl Facts {
    fn add(&mut self, label: &str, value: impl Into<String>) {
        let v: String = value.into();
        if !v.is_empty() {
            self.facts.push((label.into(), cap(&v, 600)));
        }
    }
    fn bad(&mut self, p: impl Into<String>) {
        self.problems.push(p.into());
    }
}

pub(crate) fn read_design(name: &str, data: &[u8]) -> Result<Value> {
    if data.len() > DESIGN_MAX {
        return Err(Error::bad("That file is over 40 MB. Upload a smaller export."));
    }
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let text = || String::from_utf8_lossy(data).into_owned();
    let mut d = Facts::default();
    match ext {
        "kicad_pcb" => kicad_pcb(&text(), &mut d)?,
        "kicad_sch" => kicad_sch(&text(), &mut d)?,
        "stl" => stl(data, &mut d)?,
        "fcstd" => freecad(data, &mut d)?,
        "dxf" => dxf(&text(), &mut d)?,
        "zip" => fab(unzip(data)?, &mut d)?,
        _ if is_fab(&lower, &text()) => fab(vec![(name.to_string(), text())], &mut d)?,
        _ => return Err(Error::bad("The app reads .kicad_pcb, .kicad_sch, .stl, .FCStd, .dxf, Gerber and drill files, or a .zip of Gerbers.")),
    }
    Ok(json!({"format":d.format,"facts":d.facts.iter().map(|(l, v)| json!({"label":l,"value":v})).collect::<Vec<_>>(),"problems":d.problems}))
}

fn mm(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} mm")
}
// "R1, R2, C3 (+4 more)"
fn some(v: &[String], n: usize) -> String {
    let mut s = v.iter().take(n).cloned().collect::<Vec<_>>().join(", ");
    if v.len() > n {
        s += &format!(" (+{} more)", v.len() - n);
    }
    s
}
fn tally(v: impl Iterator<Item = String>, n: usize) -> String {
    let mut m: Vec<(String, usize)> = Vec::new();
    for k in v {
        match m.iter_mut().find(|(x, _)| *x == k) {
            Some(e) => e.1 += 1,
            None => m.push((k, 1)),
        }
    }
    m.sort_by(|a, b| b.1.cmp(&a.1));
    some(&m.iter().map(|(k, c)| format!("{k} ×{c}")).collect::<Vec<_>>(), n)
}
fn bbox(pts: impl Iterator<Item = (f64, f64)>) -> Option<(f64, f64, f64, f64)> {
    pts.fold(None, |b, (x, y)| Some(match b {
        None => (x, y, x, y),
        Some((a, c, e, f)) => (a.min(x), c.min(y), e.max(x), f.max(y)),
    }))
}

// ---------- KiCad: S-expressions ----------
enum Sx {
    A(String),
    L(Vec<Sx>),
}
impl Sx {
    fn items(&self) -> &[Sx] {
        match self { Sx::L(v) => v, Sx::A(_) => &[] }
    }
    fn atom(&self, i: usize) -> &str {
        match self.items().get(i) { Some(Sx::A(s)) => s, _ => "" }
    }
    fn head(&self) -> &str {
        self.atom(0)
    }
    fn num(&self, i: usize) -> Option<f64> {
        self.atom(i).parse().ok()
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Sx> + 'a {
        self.items().iter().filter(move |x| x.head() == name)
    }
    fn find<'a>(&'a self, name: &'a str) -> Option<&'a Sx> {
        self.all(name).next()
    }
    fn at(&self, name: &str, i: usize) -> Option<f64> {
        self.find(name).and_then(|x| x.num(i))
    }
    fn xy(&self, name: &str) -> Option<(f64, f64)> {
        let x = self.find(name)?;
        Some((x.num(1)?, x.num(2)?))
    }
    // A property in KiCad 6+ (property "Reference" "R1"), or the fp_text of KiCad 5.
    fn prop(&self, key: &str) -> String {
        self.all("property").find(|p| p.atom(1) == key).map(|p| p.atom(2).to_string())
            .or_else(|| self.all("fp_text").find(|p| p.atom(1).eq_ignore_ascii_case(key)).map(|p| p.atom(2).to_string()))
            .unwrap_or_default()
    }
}
// Iterative, so a deep file cannot overflow the stack.
fn sexpr(s: &str) -> Option<Sx> {
    let mut stack: Vec<Vec<Sx>> = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => stack.push(Vec::new()),
            ')' => {
                let done = Sx::L(stack.pop()?);
                match stack.last_mut() {
                    Some(top) => top.push(done),
                    None => return Some(done),
                }
            }
            '"' => {
                let mut a = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => { if let Some(n) = chars.next() { a.push(n) } }
                        '"' => break,
                        c => a.push(c),
                    }
                }
                stack.last_mut()?.push(Sx::A(a));
            }
            c if c.is_whitespace() => {}
            c => {
                let mut a = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '(' || n == ')' { break }
                    a.push(n);
                    chars.next();
                }
                stack.last_mut()?.push(Sx::A(a));
            }
        }
    }
    None
}
fn net_name(x: &Sx, names: &HashMap<String, String>) -> String {
    match x.find("net") {
        // (net 3 "GND") or (net 3) in KiCad 6-8, (net "GND") later.
        Some(n) if n.atom(1).parse::<u32>().is_ok() => if n.atom(2).is_empty() { names.get(n.atom(1)).cloned().unwrap_or_default() } else { n.atom(2).into() },
        Some(n) => n.atom(1).into(),
        None => String::new(),
    }
}
fn is_power(net: &str) -> bool {
    matches(r"(?i)^/?([+-]?\d+V\d*|VCC|VDD|VBUS|VIN|VBAT|GND|PGND|AGND|PWR|BAT|\+)", net)
}
fn kicad_pcb(s: &str, d: &mut Facts) -> Result<()> {
    let root = sexpr(s).filter(|r| r.head() == "kicad_pcb").ok_or_else(|| Error::bad("This is not a KiCad board file."))?;
    d.format = "KiCad board (.kicad_pcb)".into();
    d.add("KiCad file version", root.find("version").map_or("", |v| v.atom(1)).to_string());
    if let Some(t) = root.find("general").and_then(|g| g.at("thickness", 1)) {
        d.add("Board thickness", mm(t));
    }
    let copper: Vec<String> = root.find("layers").map(|l| l.items().iter().map(|x| x.atom(1).to_string()).filter(|n| n.ends_with(".Cu")).collect()).unwrap_or_default();
    d.add("Copper layers", format!("{} ({})", copper.len(), copper.join(", ")));
    let names: HashMap<String, String> = root.all("net").map(|n| (n.atom(1).to_string(), n.atom(2).to_string())).collect();
    // Board outline: the drawings on Edge.Cuts.
    let mut edge = Vec::new();
    for g in root.items().iter().filter(|g| g.head().starts_with("gr_") && g.find("layer").is_some_and(|l| l.atom(1) == "Edge.Cuts")) {
        for k in ["start", "end", "mid", "center"] {
            edge.extend(g.xy(k));
        }
        if let Some(p) = g.find("pts") {
            edge.extend(p.all("xy").filter_map(|q| Some((q.num(1)?, q.num(2)?))));
        }
        if g.head() == "gr_circle" {
            if let (Some((cx, cy)), Some((ex, ey))) = (g.xy("center"), g.xy("end")) {
                let r = ((ex - cx).powi(2) + (ey - cy).powi(2)).sqrt();
                edge.extend([(cx - r, cy - r), (cx + r, cy + r)]);
            }
        }
    }
    match bbox(edge.into_iter()) {
        Some((a, b, c, e)) => d.add("Board size", format!("{} × {}", mm(c - a), mm(e - b))),
        None => d.bad("No board outline: nothing is drawn on the Edge.Cuts layer, so a fab cannot cut the board."),
    }
    let fps: Vec<&Sx> = root.items().iter().filter(|x| x.head() == "footprint" || x.head() == "module").collect();
    let refs: Vec<String> = fps.iter().map(|f| f.prop("Reference")).collect();
    let top = fps.iter().filter(|f| f.find("layer").is_some_and(|l| l.atom(1) == "F.Cu")).count();
    d.add("Footprints", format!("{} ({top} on top, {} on bottom)", fps.len(), fps.len() - top));
    d.add("Footprint kinds", tally(fps.iter().map(|f| f.atom(1).rsplit(':').next().unwrap_or("").to_string()), 12));
    let mut seen = HashSet::new();
    let dup: Vec<String> = refs.iter().filter(|r| !r.is_empty() && !seen.insert(*r)).cloned().collect();
    if !dup.is_empty() {
        d.bad(format!("Duplicate references: {}.", some(&dup, 10)));
    }
    let unnamed: Vec<String> = refs.iter().filter(|r| r.ends_with('?')).cloned().collect();
    if !unnamed.is_empty() {
        d.bad(format!("Parts not annotated (reference ends in ?): {}.", some(&unnamed, 10)));
    }
    let novalue: Vec<String> = fps.iter().filter(|f| matches!(f.prop("Value").as_str(), "" | "~")).map(|f| f.prop("Reference")).collect();
    if !novalue.is_empty() {
        d.add("Footprints with no value", some(&novalue, 10));
    }
    // Pads per net, to find nets that join pads but have no copper at all.
    let mut pads: HashMap<String, usize> = HashMap::new();
    let mut smallest_pad = f64::MAX;
    for f in &fps {
        for p in f.all("pad") {
            let n = net_name(p, &names);
            if !n.is_empty() && !n.starts_with("unconnected-") {
                *pads.entry(n).or_default() += 1;
            }
            if let (Some(w), Some(h)) = (p.at("size", 1), p.at("size", 2)) {
                smallest_pad = smallest_pad.min(w.min(h));
            }
        }
    }
    if smallest_pad < f64::MAX {
        d.add("Smallest pad side", mm(smallest_pad));
    }
    d.add("Nets", format!("{} (power-looking: {})", names.values().filter(|n| !n.is_empty()).count(), some(&names.values().filter(|n| is_power(n)).cloned().collect::<Vec<_>>(), 8)));
    let tracks: Vec<&Sx> = root.items().iter().filter(|x| x.head() == "segment" || x.head() == "arc").collect();
    let widths: Vec<f64> = tracks.iter().filter_map(|t| t.at("width", 1)).collect();
    let mut routed: HashSet<String> = tracks.iter().map(|t| net_name(t, &names)).collect();
    if widths.is_empty() {
        d.add("Tracks", "none");
    } else {
        let mut w = widths.clone();
        w.sort_by(f64::total_cmp);
        w.dedup();
        d.add("Tracks", format!("{} pieces; widths used: {}", tracks.len(), w.iter().take(8).map(|x| mm(*x)).collect::<Vec<_>>().join(", ")));
    }
    // The narrowest track on each power net carries all of its current.
    let mut power: Vec<(String, f64)> = Vec::new();
    for t in &tracks {
        let (n, Some(w)) = (net_name(t, &names), t.at("width", 1)) else { continue };
        if !is_power(&n) { continue }
        match power.iter_mut().find(|(x, _)| *x == n) {
            Some(e) => e.1 = e.1.min(w),
            None => power.push((n, w)),
        }
    }
    if !power.is_empty() {
        d.add("Narrowest track on power nets", power.iter().map(|(n, w)| format!("{n} {}", mm(*w))).collect::<Vec<_>>().join(", "));
    }
    let vias: Vec<&Sx> = root.all("via").collect();
    if !vias.is_empty() {
        let size = vias.iter().filter_map(|v| v.at("size", 1)).fold(f64::MAX, f64::min);
        let drill = vias.iter().filter_map(|v| v.at("drill", 1)).fold(f64::MAX, f64::min);
        d.add("Vias", format!("{}; smallest {} with {} drill", vias.len(), mm(size), mm(drill)));
    }
    routed.extend(vias.iter().map(|v| net_name(v, &names)));
    let zones: Vec<String> = root.all("zone").map(|z| {
        let n = z.find("net_name").map(|n| n.atom(1).to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| net_name(z, &names));
        routed.insert(n.clone());
        let layer = z.find("layer").map(|l| l.atom(1).to_string()).or_else(|| z.find("layers").map(|l| l.items()[1..].iter().map(|x| match x { Sx::A(s) => s.clone(), _ => String::new() }).collect::<Vec<_>>().join("+"))).unwrap_or_default();
        format!("{} on {layer}", if n.is_empty() { "no net".into() } else { n })
    }).collect();
    if !zones.is_empty() {
        d.add("Copper zones (pours)", some(&zones, 8));
    }
    let mut open: Vec<String> = pads.iter().filter(|(n, c)| **c >= 2 && !routed.contains(*n)).map(|(n, _)| n.clone()).collect();
    open.sort();
    if !open.is_empty() {
        d.bad(format!("Nets that join pads but have no track, via or zone at all: {}.", some(&open, 10)));
    }
    d.add("Not in this file", "Clearance and width rules live in the .kicad_pro file; partly routed nets need KiCad's DRC.");
    Ok(())
}
fn kicad_sch(s: &str, d: &mut Facts) -> Result<()> {
    let root = sexpr(s).filter(|r| r.head() == "kicad_sch").ok_or_else(|| Error::bad("This is not a KiCad schematic file."))?;
    d.format = "KiCad schematic (.kicad_sch)".into();
    d.add("KiCad file version", root.find("version").map_or("", |v| v.atom(1)).to_string());
    let syms: Vec<&Sx> = root.all("symbol").collect();
    let (power, parts): (Vec<&Sx>, Vec<&Sx>) = syms.iter().partition(|x| x.find("lib_id").is_some_and(|l| l.atom(1).starts_with("power:")));
    d.add("Parts", format!("{} ({})", parts.len(), tally(parts.iter().map(|p| p.find("lib_id").map_or("", |l| l.atom(1)).to_string()), 10)));
    d.add("Power symbols", tally(power.iter().map(|p| p.prop("Value")), 10));
    let unit = |p: &Sx| p.at("unit", 1).unwrap_or(1.) as i64;
    let mut seen = HashSet::new();
    let dup: Vec<String> = parts.iter().filter(|p| !p.prop("Reference").ends_with('?') && !seen.insert((p.prop("Reference"), unit(p)))).map(|p| p.prop("Reference")).collect();
    if !dup.is_empty() {
        d.bad(format!("Duplicate references: {}.", some(&dup, 10)));
    }
    let unnamed: Vec<String> = parts.iter().map(|p| p.prop("Reference")).filter(|r| r.ends_with('?')).collect();
    if !unnamed.is_empty() {
        d.bad(format!("{} parts are not annotated yet (reference ends in ?): {}.", unnamed.len(), some(&unnamed, 8)));
    }
    let nofp: Vec<String> = parts.iter().filter(|p| p.prop("Footprint").is_empty()).map(|p| p.prop("Reference")).collect();
    if !nofp.is_empty() {
        d.bad(format!("Parts with no footprint, so they will be missing from the board: {}.", some(&nofp, 10)));
    }
    let novalue: Vec<String> = parts.iter().filter(|p| matches!(p.prop("Value").as_str(), "" | "~")).map(|p| p.prop("Reference")).collect();
    if !novalue.is_empty() {
        d.add("Parts with no value", some(&novalue, 10));
    }
    let dnp = parts.iter().filter(|p| p.find("dnp").is_some_and(|x| x.atom(1) == "yes")).count();
    if dnp > 0 {
        d.add("Marked do-not-populate", dnp.to_string());
    }
    let count = |k: &str| root.all(k).count();
    d.add("Wiring", format!("{} wires, {} junctions, {} no-connect flags, {} buses", count("wire"), count("junction"), count("no_connect"), count("bus")));
    d.add("Labels", format!("{} local, {} global ({}), {} hierarchical", count("label"), count("global_label"),
        some(&root.all("global_label").map(|l| l.atom(1).to_string()).collect::<HashSet<_>>().into_iter().collect::<Vec<_>>(), 8), count("hierarchical_label")));
    d.add("Sub-sheets", count("sheet").to_string());
    d.add("Not in this file", "Unconnected pins need KiCad's ERC; the pin positions are not read here.");
    Ok(())
}

// ---------- STL ----------
type Tri = [[f32; 3]; 3];
fn stl(data: &[u8], d: &mut Facts) -> Result<()> {
    let binary = data.len() >= 84 && 84 + 50 * u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize == data.len();
    let tris: Vec<Tri> = if binary {
        d.format = "STL mesh (binary)".into();
        data[84..].chunks_exact(50).map(|c| {
            let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
            [[f(12), f(16), f(20)], [f(24), f(28), f(32)], [f(36), f(40), f(44)]]
        }).collect()
    } else if data.trim_ascii_start().starts_with(b"solid") {
        d.format = "STL mesh (text)".into();
        let s = String::from_utf8_lossy(data);
        let v: Vec<[f32; 3]> = s.split("vertex").skip(1).filter_map(|p| {
            let mut w = p.split_whitespace().map(|x| x.parse::<f32>());
            Some([w.next()?.ok()?, w.next()?.ok()?, w.next()?.ok()?])
        }).collect();
        v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
    } else {
        return Err(Error::bad("This is not an STL file."));
    };
    if tris.is_empty() {
        return Err(Error::bad("This STL file has no triangles."));
    }
    let m = mesh(&tris);
    d.add("Triangles", tris.len().to_string());
    d.add("Size (STL has no units; read as mm)", format!("{} × {} × {}", mm(m.size[0]), mm(m.size[1]), mm(m.size[2])));
    d.add("Volume", format!("{:.2} cm³", m.volume.abs() / 1000.));
    d.add("Surface area", format!("{:.2} cm²", m.area / 100.));
    d.add("Separate parts (shells)", m.shells.to_string());
    d.add("Open edges", m.open.to_string());
    d.add("Edges shared by more than 2 faces", m.non_manifold.to_string());
    d.add("Edges with faces facing opposite ways", m.flipped.to_string());
    d.add("Zero-area triangles", m.degenerate.to_string());
    if m.open > 0 {
        d.bad(format!("Not watertight: {} open edges (holes in the surface). Slicers may fill them wrongly or fail.", m.open));
    }
    if m.non_manifold > 0 {
        d.bad(format!("{} edges are shared by more than two faces (non-manifold).", m.non_manifold));
    }
    if m.flipped > 0 {
        d.bad(format!("{} edges join faces whose normals disagree: some faces are flipped.", m.flipped));
    }
    if m.volume < 0. {
        d.bad("The whole mesh is inside out: its faces point inwards.");
    }
    let big = m.size.iter().cloned().fold(0., f64::max);
    if big < 2. {
        d.bad(format!("The largest side is only {}: it was likely exported in metres or inches, not mm.", mm(big)));
    }
    Ok(())
}
struct Mesh {
    size: [f64; 3],
    volume: f64,
    area: f64,
    shells: usize,
    open: usize,
    non_manifold: usize,
    flipped: usize,
    degenerate: usize,
}
fn mesh(tris: &[Tri]) -> Mesh {
    let mut ids: HashMap<[u32; 3], u32> = HashMap::new();
    let mut id = |v: [f32; 3]| -> u32 {
        // -0.0 and 0.0 are the same point.
        let k = v.map(|x| if x == 0. { 0 } else { x.to_bits() });
        let n = ids.len() as u32;
        *ids.entry(k).or_insert(n)
    };
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut volume, mut area, mut degenerate) = (0., 0., 0);
    let mut edges: HashMap<(u32, u32), (u32, i32)> = HashMap::new();
    let mut faces = Vec::with_capacity(tris.len());
    for t in tris {
        let p = t.map(|v| v.map(f64::from));
        for v in &p {
            for k in 0..3 { lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]); }
        }
        let (a, b) = (sub(p[1], p[0]), sub(p[2], p[0]));
        let c = cross(a, b);
        let ar = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() / 2.;
        if ar < 1e-12 { degenerate += 1 }
        area += ar;
        volume += dot(p[0], cross(p[1], p[2])) / 6.;
        let f = t.map(&mut id);
        for (x, y) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            let e = edges.entry((x.min(y), x.max(y))).or_default();
            e.0 += 1;
            e.1 += if x < y { 1 } else { -1 };
        }
        faces.push(f);
    }
    // Shells: points joined through faces.
    let mut up: Vec<u32> = (0..ids.len() as u32).collect();
    fn top(up: &mut [u32], mut x: u32) -> u32 {
        while up[x as usize] != x { up[x as usize] = up[up[x as usize] as usize]; x = up[x as usize]; }
        x
    }
    for f in &faces {
        for k in 1..3 {
            let (a, b) = (top(&mut up, f[0]), top(&mut up, f[k]));
            up[a as usize] = b;
        }
    }
    let shells = (0..ids.len() as u32).filter(|&x| top(&mut up, x) == x).count();
    Mesh {
        size: [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
        volume,
        area,
        shells,
        open: edges.values().filter(|e| e.0 == 1).count(),
        non_manifold: edges.values().filter(|e| e.0 > 2).count(),
        flipped: edges.values().filter(|e| e.0 == 2 && e.1 != 0).count(),
        degenerate,
    }
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ---------- FreeCAD ----------
fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}
fn freecad(data: &[u8], d: &mut Facts) -> Result<()> {
    let files = unzip(data)?;
    let xml = files.iter().find(|(n, _)| n == "Document.xml").map(|(_, s)| s.as_str()).ok_or_else(|| Error::bad("This .FCStd file has no Document.xml inside."))?;
    d.format = "FreeCAD document (.FCStd)".into();
    let kinds: Vec<(String, String)> = regex(r#"<Object type="([^"]+)" name="([^"]+)""#)
        .captures_iter(xml).map(|c| (c[2].to_string(), c[1].to_string())).collect();
    d.add("Objects", format!("{} ({})", kinds.len(), tally(kinds.iter().map(|(_, t)| t.clone()), 12)));
    let data_at = xml.find("<ObjectData").unwrap_or(0);
    let starts: Vec<(usize, String)> = regex(r#"<Object name="([^"]+)""#)
        .captures_iter(&xml[data_at..]).map(|c| (data_at + c.get(0).unwrap().start(), c[1].to_string())).collect();
    let prop = regex(r#"<Property name="(\w+)" type="App::Property(?:Length|Distance|Angle|Float|FloatConstraint|Integer|IntegerConstraint|Bool|Percent|Quantity|QuantityConstraint)"[^>]*>\s*<\w+ value="([^"]*)""#);
    let label = regex(r#"<Property name="Label" type="App::PropertyString"[^>]*>\s*<String value="([^"]*)""#);
    let count = |s: &str, tag: &str| regex::Regex::new(&format!(r#"<{tag} count="(\d+)""#)).unwrap().captures(s).map_or(0, |c| c[1].parse::<usize>().unwrap_or(0));
    let expr = regex(r#"<Expression path="([^"]+)" expression="([^"]*)""#);
    const KEEP: [&str; 18] = ["Length", "Length2", "Width", "Height", "Radius", "Radius1", "Radius2", "Diameter", "Depth", "Angle", "Size", "Size2", "Thickness", "Offset", "Occurrences", "Reversed", "Midplane", "Value"];
    let (mut lines, mut loose, mut exprs) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (at, name)) in starts.iter().enumerate() {
        let body = &xml[*at..starts.get(i + 1).map_or(xml.len(), |n| n.0)];
        let kind = kinds.iter().find(|(n, _)| n == name).map_or("", |(_, t)| t.as_str());
        let shown = label.captures(body).map_or(name.clone(), |c| unescape(&c[1]));
        let mut parts: Vec<String> = prop.captures_iter(body).filter(|c| KEEP.contains(&&c[1])).take(10).map(|c| format!("{}={}", &c[1], &c[2])).collect();
        if kind.starts_with("Sketcher::SketchObject") {
            let (cons, geo) = (count(body, "ConstraintList"), count(body, "GeometryList"));
            parts.push(format!("{geo} shapes, {cons} constraints"));
            if geo > 0 && cons == 0 {
                loose.push(shown.clone());
            }
        }
        exprs.extend(expr.captures_iter(body).map(|c| format!("{shown}.{} = {}", &c[1], unescape(&c[2]))));
        if !parts.is_empty() && lines.len() < 60 {
            lines.push(format!("{shown} ({}): {}", kind.rsplit("::").next().unwrap_or(kind), parts.join(", ")));
        }
    }
    for l in &lines {
        d.facts.push(("Feature".into(), cap(l, 400)));
    }
    if !exprs.is_empty() {
        d.add("Values driven by expressions", some(&exprs, 12));
    }
    let cells: Vec<String> = regex(r#"<Cell address="(\w+)" content="([^"]*)"[^>]*?alias="([^"]+)""#)
        .captures_iter(xml).map(|c| format!("{} = {}", &c[3], unescape(&c[2]))).collect();
    if !cells.is_empty() {
        d.add("Named spreadsheet values", some(&cells, 20));
    }
    if !loose.is_empty() {
        d.bad(format!("Sketches with shapes but no constraints, so their sizes can drift: {}.", some(&loose, 8)));
    }
    d.add("Not in this file", "Whether a sketch is fully constrained and whether a feature failed show only in FreeCAD itself.");
    Ok(())
}

// ---------- DXF ----------
fn dxf(s: &str, d: &mut Facts) -> Result<()> {
    if s.starts_with("AutoCAD Binary DXF") {
        return Err(Error::bad("This is a binary DXF. Save it as an ASCII DXF and upload that."));
    }
    let lines: Vec<&str> = s.lines().map(str::trim).collect();
    let pairs: Vec<(i32, &str)> = lines.chunks_exact(2).filter_map(|p| Some((p[0].parse().ok()?, p[1]))).collect();
    if !pairs.contains(&(0, "SECTION")) {
        return Err(Error::bad("This is not a DXF file."));
    }
    d.format = "DXF drawing".into();
    let (mut section, mut var, mut table) = ("", "", "");
    let (mut units, mut version) = (None, "");
    let (mut layers, mut kinds, mut on) = (Vec::new(), Vec::new(), Vec::new());
    let (mut pts, mut open_poly, mut lines_seen, mut doubled) = (Vec::new(), 0, HashSet::new(), 0);
    let mut cur: Option<(String, String, i64, Vec<f64>)> = None; // kind, layer, flags, coordinates
    let mut finish = |cur: &mut Option<(String, String, i64, Vec<f64>)>, kinds: &mut Vec<String>, on: &mut Vec<String>| {
        let Some((k, layer, flags, c)) = cur.take() else { return };
        if k == "LWPOLYLINE" && flags & 1 == 0 { open_poly += 1 }
        if k == "LINE" && c.len() >= 4 {
            let r = |x: f64| (x * 1000.).round() as i64;
            let (a, b) = ((r(c[0]), r(c[1])), (r(c[2]), r(c[3])));
            if !lines_seen.insert((a.min(b), a.max(b))) { doubled += 1 }
        }
        kinds.push(k);
        on.push(if layer.is_empty() { "0".into() } else { layer });
    };
    for (i, &(code, v)) in pairs.iter().enumerate() {
        if code == 0 && section == "ENTITIES" {
            finish(&mut cur, &mut kinds, &mut on);
        }
        match (code, section) {
            (0, _) if v == "SECTION" => section = pairs.get(i + 1).map_or("", |p| p.1),
            (0, _) if v == "ENDSEC" => section = "",
            (9, "HEADER") => var = v,
            (70, "HEADER") if var == "$INSUNITS" => units = v.parse::<i64>().ok(),
            (1, "HEADER") if var == "$ACADVER" => version = v,
            (0, "TABLES") if v == "TABLE" => table = pairs.get(i + 1).map_or("", |p| p.1),
            (2, "TABLES") if table == "LAYER" && pairs[i - 1] != (0, "TABLE") => layers.push(v.to_string()),
            (0, "ENTITIES") if v != "ENDSEC" => cur = Some((v.to_string(), String::new(), 0, Vec::new())),
            (8, "ENTITIES") => { if let Some(c) = cur.as_mut() { c.1 = v.into() } }
            (70, "ENTITIES") => { if let Some(c) = cur.as_mut() { c.2 = v.parse().unwrap_or(0) } }
            (10 | 20 | 11 | 21, "ENTITIES") => {
                if let (Some(c), Ok(x)) = (cur.as_mut(), v.parse::<f64>()) {
                    c.3.push(x);
                    if code == 20 || code == 21 { if let Some(px) = c.3.get(c.3.len() - 2) { pts.push((*px, x)) } }
                }
            }
            _ => {}
        }
    }
    finish(&mut cur, &mut kinds, &mut on);
    let unit = match units { Some(1) => "inches", Some(2) => "feet", Some(4) => "mm", Some(5) => "cm", Some(6) => "metres", Some(0) | None => "", Some(_) => "other" };
    d.add("DXF version", version);
    match unit {
        "" => { d.add("Units", "not set"); d.bad("Units are not set ($INSUNITS): laser, CNC or CAD software may guess the wrong scale."); }
        u => d.add("Units", u),
    }
    if let Some((a, b, c, e)) = bbox(pts.into_iter()) {
        d.add("Drawing extents", format!("{:.3} × {:.3} {}", c - a, e - b, if unit.is_empty() { "units" } else { unit }));
    }
    d.add("Layers", format!("{} ({})", layers.len(), some(&layers, 15)));
    d.add("Entities", format!("{} ({})", kinds.len(), tally(kinds.iter().cloned(), 12)));
    d.add("Entities per layer", tally(on.into_iter(), 12));
    if open_poly > 0 {
        d.add("Open polylines", open_poly.to_string());
    }
    if doubled > 0 {
        d.bad(format!("{doubled} lines lie exactly on top of another line: a laser or cutter would cut them twice."));
    }
    if kinds.is_empty() {
        d.bad("The drawing has no entities.");
    }
    Ok(())
}

// ---------- Gerber and Excellon drill ----------
fn unzip(data: &[u8]) -> Result<Vec<(String, String)>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| Error::bad("This zip file could not be opened."))?;
    let mut out = Vec::new();
    let mut total = 0u64;
    for i in 0..z.len().min(200) {
        let Ok(mut f) = z.by_index(i) else { continue };
        if f.is_dir() { continue }
        let name = f.name().unwrap_or_default().rsplit('/').next().unwrap_or("").to_string();
        // Bounded reads, so a zip bomb cannot fill memory.
        let mut buf = Vec::new();
        (&mut f).take(DESIGN_MAX as u64 + 1).read_to_end(&mut buf)?;
        total += buf.len() as u64;
        if total > 4 * DESIGN_MAX as u64 {
            return Err(Error::bad("This zip unpacks to more than 160 MB."));
        }
        out.push((name, String::from_utf8_lossy(&buf).into_owned()));
    }
    Ok(out)
}
fn is_drill(name: &str, s: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".drl") || n.ends_with(".xln") || n.ends_with(".exc") || s.trim_start().starts_with("M48")
}
fn is_fab(name: &str, s: &str) -> bool {
    is_drill(name, s) || s.contains("%FS") || s.contains("%MO")
}
fn layer_of(name: &str, s: &str) -> String {
    if let Some(c) = regex(r"TF\.FileFunction,([^*%]*)").captures(s) {
        let f: Vec<&str> = c[1].split(',').collect();
        let side = |i: usize| match f.get(i).copied() { Some("Top") => "Top ", Some("Bot") => "Bottom ", _ => "" };
        return match f[0] {
            "Copper" => match f.get(2).copied() { Some("Top") => "Top copper".into(), Some("Bot") => "Bottom copper".into(), _ => format!("Inner copper {}", f.get(1).unwrap_or(&"").trim_start_matches('L')) },
            "Soldermask" => format!("{}mask", side(1)),
            "Legend" => format!("{}silkscreen", side(1)),
            "Paste" => format!("{}paste", side(1)),
            "Profile" => "Outline".into(),
            o => o.to_string(),
        };
    }
    let n = name.to_lowercase();
    let ext = n.rsplit('.').next().unwrap_or("");
    let has = |k: &str| n.contains(k);
    match ext {
        "gtl" => "Top copper", "gbl" => "Bottom copper", "gts" => "Top mask", "gbs" => "Bottom mask", "gto" => "Top silkscreen",
        "gbo" => "Bottom silkscreen", "gtp" => "Top paste", "gbp" => "Bottom paste", "gko" | "gm1" | "gml" => "Outline",
        _ if has("f_cu") || has("f.cu") => "Top copper", _ if has("b_cu") || has("b.cu") => "Bottom copper",
        _ if has("edge_cuts") || has("edge.cuts") || has("outline") => "Outline",
        _ if has("f_mask") => "Top mask", _ if has("b_mask") => "Bottom mask", _ if has("f_silk") => "Top silkscreen",
        _ if has("b_silk") => "Bottom silkscreen", _ if has("f_paste") => "Top paste", _ if has("b_paste") => "Bottom paste",
        _ if matches(r"^g\d+$", ext) || matches(r"in\d+_cu", &n) => "Inner copper",
        _ => "Unknown layer",
    }.into()
}
struct Gerber {
    layer: String,
    inch: bool,
    apertures: Vec<f64>,
    flashes: usize,
    draws: usize,
    bounds: Option<(f64, f64, f64, f64)>,
}
fn gerber(name: &str, s: &str) -> Gerber {
    let inch = s.contains("%MOIN");
    let scale = if inch { 25.4 } else { 1. };
    let dec = regex(r"%FS[LT]?[AI]?X\d(\d)").captures(s).and_then(|c| c[1].parse::<i32>().ok()).unwrap_or(6);
    let apertures = regex(r"%ADD\d+[A-Za-z_]+,([\d.]+)").captures_iter(s).filter_map(|c| c[1].parse::<f64>().ok().map(|v| v * scale)).collect();
    let coord = regex(r"([XY])(-?\d+)");
    let (mut x, mut y, mut op) = (0., 0., 2);
    let (mut flashes, mut draws, mut pts) = (0, 0, Vec::new());
    for st in s.split('*') {
        let st = st.trim();
        if st.starts_with('%') || st.starts_with("G04") { continue }
        let (mut moved, from) = (false, (x, y));
        for c in coord.captures_iter(st) {
            let v = c[2].parse::<f64>().unwrap_or(0.) / 10f64.powi(dec) * scale;
            if &c[1] == "X" { x = v } else { y = v }
            moved = true;
        }
        if st.contains("D01") { op = 1 } else if st.contains("D02") { op = 2 } else if st.contains("D03") { op = 3 }
        if moved || st.contains("D03") {
            match op { 1 => draws += 1, 3 => flashes += 1, _ => {} }
            // A draw covers where it started as well as where it ends.
            if op == 1 { pts.push(from) }
            if op != 2 { pts.push((x, y)) }
        }
    }
    Gerber { layer: layer_of(name, s), inch, apertures, flashes, draws, bounds: bbox(pts.into_iter()) }
}
// Tools (number, diameter in mm) and hits per tool.
fn drill(s: &str) -> (bool, Vec<(f64, usize)>) {
    let inch = s.contains("INCH");
    let scale = if inch { 25.4 } else { 1. };
    let def = regex(r"^T(\d+)(?:F\d+S\d+)?C([\d.]+)");
    let pick = regex(r"^T(\d+)\s*$");
    let mut tools: Vec<(u32, f64, usize)> = Vec::new();
    let mut cur = None;
    for l in s.lines().map(str::trim) {
        if let Some(c) = def.captures(l) {
            let n = c[1].parse().unwrap_or(0);
            if !tools.iter().any(|t| t.0 == n) { tools.push((n, c[2].parse::<f64>().unwrap_or(0.) * scale, 0)) }
        } else if let Some(c) = pick.captures(l) {
            cur = c[1].parse::<u32>().ok();
        } else if l.starts_with('X') || l.starts_with('Y') {
            if let Some(t) = tools.iter_mut().find(|t| Some(t.0) == cur) { t.2 += 1 }
        }
    }
    (inch, tools.into_iter().map(|t| (t.1, t.2)).collect())
}
fn fab(files: Vec<(String, String)>, d: &mut Facts) -> Result<()> {
    let (mut layers, mut holes, mut skipped, mut units) = (Vec::<Gerber>::new(), Vec::<(f64, usize, bool)>::new(), 0, HashSet::new());
    for (name, s) in &files {
        if is_drill(name, s) {
            let (inch, tools) = drill(s);
            units.insert(inch);
            let np = name.to_lowercase().contains("npth") || s.contains("NonPlated");
            holes.extend(tools.into_iter().map(|(dia, n)| (dia, n, np)));
            d.facts.push(("File".into(), format!("{name}: drill, {}", if inch { "inches" } else { "mm" })));
        } else if s.contains("%FS") || s.contains("%MO") {
            let g = gerber(name, s);
            units.insert(g.inch);
            d.facts.push(("File".into(), format!("{name}: {}, {} draws, {} flashes", g.layer, g.draws, g.flashes)));
            layers.push(g);
        } else {
            skipped += 1;
        }
    }
    if layers.is_empty() && holes.is_empty() {
        return Err(Error::bad("No Gerber or drill files were found."));
    }
    d.format = if files.len() > 1 { "Fab files (Gerber + drill)".into() } else if holes.is_empty() { "Gerber file".into() } else { "Excellon drill file".into() };
    if skipped > 0 {
        d.add("Other files skipped", skipped.to_string());
    }
    let has = |k: &str| layers.iter().any(|l| l.layer.contains(k));
    let copper = layers.iter().filter(|l| l.layer.contains("copper")).count();
    if !layers.is_empty() {
        d.add("Copper layers", copper.to_string());
        let outline = layers.iter().find(|l| l.layer == "Outline").and_then(|l| l.bounds)
            .or_else(|| bbox(layers.iter().filter_map(|l| l.bounds).flat_map(|(a, b, c, e)| [(a, b), (c, e)])));
        if let Some((a, b, c, e)) = outline {
            d.add(if has("Outline") { "Board size (from the outline)" } else { "Size of the artwork" }, format!("{} × {}", mm(c - a), mm(e - b)));
        }
        let ap = layers.iter().filter(|l| l.layer.contains("copper")).flat_map(|l| l.apertures.iter().cloned()).filter(|v| *v > 0.).fold(f64::MAX, f64::min);
        if ap < f64::MAX {
            d.add("Smallest copper aperture (thinnest line or pad)", mm(ap));
        }
    }
    if !holes.is_empty() {
        let mut t = holes.clone();
        t.sort_by(|a, b| a.0.total_cmp(&b.0));
        d.add("Holes", format!("{} in {} sizes", holes.iter().map(|h| h.1).sum::<usize>(), holes.len()));
        d.add("Drill sizes", t.iter().map(|(dia, n, np)| format!("{} ×{n}{}", mm(*dia), if *np { " (not plated)" } else { "" })).collect::<Vec<_>>().join(", "));
    }
    if units.len() > 1 {
        d.add("Units", "mixed: some files in mm, some in inches");
    }
    if files.len() > 1 {
        if !has("Outline") { d.bad("No board outline file (Edge.Cuts / .GKO): the fab cannot know the board shape.") }
        if holes.is_empty() { d.bad("No drill file: plated holes and vias would not be drilled.") }
        if copper == 0 { d.bad("No copper layer files.") }
        if copper > 0 && !has("mask") { d.bad("No solder mask files: the board would be made without mask, or the fab will ask.") }
    }
    if let Some(l) = layers.iter().find(|l| l.draws + l.flashes == 0 && l.layer != "Unknown layer") {
        d.bad(format!("{} is empty.", l.layer));
    }
    Ok(())
}
