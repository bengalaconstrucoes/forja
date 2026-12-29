// Plano de cortes de tubos (tubo redondo, metalon, barra) e moldes desenvolvidos em PNG.
//
// Usa a mesma deteccao de juntas que o `scene.rs` aplica ao cortar os tubos:
// - junta em L (ponta com ponta, ate 3 mm): esquadria (miter); o angulo do corte em
//   relacao a secao reta e metade do angulo entre os dois tubos (canto de 90 graus -> 45 graus);
// - junta em T (ponta encostando no meio de outro tubo): sela (cope/fishmouth) com
//   recuo igual ao raio/dimensao transversal do tubo de referencia;
// - sem junta: corte reto (90 graus).
//
// O plano tambem alimenta o BOM de tubos do relatorio e o comando `forja cortes`
// (RPC `cortes_tubos`, ferramenta MCP `forja_pipe_cuts`).
use crate::geom;
use crate::render;
use crate::scene::{MirrorSpec, Part, Scene};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

const TOL_JUNTA: f64 = 3.0;

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn num_txt(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

fn eh_tubo(p: &Part) -> bool {
    matches!(
        p.shape.trim().to_lowercase().as_str(),
        "tube" | "tubo" | "metalon" | "barra"
    )
}

#[derive(Clone)]
struct Perfil {
    redondo: bool,
    r: f64,
    hx: f64,
    hy: f64,
    r_max: f64,
    r_cross: f64,
}

fn perfil_geom(p: &Part) -> Perfil {
    if let Some(sz) = &p.size {
        if sz.len() >= 2 {
            let hx = sz[0] * 0.5;
            let hy = sz[1] * 0.5;
            return Perfil {
                redondo: false,
                r: 0.0,
                hx,
                hy,
                r_max: (hx * hx + hy * hy).sqrt(),
                r_cross: hx.max(hy),
            };
        }
    }
    let r = p.radius.unwrap_or(10.0);
    Perfil {
        redondo: true,
        r,
        hx: r,
        hy: r,
        r_max: r,
        r_cross: r,
    }
}

/// Texto do perfil para BOM/plano: "tubo Ø20x2 mm", "metalon 40x40x2 mm", "barra Ø10 mm".
pub fn perfil_tubo(p: &Part) -> String {
    if let Some(sz) = &p.size {
        if sz.len() >= 2 {
            if let Some(t) = p.thickness {
                return format!("metalon {}x{}x{} mm", num_txt(sz[0]), num_txt(sz[1]), num_txt(t));
            }
            return format!("barra {}x{} mm", num_txt(sz[0]), num_txt(sz[1]));
        }
    }
    if let Some(r) = p.radius {
        let dia = r * 2.0;
        if let Some(t) = p.thickness {
            return format!("tubo Ø{}x{} mm", num_txt(dia), num_txt(t));
        }
        if let Some(ri) = p.inner_radius {
            return format!("tubo Ø{}x{} mm", num_txt(dia), num_txt(r - ri));
        }
        return format!("barra Ø{} mm", num_txt(dia));
    }
    "tubo".into()
}

fn eixo_idx(s: &str) -> usize {
    match s.trim().to_lowercase().as_str() {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => 0,
    }
}

fn refletir_pt(mut pt: [f64; 3], m: &MirrorSpec) -> Vec<[f64; 3]> {
    let mut out = vec![pt];
    let planos: Vec<(usize, f64)> = match m {
        MirrorSpec::Eixo(s) => vec![(eixo_idx(s), 0.0)],
        MirrorSpec::Eixos(v) => v.iter().map(|s| (eixo_idx(s), 0.0)).collect(),
        MirrorSpec::Plano { axis, plane } => vec![(eixo_idx(axis), *plane)],
    };
    for (eixo, plano) in planos {
        let cur = out.clone();
        for c in cur {
            let mut r = c;
            r[eixo] = 2.0 * plano - r[eixo];
            let _ = &mut pt;
            out.push(r);
        }
    }
    out
}

struct Tubo {
    nome: String,
    perfil: Perfil,
    perfil_txt: String,
    material: String,
    from: [f64; 3],
    to: [f64; 3],
}

fn dist_ponto_seg3(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let ab = geom::sub(b, a);
    let l2 = geom::dot(ab, ab);
    if l2 < 1e-12 {
        return (geom::norm(geom::sub(p, a)), 0.0);
    }
    let t = (geom::dot(geom::sub(p, a), ab) / l2).clamp(0.0, 1.0);
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    (geom::norm(geom::sub(p, proj)), t)
}

/// Coleta os segmentos de tubo que recebem auto-juntas (mesmas condicoes do `scene::avaliar`),
/// ja expandindo `mirror`.
fn segmentos(cena: &Scene) -> Vec<Tubo> {
    let mat_cena = cena
        .esforco
        .as_ref()
        .and_then(|e| e.material.clone())
        .unwrap_or_else(|| "pla".to_string());
    let mut out = Vec::new();
    for (pi, p) in cena.parts.iter().enumerate() {
        let op = p.op.trim().to_lowercase();
        if !(op.is_empty() || op == "add") {
            continue;
        }
        if !eh_tubo(p)
            || !p.visible.unwrap_or(true)
            || p.path.is_some()
            || p.array.is_some()
            || p.anchor.is_some()
            || p.rotate.is_some()
            || p.at.is_some()
            || p.scale.is_some()
            || p.subdivide.is_some()
            || p.shell.is_some()
        {
            continue;
        }
        let (Some(a), Some(b)) = (p.from, p.to) else {
            continue;
        };
        let base_nome = if p.name.trim().is_empty() {
            format!("peca_{}", pi + 1)
        } else {
            p.name.trim().to_string()
        };
        let pares: Vec<([f64; 3], [f64; 3])> = match &p.mirror {
            Some(m) => {
                let fa = refletir_pt(a, m);
                let tb = refletir_pt(b, m);
                (0..fa.len().min(tb.len()))
                    .map(|k| (fa[k], tb[k]))
                    .collect()
            }
            None => vec![(a, b)],
        };
        let perfil = perfil_geom(p);
        let perfil_txt = perfil_tubo(p);
        let material = p.material.clone().unwrap_or_else(|| mat_cena.clone());
        for (k, (fa, tb)) in pares.into_iter().enumerate() {
            if geom::norm(geom::sub(tb, fa)) < 1e-6 {
                continue;
            }
            let nome = if k == 0 {
                base_nome.clone()
            } else {
                format!("{}_{}", base_nome, k + 1)
            };
            out.push(Tubo {
                nome,
                perfil: perfil.clone(),
                perfil_txt: perfil_txt.clone(),
                material: material.clone(),
                from: fa,
                to: tb,
            });
        }
    }
    out
}

#[derive(Clone)]
struct CortePonta {
    tipo: &'static str, // "square" | "miter" | "cope"
    angulo_graus: Option<f64>,
    recuo_mm: f64,
    ref_nome: Option<String>,
    ref_perfil: Option<String>,
    ref_redondo: bool,
    ref_r: f64,
}

impl CortePonta {
    fn reta() -> Self {
        CortePonta {
            tipo: "square",
            angulo_graus: None,
            recuo_mm: 0.0,
            ref_nome: None,
            ref_perfil: None,
            ref_redondo: true,
            ref_r: 0.0,
        }
    }
}

fn classificar_ponta(tubos: &[Tubo], i: usize, ei: usize) -> CortePonta {
    let si = &tubos[i];
    let dir_i = geom::normalize(geom::sub(si.to, si.from));
    let len_i = geom::norm(geom::sub(si.to, si.from));
    let (ep, d_in) = if ei == 0 {
        (si.from, dir_i)
    } else {
        (si.to, [-dir_i[0], -dir_i[1], -dir_i[2]])
    };
    // 1) Junta em L: ponta com ponta -> esquadria.
    for (j, sj) in tubos.iter().enumerate() {
        if i == j {
            continue;
        }
        let dir_j = geom::normalize(geom::sub(sj.to, sj.from));
        let cand = [
            (sj.from, dir_j),
            (sj.to, [-dir_j[0], -dir_j[1], -dir_j[2]]),
        ];
        for (jp, dj_in) in cand {
            if geom::norm(geom::sub(ep, jp)) > TOL_JUNTA {
                continue;
            }
            let ang = geom::dot(d_in, dj_in).clamp(-1.0, 1.0).acos();
            if ang < 0.26 || ang > 2.88 {
                continue;
            }
            return CortePonta {
                tipo: "miter",
                angulo_graus: Some(r2((ang * 0.5).to_degrees())),
                recuo_mm: 0.0,
                ref_nome: Some(sj.nome.clone()),
                ref_perfil: Some(sj.perfil_txt.clone()),
                ref_redondo: sj.perfil.redondo,
                ref_r: sj.perfil.r,
            };
        }
    }
    // 2) Junta em T: ponta no meio de outro tubo -> sela (recuo).
    for (j, sj) in tubos.iter().enumerate() {
        if i == j {
            continue;
        }
        let (d_seg, t) = dist_ponto_seg3(ep, sj.from, sj.to);
        if d_seg <= TOL_JUNTA && t > 0.04 && t < 0.96 {
            let recuo = sj.perfil.r_cross;
            if len_i <= recuo * 2.0 + 10.0 {
                // Tubo curto demais para recuar: o scene.rs nao aplica o corte.
                return CortePonta::reta();
            }
            return CortePonta {
                tipo: "cope",
                angulo_graus: None,
                recuo_mm: r2(recuo),
                ref_nome: Some(sj.nome.clone()),
                ref_perfil: Some(sj.perfil_txt.clone()),
                ref_redondo: sj.perfil.redondo,
                ref_r: sj.perfil.r,
            };
        }
    }
    CortePonta::reta()
}

// ---------- moldes desenvolvidos ----------

#[derive(Clone)]
struct Molde {
    key: String,
    kind: &'static str, // "miter" | "cope"
    profile: String,
    description: String,
    perimeter_mm: f64,
    range_mm: [f64; 2],
    curve: Vec<[f64; 2]>,
}

/// Contorno fechado da secao transversal (x, y) e perimetro, com passo amostral.
fn contorno(perfil: &Perfil) -> (Vec<[f64; 2]>, f64) {
    let mut pts = Vec::new();
    if perfil.redondo {
        let n = 72usize;
        for k in 0..=n {
            let a = std::f64::consts::TAU * (k as f64) / (n as f64);
            pts.push([perfil.r * a.cos(), perfil.r * a.sin()]);
        }
        (pts, std::f64::consts::TAU * perfil.r)
    } else {
        let (hx, hy) = (perfil.hx, perfil.hy);
        let cantos = [[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy], [-hx, -hy]];
        let n = 18usize;
        for e in 0..4 {
            let a = cantos[e];
            let b = cantos[e + 1];
            for k in 0..n {
                let t = k as f64 / n as f64;
                pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        pts.push(cantos[0]);
        (pts, 2.0 * (2.0 * hx + 2.0 * hy))
    }
}

fn molde_esquadria(perfil: &Perfil, perfil_txt: &str, angulo: f64) -> Molde {
    let th = angulo.to_radians();
    let (cont, per) = contorno(perfil);
    let mut curve = Vec::with_capacity(cont.len());
    let mut s = 0.0;
    for k in 0..cont.len() {
        if k > 0 {
            let dx = cont[k][0] - cont[k - 1][0];
            let dy = cont[k][1] - cont[k - 1][1];
            s += (dx * dx + dy * dy).sqrt();
        }
        // Plano de corte inclinado em relacao a secao reta: altura = tan(theta) * x.
        curve.push([s, cont[k][0] * th.tan()]);
    }
    let mn = curve.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let mx = curve.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    Molde {
        key: format!("miter|{}|{:.1}", perfil_txt, angulo),
        kind: "miter",
        profile: perfil_txt.to_string(),
        description: format!(
            "esquadria de {}° em {} (linha de corte desenvolvida; desnivel total {} mm)",
            num_txt(angulo),
            perfil_txt,
            num_txt(mx - mn)
        ),
        perimeter_mm: r2(per),
        range_mm: [r2(mn), r2(mx)],
        curve,
    }
}

fn molde_sela(perfil: &Perfil, perfil_txt: &str, ref_r: f64, ref_perfil: &str) -> Molde {
    let (cont, per) = contorno(perfil);
    let mut curve = Vec::with_capacity(cont.len());
    let mut s = 0.0;
    for k in 0..cont.len() {
        if k > 0 {
            let dx = cont[k][0] - cont[k - 1][0];
            let dy = cont[k][1] - cont[k - 1][1];
            s += (dx * dx + dy * dy).sqrt();
        }
        // Tubo de referencia redondo de raio R ao longo de X: superficie y^2 + z^2 = R^2.
        // O tubo que encosta (eixo Z) termina em z = sqrt(R^2 - y^2); h = z - R.
        let y = cont[k][1];
        let z = (ref_r * ref_r - y * y).max(0.0).sqrt();
        curve.push([s, z - ref_r]);
    }
    let mn = curve.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let mx = curve.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    Molde {
        key: format!("cope|{}|{}|{:.2}", perfil_txt, ref_perfil, ref_r),
        kind: "cope",
        profile: perfil_txt.to_string(),
        description: format!(
            "sela (cope) de {} em {} (aprofundamento maximo {} mm)",
            perfil_txt,
            ref_perfil,
            num_txt(-mn)
        ),
        perimeter_mm: r2(per),
        range_mm: [r2(mn), r2(mx)],
        curve,
    }
}

pub struct Plano {
    pub json: Value,
    moldes: Vec<Molde>,
}

impl Plano {
    pub fn qtd_moldes(&self) -> usize {
        self.moldes.len()
    }
}

pub fn plano(cena: &Scene) -> Plano {
    let tubos = segmentos(cena);
    let mut moldes: Vec<Molde> = Vec::new();
    let mut molde_idx: HashMap<String, usize> = HashMap::new();
    let mut tubes_json: Vec<Value> = Vec::new();
    let mut n_especiais = 0usize;

    for (i, t) in tubos.iter().enumerate() {
        let dir = geom::sub(t.to, t.from);
        let len = geom::norm(dir);
        let unit = if len > 1e-12 {
            [dir[0] / len, dir[1] / len, dir[2] / len]
        } else {
            [0.0, 0.0, 1.0]
        };
        let mut ends_json: Vec<Value> = Vec::new();
        let mut recuos = 0.0f64;
        let mut min_off = 0.0f64;
        let mut max_off = 0.0f64;
        let mut especial = false;

        for (ei, ponta) in ["from", "to"].iter().enumerate() {
            let c = classificar_ponta(&tubos, i, ei);
            let mut template_id: Option<usize> = None;
            match c.tipo {
                "miter" => {
                    especial = true;
                    let ang = c.angulo_graus.unwrap_or(0.0);
                    let d = t.perfil.r_max * ang.to_radians().tan();
                    min_off -= d;
                    max_off += d;
                    let m = molde_esquadria(&t.perfil, &t.perfil_txt, ang);
                    let id = match molde_idx.get(&m.key) {
                        Some(id) => *id,
                        None => {
                            moldes.push(m);
                            let id = moldes.len();
                            molde_idx.insert(moldes[id - 1].key.clone(), id);
                            id
                        }
                    };
                    template_id = Some(id);
                }
                "cope" => {
                    especial = true;
                    let recuo = c.recuo_mm;
                    recuos += recuo;
                    min_off -= recuo;
                    max_off -= recuo;
                    if c.ref_redondo && c.ref_r > 1e-6 {
                        let ref_txt = c.ref_perfil.as_deref().unwrap_or("tubo");
                        let m = molde_sela(&t.perfil, &t.perfil_txt, c.ref_r, ref_txt);
                        let id = match molde_idx.get(&m.key) {
                            Some(id) => *id,
                            None => {
                                moldes.push(m);
                                let id = moldes.len();
                                molde_idx.insert(moldes[id - 1].key.clone(), id);
                                id
                            }
                        };
                        template_id = Some(id);
                    }
                }
                _ => {}
            }
            let mut ej = json!({
                "end": ponta,
                "cut": c.tipo,
                "angle_deg": c.angulo_graus,
                "recess_mm": r2(c.recuo_mm),
                "ref_part": c.ref_nome,
                "ref_profile": c.ref_perfil,
            });
            if let Some(id) = template_id {
                ej["template_id"] = json!(id);
            }
            if c.tipo == "cope" && !c.ref_redondo {
                ej["note"] = json!("face plana: corte reto no tubo");
            }
            ends_json.push(ej);
        }

        if especial {
            n_especiais += 1;
        }
        let comp_eixo = (len - recuos).max(0.0);
        let comp_min = (len + min_off).max(0.0);
        let comp_max = (len + max_off).max(0.0);
        let p0 = t.from;
        let p1 = t.to;
        tubes_json.push(json!({
            "part": t.nome,
            "profile": t.perfil_txt,
            "shape": if t.perfil.redondo { "round" } else { "rect" },
            "material": t.material,
            "length_axis_mm": r2(comp_eixo),
            "length_min_mm": r2(comp_min),
            "length_max_mm": r2(comp_max),
            "from": [r2(p0[0]), r2(p0[1]), r2(p0[2])],
            "to": [r2(p1[0]), r2(p1[1]), r2(p1[2])],
            "direction": [r2(unit[0]), r2(unit[1]), r2(unit[2])],
            "ends": ends_json,
        }));
    }

    let templates_json: Vec<Value> = moldes
        .iter()
        .enumerate()
        .map(|(i, m)| {
            json!({
                "id": i + 1,
                "type": m.kind,
                "profile": m.profile,
                "description": m.description,
                "perimeter_mm": m.perimeter_mm,
                "range_mm": m.range_mm,
                "amplitude_mm": r2(m.range_mm[1] - m.range_mm[0]),
                "note": "desenvolvimento proporcional do contorno; o numero do molde aparece no canto do painel",
            })
        })
        .collect();

    let total_len: f64 = tubes_json
        .iter()
        .filter_map(|t| t["length_axis_mm"].as_f64())
        .sum();
    let json = json!({
        "count": tubes_json.len(),
        "special_cuts": n_especiais,
        "total_length_mm": r2(total_len),
        "total_length_m": r2(total_len / 1000.0),
        "tubes": tubes_json,
        "templates": templates_json,
    });

    Plano { json, moldes }
}

fn descrever_ponta(e: &Value) -> String {
    match e["cut"].as_str().unwrap_or("square") {
        "miter" => {
            let ang = e["angle_deg"].as_f64().unwrap_or(0.0);
            let r = e["ref_part"].as_str().unwrap_or("?");
            let mut s = format!("esquadria {}° (c/ {})", num_txt(ang), r);
            if let Some(id) = e["template_id"].as_u64() {
                s.push_str(&format!(" molde #{}", id));
            }
            s
        }
        "cope" => {
            let r = e["ref_part"].as_str().unwrap_or("?");
            let rp = e["ref_profile"].as_str().unwrap_or("tubo");
            let rec = e["recess_mm"].as_f64().unwrap_or(0.0);
            let mut s = format!("sela em {} ({}, recuo {} mm)", r, rp, num_txt(rec));
            if let Some(id) = e["template_id"].as_u64() {
                s.push_str(&format!(" molde #{}", id));
            }
            s
        }
        _ => "reta 90°".to_string(),
    }
}

/// Texto do plano de cortes para o relatorio (vazio se a cena nao tem tubos com junta).
pub fn texto(p: &Plano) -> String {
    let tubes = match p.json["tubes"].as_array() {
        Some(a) if !a.is_empty() => a,
        _ => return String::new(),
    };
    let n_esp = p.json["special_cuts"].as_u64().unwrap_or(0);
    let mut s = format!(
        "Plano de cortes de tubos ({} tubo(s), {} com corte especial):\n",
        tubes.len(),
        n_esp
    );
    for t in tubes {
        let ends = t["ends"].as_array().cloned().unwrap_or_default();
        let from_txt = ends.first().map(descrever_ponta).unwrap_or_else(|| "reta 90°".into());
        let to_txt = ends.last().map(descrever_ponta).unwrap_or_else(|| "reta 90°".into());
        let eixo = t["length_axis_mm"].as_f64().unwrap_or(0.0);
        let mn = t["length_min_mm"].as_f64().unwrap_or(0.0);
        let mx = t["length_max_mm"].as_f64().unwrap_or(0.0);
        let faixa = if (mx - mn).abs() > 0.05 {
            format!(" | faixa {}..{}", num_txt(mn), num_txt(mx))
        } else {
            String::new()
        };
        s.push_str(&format!(
            "- {} ({}, {}): {} mm{}\n    from: {}\n    to: {}\n",
            t["part"].as_str().unwrap_or("?"),
            t["profile"].as_str().unwrap_or("?"),
            t["material"].as_str().unwrap_or("?"),
            num_txt(eixo),
            faixa,
            from_txt,
            to_txt
        ));
    }
    if !p.moldes.is_empty() {
        s.push_str("Moldes desenvolvidos (moldes_tubos.png):\n");
        for (i, m) in p.moldes.iter().enumerate() {
            s.push_str(&format!("- molde #{}: {}\n", i + 1, m.description));
        }
    }
    s
}

// ---------- desenho dos moldes em PNG ----------

fn plot(img: &mut [u8], w: usize, h: usize, x: i32, y: i32, c: [u8; 3]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let i = (y as usize * w + x as usize) * 3;
    img[i] = c[0];
    img[i + 1] = c[1];
    img[i + 2] = c[2];
}

fn linha(img: &mut [u8], w: usize, h: usize, a: [f64; 2], b: [f64; 2], c: [u8; 3], gross: i32) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let passos = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    for k in 0..=passos {
        let t = k as f64 / passos as f64;
        let x = (a[0] + dx * t).round() as i32;
        let y = (a[1] + dy * t).round() as i32;
        for oy in -gross..=gross {
            for ox in -gross..=gross {
                plot(img, w, h, x + ox, y + oy, c);
            }
        }
    }
}

fn digito(ch: u8, x0: i32, y0: i32, escala: i32, img: &mut [u8], w: usize, h: usize, c: [u8; 3]) {
    const F: [[&str; 5]; 10] = [
        ["111", "101", "101", "101", "111"],
        ["010", "110", "010", "010", "111"],
        ["111", "001", "111", "100", "111"],
        ["111", "001", "111", "001", "111"],
        ["101", "101", "111", "001", "001"],
        ["111", "100", "111", "001", "111"],
        ["111", "100", "111", "101", "111"],
        ["111", "001", "001", "010", "010"],
        ["111", "101", "111", "101", "111"],
        ["111", "101", "111", "001", "111"],
    ];
    let d = (ch.clamp(b'0', b'9') - b'0') as usize;
    for (row, line) in F[d].iter().enumerate() {
        for (col, bit) in line.bytes().enumerate() {
            if bit == b'1' {
                for ey in 0..escala {
                    for ex in 0..escala {
                        plot(
                            img,
                            w,
                            h,
                            x0 + col as i32 * escala + ex,
                            y0 + row as i32 * escala + ey,
                            c,
                        );
                    }
                }
            }
        }
    }
}

fn numero(idx: usize, x0: i32, y0: i32, img: &mut [u8], w: usize, h: usize) {
    let txt = idx.to_string();
    let escala = 3;
    for (k, ch) in txt.bytes().enumerate() {
        digito(ch, x0 + k as i32 * (3 * escala + 2), y0, escala, img, w, h, [235, 240, 250]);
    }
}

/// Gera `moldes_tubos.png` com um painel por molde (numerado). Devolve quantos moldes desenhou.
pub fn salvar_moldes(p: &Plano, path: &Path) -> Result<usize, String> {
    let n = p.moldes.len();
    if n == 0 {
        return Ok(0);
    }
    let cols = n.min(3).max(1);
    let rows = (n + cols - 1) / cols;
    let (pw, ph) = (400usize, 240usize);
    let gap = 16usize;
    let margem = 16usize;
    let w = margem * 2 + cols * pw + (cols - 1) * gap;
    let h = margem * 2 + rows * ph + (rows - 1) * gap;
    let bg = [14u8, 17, 24];
    let mut img = vec![0u8; w * h * 3];
    for px in img.chunks_exact_mut(3) {
        px[0] = bg[0];
        px[1] = bg[1];
        px[2] = bg[2];
    }
    for (i, m) in p.moldes.iter().enumerate() {
        let cx = margem + (i % cols) * (pw + gap);
        let cy = margem + (i / cols) * (ph + gap);
        // Fundo e borda do painel.
        for y in cy..cy + ph {
            for x in cx..cx + pw {
                let borda = x == cx || y == cy || x == cx + pw - 1 || y == cy + ph - 1;
                let c = if borda { [52u8, 64, 88] } else { [22, 27, 38] };
                plot(&mut img, w, h, x as i32, y as i32, c);
            }
        }
        numero(i + 1, cx as i32 + 12, cy as i32 + 12, &mut img, w, h);
        let pad = 22.0f64;
        let plot_w = pw as f64 - 2.0 * pad;
        let plot_h = ph as f64 - 2.0 * pad;
        let per = m.perimeter_mm.max(1e-6);
        let mut hmin = m.curve.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
        let mut hmax = m.curve.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
        if !hmin.is_finite() || !hmax.is_finite() {
            hmin = 0.0;
            hmax = 0.0;
        }
        let faixa = (hmax - hmin).max(1e-6);
        // Escala uniforme (mm -> px): o desenho nao distorce o angulo do corte.
        let escala = (plot_w / per).min(plot_h / faixa);
        let hmid = 0.5 * (hmin + hmax);
        let ox = cx as f64 + pad;
        let oy = cy as f64 + ph as f64 * 0.5;
        let map = |q: [f64; 2]| -> [f64; 2] { [ox + q[0] * escala, oy - (q[1] - hmid) * escala] };
        // Linha de referencia (secao reta, h = 0) quando visivel.
        let y0 = oy - (0.0 - hmid) * escala;
        if y0 >= cy as f64 + 12.0 && y0 <= (cy + ph) as f64 - 6.0 {
            linha(
                &mut img,
                w,
                h,
                [ox, y0],
                [ox + per * escala, y0],
                [58, 70, 96],
                0,
            );
        }
        let cor = if m.kind == "miter" {
            [245u8, 158, 66]
        } else {
            [92u8, 212, 144]
        };
        for par in m.curve.windows(2) {
            if par[0][0] >= per - 1e-6 && par[1][0] > par[0][0] + 1e-6 {
                break;
            }
            linha(&mut img, w, h, map(par[0]), map(par[1]), cor, 1);
        }
        // Fecha a emenda do contorno se a curva terminar exatamente no perimetro.
        if let (Some(prim), Some(ult)) = (m.curve.first(), m.curve.last()) {
            if (ult[0] - per).abs() < 1e-3 {
                linha(&mut img, w, h, map([0.0, prim[1]]), map([per, ult[1]]), cor, 0);
            }
        }
        // Hachura leve nas laterais do painel para indicar o sentido do desenvolvimento.
        for (x, _) in [(cx as i32 + 6, 0), (cx as i32 + pw as i32 - 7, 0)] {
            let mut y = cy as i32 + 14;
            while y < cy as i32 + ph as i32 - 14 {
                plot(&mut img, w, h, x, y, [70, 84, 112]);
                y += 6;
            }
        }
    }
    render::salvar_png(path, w as u32, h as u32, &img)?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cena_tubo() -> Scene {
        serde_json::from_str(
            r#"{"title":"t","parts":[
              {"name":"a","shape":"tube","radius":10,"thickness":2,"from":[0,0,0],"to":[100,0,0]},
              {"name":"b","shape":"tube","radius":10,"thickness":2,"from":[100,0,0],"to":[100,100,0]}
            ]}"#,
        )
        .unwrap()
    }

    #[test]
    fn canto_em_l_vira_esquadria_45() {
        let p = plano(&cena_tubo());
        let a = &p.json["tubes"][0];
        let b = &p.json["tubes"][1];
        assert_eq!(a["ends"][1]["cut"], "miter");
        assert!((a["ends"][1]["angle_deg"].as_f64().unwrap() - 45.0).abs() < 0.01);
        assert_eq!(a["ends"][1]["ref_part"], "b");
        assert_eq!(a["ends"][0]["cut"], "square");
        assert_eq!(b["ends"][0]["cut"], "miter");
        assert_eq!(b["ends"][1]["cut"], "square");
        assert!(p.qtd_moldes() >= 1);
        let t = texto(&p);
        assert!(t.contains("esquadria 45"), "{t}");
    }

    #[test]
    fn junta_em_t_vira_sela_com_recuo() {
        let cena: Scene = serde_json::from_str(
            r#"{"title":"t","parts":[
              {"name":"travessa","shape":"tube","radius":12,"thickness":2,"from":[0,0,0],"to":[200,0,0]},
              {"name":"perna","shape":"tube","radius":8,"thickness":2,"from":[100,0,0],"to":[100,0,120]}
            ]}"#,
        )
        .unwrap();
        let p = plano(&cena);
        let perna = &p.json["tubes"][1];
        assert_eq!(perna["ends"][0]["cut"], "cope");
        assert!((perna["ends"][0]["recess_mm"].as_f64().unwrap() - 12.0).abs() < 0.01);
        // comprimento no eixo = 120 - 12 = 108
        assert!((perna["length_axis_mm"].as_f64().unwrap() - 108.0).abs() < 0.01);
        assert!(perna["ends"][0]["template_id"].is_u64());
        // a travessa tem pontas retas
        let trav = &p.json["tubes"][0];
        assert_eq!(trav["ends"][0]["cut"], "square");
        assert_eq!(trav["ends"][1]["cut"], "square");
    }
}
