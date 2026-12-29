// Critic: checagens automáticas antes de exportar (manifold, auto-interseção, espessura mínima)
// e diagnósticos geométricos (seção de corte, distância mínima/clearance, mates, esforço/flexão).
use crate::geom::{self, Solid};
use serde_json::{json, Value};
use std::collections::HashMap;

// ---------- configuração vinda da cena ----------

#[derive(Clone, Debug)]
pub struct CriticaCfg {
    pub manifold: bool,
    pub auto_intersecao: bool,
    pub espessura: bool,
    pub espessura_min: f64,
    pub bloquear: bool,
}

impl Default for CriticaCfg {
    fn default() -> Self {
        CriticaCfg {
            manifold: true,
            auto_intersecao: true,
            espessura: true,
            espessura_min: 0.8,
            bloquear: true,
        }
    }
}

// ---------- malha soldada (para manifold e auto-interseção) ----------

struct MalhaTri {
    pos: Vec<[f64; 3]>,
    faces: Vec<[usize; 3]>,
}

fn soldar(tris: &[[[f64; 3]; 3]]) -> MalhaTri {
    let mut mapa: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut pos: Vec<[f64; 3]> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for t in tris {
        let mut ids = [0usize; 3];
        let mut ok = true;
        for (k, p) in t.iter().enumerate() {
            let chave = ((p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64, (p[2] * 1e4).round() as i64);
            let id = *mapa.entry(chave).or_insert_with(|| {
                pos.push(*p);
                pos.len() - 1
            });
            ids[k] = id;
        }
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[0] == ids[2] {
            ok = false;
        }
        if ok {
            faces.push(ids);
        }
    }
    MalhaTri { pos, faces }
}

/// Aresta micro (< 0.1 mm): sobra de sliver/offset numérico; não conta como topologia.
const MICRO: f64 = 0.1;

fn aresta_micro(m: &MalhaTri, a: usize, b: usize) -> bool {
    geom::norm(geom::sub(m.pos[a], m.pos[b])) < MICRO
}

fn face_micro(m: &MalhaTri, f: [usize; 3]) -> bool {
    aresta_micro(m, f[0], f[1]) || aresta_micro(m, f[1], f[2]) || aresta_micro(m, f[2], f[0])
}

/// Remove faces duplicadas (mesmos 3 vértices) e resolve T-junctions: se um vértice da
/// malha cai sobre o interior de uma aresta sem par, a aresta é subdividida nele.
/// A saída de booleanas CSG (csgrs/BSP) costuma ter T-junctions; sem isso a checagem de
/// manifold daria falso positivo.
fn reparar(m: MalhaTri) -> MalhaTri {
    use std::collections::HashSet;
    let mut vistos: HashSet<(usize, usize, usize)> = HashSet::new();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for f in &m.faces {
        let mut k = *f;
        k.sort_unstable();
        if vistos.insert((k[0], k[1], k[2])) {
            faces.push(*f);
        }
    }
    let mapa_arestas = |fs: &Vec<[usize; 3]>| -> HashMap<(usize, usize), (usize, i32)> {
        let mut mapa: HashMap<(usize, usize), (usize, i32)> = HashMap::new();
        for f in fs {
            for k in 0..3 {
                let a = f[k];
                let b = f[(k + 1) % 3];
                let ch = if a < b { (a, b) } else { (b, a) };
                let s = if a < b { 1 } else { -1 };
                let e = mapa.entry(ch).or_insert((0, 0));
                e.0 += 1;
                e.1 += s;
            }
        }
        mapa
    };
    let arestas = mapa_arestas(&faces);
    let mut splits: HashMap<(usize, usize), Vec<(f64, usize)>> = HashMap::new();
    for ((a, b), (cnt, soma)) in &arestas {
        if *cnt == 2 && *soma == 0 {
            continue;
        }
        let pa = m.pos[*a];
        let pb = m.pos[*b];
        let ab = geom::sub(pb, pa);
        let l2 = geom::dot(ab, ab);
        if l2 < 1e-12 {
            continue;
        }
        for v in 0..m.pos.len() {
            if v == *a || v == *b {
                continue;
            }
            let ap = geom::sub(m.pos[v], pa);
            let t = geom::dot(ap, ab) / l2;
            if t <= 1e-4 || t >= 1.0 - 1e-4 {
                continue;
            }
            let proj = [pa[0] + ab[0] * t, pa[1] + ab[1] * t, pa[2] + ab[2] * t];
            if geom::norm(geom::sub(m.pos[v], proj)) < 1e-3 {
                splits.entry((*a, *b)).or_default().push((t, v));
            }
        }
    }
    if splits.is_empty() {
        return MalhaTri { pos: m.pos, faces };
    }
    let mut novos: Vec<[usize; 3]> = Vec::new();
    for f in &faces {
        let mut poly: Vec<usize> = Vec::new();
        for k in 0..3 {
            let a = f[k];
            let b = f[(k + 1) % 3];
            poly.push(a);
            let ch = if a < b { (a, b) } else { (b, a) };
            if let Some(sp) = splits.get(&ch) {
                let mut sp2 = sp.clone();
                sp2.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
                if a < b {
                    for (_, v) in sp2 {
                        poly.push(v);
                    }
                } else {
                    for (_, v) in sp2.iter().rev() {
                        poly.push(*v);
                    }
                }
            }
        }
        for i in 1..poly.len().saturating_sub(1) {
            let (a, b, c) = (poly[0], poly[i], poly[i + 1]);
            if a != b && b != c && a != c {
                novos.push([a, b, c]);
            }
        }
    }
    MalhaTri {
        pos: m.pos,
        faces: novos,
    }
}

/// Conta arestas não-manifold: aresta que não é compartilhada por exatamente 2 triângulos
/// com orientações opostas. Devolve (arestas ruins, total de arestas).
fn manifold(m: &MalhaTri) -> (usize, usize) {
    // chave (min,max) -> (contagem, soma dos sinais de direção)
    let mut mapa: HashMap<(usize, usize), (usize, i32)> = HashMap::new();
    for f in &m.faces {
        for k in 0..3 {
            let a = f[k];
            let b = f[(k + 1) % 3];
            let chave = if a < b { (a, b) } else { (b, a) };
            let sinal = if a < b { 1 } else { -1 };
            let e = mapa.entry(chave).or_insert((0, 0));
            e.0 += 1;
            e.1 += sinal;
        }
    }
    let mut ruins = 0usize;
    let mut total = 0usize;
    for ((a, b), (cnt, soma)) in &mapa {
        if aresta_micro(m, *a, *b) {
            continue;
        }
        total += 1;
        if *cnt != 2 || *soma != 0 {
            ruins += 1;
        }
    }
    (ruins, total)
}

fn caixa_tri(t: &[[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let mut mn = [f64::INFINITY; 3];
    let mut mx = [f64::NEG_INFINITY; 3];
    for p in t {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    (mn, mx)
}

fn raio_tri(o: [f64; 3], d: [f64; 3], t: &[[f64; 3]; 3]) -> Option<f64> {
    let e1 = geom::sub(t[1], t[0]);
    let e2 = geom::sub(t[2], t[0]);
    let h = geom::cross(d, e2);
    let a = geom::dot(e1, h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = geom::sub(o, t[0]);
    let u = f * geom::dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = geom::cross(s, e1);
    let v = f * geom::dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let tt = f * geom::dot(e2, q);
    if tt > 1e-9 {
        Some(tt)
    } else {
        None
    }
}

fn dist_ponto_segmento(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = geom::sub(b, a);
    let l2 = geom::dot(ab, ab);
    if l2 < 1e-18 {
        return geom::norm(geom::sub(p, a));
    }
    let t = (geom::dot(geom::sub(p, a), ab) / l2).clamp(0.0, 1.0);
    geom::norm(geom::sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
}

/// Cruza de verdade (atravessa o interior do triângulo). Toques em aresta/vertice
/// (encostos de rim de furo, T-junctions) não contam como auto-interseção.
fn segmento_cruza_tri(a: [f64; 3], b: [f64; 3], t: &[[f64; 3]; 3]) -> bool {
    let d = geom::sub(b, a);
    let Some(tt) = raio_tri(a, d, t) else {
        return false;
    };
    if tt <= 1e-7 || tt >= 1.0 - 1e-7 {
        return false;
    }
    let p = [a[0] + d[0] * tt, a[1] + d[1] * tt, a[2] + d[2] * tt];
    let tol = 5e-4;
    if geom::norm(geom::sub(p, a)) < tol || geom::norm(geom::sub(p, b)) < tol {
        return false;
    }
    for k in 0..3 {
        if dist_ponto_segmento(p, t[k], t[(k + 1) % 3]) < tol {
            return false;
        }
    }
    true
}

/// Auto-interseção: pares de triângulos que não compartilham vértice, têm caixas
/// sobrepostas e se cruzam (aresta de um atravessa o outro). Varredura em X (sweep and prune).
fn auto_intersecao(m: &MalhaTri) -> usize {
    let n = m.faces.len();
    if n < 2 {
        return 0;
    }
    let mut tris: Vec<([[f64; 3]; 3], [f64; 3], [f64; 3])> = Vec::with_capacity(n);
    for f in &m.faces {
        let t = [m.pos[f[0]], m.pos[f[1]], m.pos[f[2]]];
        let (mn, mx) = caixa_tri(&t);
        tris.push((t, mn, mx));
    }
    let mut ordem: Vec<usize> = (0..n).collect();
    ordem.sort_by(|&a, &b| tris[a].1[0].partial_cmp(&tris[b].1[0]).unwrap_or(std::cmp::Ordering::Equal));
    let eps = 1e-6;
    let mut pares = 0usize;
    for ii in 0..n {
        let i = ordem[ii];
        if face_micro(m, m.faces[i]) {
            continue;
        }
        let (ti, mni, mxi) = (tris[i].0, tris[i].1, tris[i].2);
        let fi = m.faces[i];
        for jj in (ii + 1)..n {
            let j = ordem[jj];
            if face_micro(m, m.faces[j]) {
                continue;
            }
            let (tj, mnj, mxj) = (tris[j].0, tris[j].1, tris[j].2);
            if mnj[0] > mxi[0] + eps {
                break;
            }
            let mut sobre = true;
            for k in 1..3 {
                if mni[k] > mxj[k] + eps || mnj[k] > mxi[k] + eps {
                    sobre = false;
                    break;
                }
            }
            if !sobre {
                continue;
            }
            let fj = m.faces[j];
            if fi.iter().any(|v| fj.contains(v)) {
                continue;
            }
            let mut cruza = false;
            for k in 0..3 {
                if segmento_cruza_tri(ti[k], ti[(k + 1) % 3], &tj) || segmento_cruza_tri(tj[k], tj[(k + 1) % 3], &ti) {
                    cruza = true;
                    break;
                }
            }
            if cruza {
                // cruzamento rasante (superfícies dobradas quase coincidentes): a distância
                // dos vértices ao plano do outro triângulo é < 0.2 mm -> artefato de sliver
                let nb = geom::cross(geom::sub(tj[1], tj[0]), geom::sub(tj[2], tj[0]));
                let na = geom::cross(geom::sub(ti[1], ti[0]), geom::sub(ti[2], ti[0]));
                let ls = |n: [f64; 3]| if geom::norm(n) > 1e-12 { geom::normalize(n) } else { n };
                let (na, nb) = (ls(na), ls(nb));
                let mda = ti.iter().map(|p| geom::dot(geom::sub(*p, tj[0]), nb).abs()).fold(0.0f64, f64::max);
                let mdb = tj.iter().map(|p| geom::dot(geom::sub(*p, ti[0]), na).abs()).fold(0.0f64, f64::max);
                if mda < 0.4 && mdb < 0.4 {
                    continue;
                }
                pares += 1;
                if pares >= 200 {
                    return pares;
                }
            }
        }
    }
    pares
}

/// Espessura local por amostragem: de até `max_amostras` triângulos espalhados, lança um raio
/// do centro para dentro (-normal) e mede a distância à próxima superfície. Devolve
/// (espessura mínima, nº de amostras).
fn espessura_min(tris: &[[[f64; 3]; 3]], max_amostras: usize) -> (f64, usize) {
    let n = tris.len();
    if n == 0 {
        return (f64::INFINITY, 0);
    }
    // caixas e normais para poda/validação
    let caixas: Vec<([f64; 3], [f64; 3])> = tris.iter().map(caixa_tri).collect();
    let normais: Vec<[f64; 3]> = tris
        .iter()
        .map(|t| geom::normalize(geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0]))))
        .collect();
    let passo = (n / max_amostras.max(1)).max(1);
    let mut melhor = f64::INFINITY;
    let mut feitas = 0usize;
    let mut i = 0usize;
    while i < n {
        let cur = i;
        let t = &tris[cur];
        i += passo;
        let area2 = geom::norm(geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0])));
        // ignora slivers (quase sem área ou com aresta micro): a espessura é medida nas
        // faces de verdade
        if area2 < 0.05
            || geom::norm(geom::sub(t[1], t[0])) < MICRO
            || geom::norm(geom::sub(t[2], t[1])) < MICRO
            || geom::norm(geom::sub(t[0], t[2])) < MICRO
        {
            continue;
        }
        let nrm = geom::normalize(geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0])));
        let c = [
            (t[0][0] + t[1][0] + t[2][0]) / 3.0,
            (t[0][1] + t[1][1] + t[2][1]) / 3.0,
            (t[0][2] + t[1][2] + t[2][2]) / 3.0,
        ];
        // origem um pouco para dentro para não acertar o próprio triângulo
        let o = [
            c[0] - nrm[0] * 1e-4,
            c[1] - nrm[1] * 1e-4,
            c[2] - nrm[2] * 1e-4,
        ];
        let d = [-nrm[0], -nrm[1], -nrm[2]];
        let mut dist = f64::INFINITY;
        for (j, tj) in tris.iter().enumerate() {
            if j == cur {
                continue;
            }
            // poda: caixa do triângulo não pode estar mais perto que a melhor distância atual
            let (mn, mx) = caixas[j];
            let mut lb2 = 0.0;
            for k in 0..3 {
                let v = if o[k] < mn[k] {
                    mn[k] - o[k]
                } else if o[k] > mx[k] {
                    o[k] - mx[k]
                } else {
                    0.0
                };
                lb2 += v * v;
            }
            if lb2 >= dist * dist {
                continue;
            }
            // só conta parede oposta quase paralela (normal ~anti-paralela): faces de
            // quina convexa ou vizinhas inclinadas não são espessura.
            if geom::dot(normais[j], nrm) > -0.85 {
                continue;
            }
            if let Some(tt) = raio_tri(o, d, tj) {
                // < 0.05 mm é o raio raspando a própria superfície, não parede
                if tt > 0.05 && tt < dist {
                    dist = tt;
                }
            }
        }
        if dist.is_finite() {
            if dist < melhor && std::env::var("FORJA_DBG").is_ok() {
                eprintln!("  thick {:.3} em {:?} n={:?} i={} de {}", dist, c, nrm, i - passo, n);
            }
            melhor = melhor.min(dist);
            feitas += 1;
        }
    }
    (melhor, feitas)
}

// ---------- resultado do critic ----------

pub struct CriticaParte {
    pub name: String,
    pub triangulos: usize,
    pub arestas_ruins: Option<(usize, usize)>,
    pub pares_auto: Option<usize>,
    pub espessura: Option<(f64, usize)>,
    pub erros: Vec<String>,
}

pub struct Critica {
    pub partes: Vec<CriticaParte>,
    pub ok: bool,
    pub bloqueou: bool,
    pub erros: Vec<String>,
}

pub fn analisar(solids: &[Solid], cfg: &CriticaCfg) -> Critica {
    let mut partes = Vec::new();
    let mut erros: Vec<String> = Vec::new();
    for s in solids.iter().filter(|s| s.visible) {
        let tris = geom::tris_do_csg(&s.csg);
        let mut cp = CriticaParte {
            name: s.name.clone(),
            triangulos: tris.len(),
            arestas_ruins: None,
            pares_auto: None,
            espessura: None,
            erros: Vec::new(),
        };
        if tris.is_empty() {
            partes.push(cp);
            continue;
        }
        let malha = reparar(soldar(&tris));
        if cfg.manifold {
            let (ruins, total) = manifold(&malha);
            cp.arestas_ruins = Some((ruins, total));
            if ruins > 0 {
                let msg = format!(
                    "'{}': malha não-manifold ({} de {} arestas sem par oposto)",
                    s.name, ruins, total
                );
                cp.erros.push(msg.clone());
                erros.push(msg);
            }
        }
        if cfg.auto_intersecao {
            // malhas muito densas: limita o custo (a varredura ainda é O(n·k) local)
            let pares = auto_intersecao(&malha);
            cp.pares_auto = Some(pares);
            if pares > 0 {
                let msg = format!(
                    "'{}': auto-interseção na malha ({} pares de triângulos se cruzam)",
                    s.name, pares
                );
                cp.erros.push(msg.clone());
                erros.push(msg);
            }
        }
        if cfg.espessura {
            let (min, n) = espessura_min(&tris, 320);
            if min.is_finite() {
                cp.espessura = Some((min, n));
                if min + 1e-9 < cfg.espessura_min {
                    let msg = format!(
                        "'{}': espessura mínima {:.2} mm abaixo do mínimo {:.2} mm",
                        s.name, min, cfg.espessura_min
                    );
                    cp.erros.push(msg.clone());
                    erros.push(msg);
                }
            }
        }
        partes.push(cp);
    }
    let ok = erros.is_empty();
    Critica {
        partes,
        ok,
        bloqueou: ok == false && cfg.bloquear,
        erros,
    }
}

pub fn relatorio_json(c: &Critica, cfg: &CriticaCfg, _cena_txt: &str) -> Value {
    let mut arr = Vec::new();
    for p in &c.partes {
        let mut v = json!({
            "name": p.name,
            "triangles": p.triangulos,
            "ok": p.erros.is_empty(),
        });
        if let Some((r, t)) = p.arestas_ruins {
            v["manifold"] = json!({"ok": r == 0, "bad_edges": r, "edges": t});
        }
        if let Some(pares) = p.pares_auto {
            v["self_intersection"] = json!({"ok": pares == 0, "pairs": pares});
        }
        if let Some((min, n)) = p.espessura {
            v["min_thickness_mm"] = json!(round2(min));
            v["thickness_samples"] = json!(n);
        }
        if !p.erros.is_empty() {
            v["errors"] = json!(p.erros);
        }
        arr.push(v);
    }
    json!({
        "ok": c.ok,
        "blocked_export": c.bloqueou,
        "limits": {
            "min_thickness_mm": cfg.espessura_min,
            "blocking": cfg.bloquear,
        },
        "errors": c.erros,
        "parts": arr,
    })
}

pub fn relatorio_texto(c: &Critica, cena_nome: &str, _cfg: &CriticaCfg) -> String {
    let mut s = String::new();
    if c.ok {
        s.push_str(&format!("Crítico ({cena_nome}): ok"));
        let mut min_t = f64::INFINITY;
        for p in &c.partes {
            if let Some((m, _)) = p.espessura {
                min_t = min_t.min(m);
            }
        }
        if min_t.is_finite() {
            s.push_str(&format!(" | espessura mínima {:.2} mm", min_t));
        }
        s.push_str(" | manifold ok | sem auto-interseção\n");
    } else {
        s.push_str(&format!("Crítico ({cena_nome}): {} problema(s)\n", c.erros.len()));
        for e in &c.erros {
            s.push_str(&format!("- {}\n", e));
        }
        if c.bloqueou {
            s.push_str("EXPORTAÇÃO BLOQUEADA pelo crítico (corrija ou use \"critico\": {\"bloquear\": false})\n");
        }
    }
    s
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

// ---------- seção de corte (plano) ----------

pub struct Secao {
    pub segmentos: Vec<([f64; 2], [f64; 2])>,
    pub bbox: Option<([f64; 2], [f64; 2])>,
}

/// Interseta cada triângulo com o plano {eixo = pos} e devolve os segmentos no plano
/// (coordenadas nos outros dois eixos, em ordem crescente de eixo).
pub fn secao_plano(tris: &[[[f64; 3]; 3]], eixo: usize, pos: f64) -> Secao {
    let mut segmentos = Vec::new();
    let (a, b) = match eixo {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let eps = 1e-9;
    for t in tris {
        let d = [t[0][eixo] - pos, t[1][eixo] - pos, t[2][eixo] - pos];
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for k in 0..3 {
            let k2 = (k + 1) % 3;
            let (dk, dk2) = (d[k], d[k2]);
            if dk.abs() <= eps {
                pts.push([t[k][a], t[k][b]]);
            }
            if (dk > eps && dk2 < -eps) || (dk < -eps && dk2 > eps) {
                let s = dk / (dk - dk2);
                let p0 = t[k];
                let p1 = t[k2];
                pts.push([p0[a] + (p1[a] - p0[a]) * s, p0[b] + (p1[b] - p0[b]) * s]);
            }
        }
        if pts.len() >= 2 {
            segmentos.push((pts[0], pts[1]));
        }
    }
    let mut bbox: Option<([f64; 2], [f64; 2])> = None;
    for (p, q) in &segmentos {
        for v in [p, q] {
            bbox = Some(match bbox {
                None => (*v, *v),
                Some((mut mn, mut mx)) => {
                    mn[0] = mn[0].min(v[0]);
                    mn[1] = mn[1].min(v[1]);
                    mx[0] = mx[0].max(v[0]);
                    mx[1] = mx[1].max(v[1]);
                    (mn, mx)
                }
            });
        }
    }
    Secao { segmentos, bbox }
}

pub fn comprimento_secao(s: &Secao) -> f64 {
    s.segmentos
        .iter()
        .map(|(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())
        .sum()
}

/// Desenha os segmentos de corte num PNG (fundo escuro, linha clara), com auto-enquadramento.
pub fn desenhar_secao(segs: &[([f64; 2], [f64; 2])], w: u32, h: u32) -> Option<Vec<u8>> {
    if segs.is_empty() {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let mut img = vec![14u8; wu * hu * 3];
    for i in 0..wu * hu {
        img[i * 3] = 14;
        img[i * 3 + 1] = 17;
        img[i * 3 + 2] = 24;
    }
    let mut mn = [f64::INFINITY; 2];
    let mut mx = [f64::NEG_INFINITY; 2];
    for (a, b) in segs {
        for v in [a, b] {
            mn[0] = mn[0].min(v[0]);
            mn[1] = mn[1].min(v[1]);
            mx[0] = mx[0].max(v[0]);
            mx[1] = mx[1].max(v[1]);
        }
    }
    let dx = (mx[0] - mn[0]).max(1e-6);
    let dy = (mx[1] - mn[1]).max(1e-6);
    let m = 24.0f64;
    let esc = ((wu as f64 - 2.0 * m) / dx).min((hu as f64 - 2.0 * m) / dy);
    let ox = (wu as f64 - dx * esc) / 2.0;
    let oy = (hu as f64 - dy * esc) / 2.0;
    let map = |p: [f64; 2]| -> (f64, f64) {
        (ox + (p[0] - mn[0]) * esc, hu as f64 - (oy + (p[1] - mn[1]) * esc))
    };
    let mut ponto = |x: f64, y: f64| {
        let xi = x.round() as i64;
        let yi = y.round() as i64;
        for dy2 in -1..=1 {
            for dx2 in -1..=1 {
                let px = xi + dx2;
                let py = yi + dy2;
                if px >= 0 && py >= 0 && (px as usize) < wu && (py as usize) < hu {
                    let o = ((py as usize) * wu + px as usize) * 3;
                    img[o] = 158;
                    img[o + 1] = 190;
                    img[o + 2] = 255;
                }
            }
        }
    };
    for (a, b) in segs {
        let (x0, y0) = map(*a);
        let (x1, y1) = map(*b);
        let passos = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as usize).max(1);
        for k in 0..=passos {
            let t = k as f64 / passos as f64;
            ponto(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        }
    }
    Some(img)
}

// ---------- distância mínima entre malhas ----------

fn ponto_bbox_dist2(p: [f64; 3], mn: [f64; 3], mx: [f64; 3]) -> f64 {
    let mut d2 = 0.0;
    for k in 0..3 {
        let v = if p[k] < mn[k] {
            mn[k] - p[k]
        } else if p[k] > mx[k] {
            p[k] - mx[k]
        } else {
            0.0
        };
        d2 += v * v;
    }
    d2
}

/// Distância de ponto a triângulo (Ericson, Real-Time Collision Detection).
fn ponto_tri_dist2(p: [f64; 3], t: &[[f64; 3]; 3]) -> f64 {
    let a = t[0];
    let b = t[1];
    let c = t[2];
    let ab = geom::sub(b, a);
    let ac = geom::sub(c, a);
    let ap = geom::sub(p, a);
    let d1 = geom::dot(ab, ap);
    let d2 = geom::dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return geom::dot(ap, ap);
    }
    let bp = geom::sub(p, b);
    let d3 = geom::dot(ab, bp);
    let d4 = geom::dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return geom::dot(bp, bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = [a[0] + ab[0] * v, a[1] + ab[1] * v, a[2] + ab[2] * v];
        let d = geom::sub(p, q);
        return geom::dot(d, d);
    }
    let cp = geom::sub(p, c);
    let d5 = geom::dot(ab, cp);
    let d6 = geom::dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return geom::dot(cp, cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = [a[0] + ac[0] * w, a[1] + ac[1] * w, a[2] + ac[2] * w];
        let d = geom::sub(p, q);
        return geom::dot(d, d);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let bc = geom::sub(c, b);
        let q = [b[0] + bc[0] * w, b[1] + bc[1] * w, b[2] + bc[2] * w];
        let d = geom::sub(p, q);
        return geom::dot(d, d);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w];
    let d = geom::sub(p, q);
    geom::dot(d, d)
}

fn dist_pontos_a_tris(pontos: &[[f64; 3]], tris: &[[[f64; 3]; 3]], caixas: &[([f64; 3], [f64; 3])], inicial: f64) -> f64 {
    let mut best = inicial;
    let best2 = best * best;
    let mut b2 = best2;
    for p in pontos {
        for (j, t) in tris.iter().enumerate() {
            let (mn, mx) = caixas[j];
            if ponto_bbox_dist2(*p, mn, mx) >= b2 {
                continue;
            }
            let d2 = ponto_tri_dist2(*p, t);
            if d2 < b2 {
                b2 = d2;
                best = d2.sqrt();
            }
        }
    }
    best
}

/// Distância mínima (aproximada por vértices×triângulos nos dois sentidos; malhas densas
/// têm arestas curtas, então o erro é pequeno). 0 se as malhas estiverem a menos de 1e-4 mm.
pub fn dist_min(tris_a: &[[[f64; 3]; 3]], tris_b: &[[[f64; 3]; 3]]) -> f64 {
    if tris_a.is_empty() || tris_b.is_empty() {
        return f64::INFINITY;
    }
    let ca = |ts: &[[[f64; 3]; 3]]| -> Vec<([f64; 3], [f64; 3])> { ts.iter().map(caixa_tri).collect() };
    let caixas_b = ca(tris_b);
    let caixas_a = ca(tris_a);
    let mut best = f64::INFINITY;
    let pa: Vec<[f64; 3]> = tris_a.iter().flat_map(|t| t.iter().copied()).collect();
    let pb: Vec<[f64; 3]> = tris_b.iter().flat_map(|t| t.iter().copied()).collect();
    // começa pelo lado menor para reduzir rápido
    if pa.len() <= pb.len() {
        best = dist_pontos_a_tris(&pa, tris_b, &caixas_b, best);
        if best > 1e-4 {
            best = dist_pontos_a_tris(&pb, tris_a, &caixas_a, best);
        }
    } else {
        best = dist_pontos_a_tris(&pb, tris_a, &caixas_a, best);
        if best > 1e-4 {
            best = dist_pontos_a_tris(&pa, tris_b, &caixas_b, best);
        }
    }
    best
}

// ---------- propriedades de massa e centro de gravidade ----------

/// Volume (mm³) e centro de massa [x, y, z] (mm) de um sólido fechado,
/// via soma dos tetraedros assinados em relação à origem.
pub fn volume_e_cg(tris: &[[[f64; 3]; 3]]) -> (f64, [f64; 3]) {
    let mut vol6 = 0.0f64;
    let mut cg = [0.0f64; 3];
    for t in tris {
        let a = t[0];
        let b = t[1];
        let c = t[2];
        let v6 = geom::dot(a, geom::cross(b, c));
        vol6 += v6;
        for k in 0..3 {
            cg[k] += v6 * (a[k] + b[k] + c[k]) * 0.25;
        }
    }
    if vol6.abs() < 1e-12 {
        return (0.0, [0.0; 3]);
    }
    let inv = 1.0 / vol6;
    ((vol6 / 6.0).abs(), [cg[0] * inv, cg[1] * inv, cg[2] * inv])
}

/// Momento de inércia de área da seção transversal no plano {eixo = pos}, em torno do centroide.
/// Reconstrói aproximadamente a área e Iyy/Ixx a partir dos segmentos do corte via fórmula de Green.
/// Retorna (area_mm2, i_min_mm4, i_max_mm4, c_dist_mm) quando a seção é válida e fechada.
fn inercia_secao(tris: &[[[f64; 3]; 3]], eixo: usize, pos: f64) -> Option<(f64, f64, f64, f64)> {
    let sec = secao_plano(tris, eixo, pos);
    if sec.segmentos.len() < 3 {
        return None;
    }
    let (mn, mx) = sec.bbox?;
    let cx0 = 0.5 * (mn[0] + mx[0]);
    let cy0 = 0.5 * (mn[1] + mx[1]);
    // Usa os segmentos orientados em relação ao centro do bbox (aproximação robusta mesmo com loops aninhados).
    let mut area2 = 0.0f64;
    let mut ix = 0.0f64;
    let mut iy = 0.0f64;
    let mut cx_acc = 0.0f64;
    let mut cy_acc = 0.0f64;
    for (p, q) in &sec.segmentos {
        let (x0, y0) = (p[0] - cx0, p[1] - cy0);
        let (x1, y1) = (q[0] - cx0, q[1] - cy0);
        let cr = x0 * y1 - x1 * y0;
        area2 += cr;
        cx_acc += (x0 + x1) * cr;
        cy_acc += (y0 + y1) * cr;
        ix += (y0 * y0 + y0 * y1 + y1 * y1) * cr;
        iy += (x0 * x0 + x0 * x1 + x1 * x1) * cr;
    }
    let area = (area2 * 0.5).abs();
    if area < 0.5 {
        return None;
    }
    // Se a orientação dos segmentos não for consistente (área muito pequena vs bbox), cai no fallback.
    let bbox_area = ((mx[0] - mn[0]) * (mx[1] - mn[1])).max(1e-6);
    if area < bbox_area * 0.02 || area > bbox_area * 1.15 {
        return None;
    }
    let sign = if area2 >= 0.0 { 1.0 } else { -1.0 };
    let dcx = cx_acc / (3.0 * area2);
    let dcy = cy_acc / (3.0 * area2);
    let ix_c = (ix * sign / 12.0) - area * dcy * dcy;
    let iy_c = (iy * sign / 12.0) - area * dcx * dcx;
    if ix_c <= 1e-6 || iy_c <= 1e-6 {
        return None;
    }
    let i_min = ix_c.min(iy_c);
    let i_max = ix_c.max(iy_c);
    let c_dist = if ix_c <= iy_c {
        0.5 * (mx[1] - mn[1])
    } else {
        0.5 * (mx[0] - mn[0])
    }
    .max(1e-3);
    Some((area, i_min, i_max, c_dist))
}

// ---------- esforço / flexão (estimativa estrutural) ----------

#[derive(Clone, Copy)]
pub struct MaterialInfo {
    pub id: &'static str,
    pub nome: &'static str,
    pub e_mod_mpa: f64,
    pub fy_mpa: f64,
    pub densidade_g_cm3: f64,
}

pub const MATERIAIS: &[MaterialInfo] = &[
    MaterialInfo { id: "pla", nome: "PLA", e_mod_mpa: 3500.0, fy_mpa: 50.0, densidade_g_cm3: 1.24 },
    MaterialInfo { id: "petg", nome: "PETG", e_mod_mpa: 2200.0, fy_mpa: 48.0, densidade_g_cm3: 1.27 },
    MaterialInfo { id: "petg-cf", nome: "PETG-CF (Carbono)", e_mod_mpa: 5200.0, fy_mpa: 60.0, densidade_g_cm3: 1.29 },
    MaterialInfo { id: "abs", nome: "ABS", e_mod_mpa: 2300.0, fy_mpa: 40.0, densidade_g_cm3: 1.04 },
    MaterialInfo { id: "asa", nome: "ASA", e_mod_mpa: 2100.0, fy_mpa: 42.0, densidade_g_cm3: 1.07 },
    MaterialInfo { id: "pc", nome: "Policarbonato (PC)", e_mod_mpa: 2400.0, fy_mpa: 65.0, densidade_g_cm3: 1.20 },
    MaterialInfo { id: "nylon", nome: "Nylon / PA12", e_mod_mpa: 1800.0, fy_mpa: 45.0, densidade_g_cm3: 1.01 },
    MaterialInfo { id: "tpu", nome: "TPU 95A", e_mod_mpa: 26.0, fy_mpa: 20.0, densidade_g_cm3: 1.21 },
    MaterialInfo { id: "aluminio", nome: "Alumínio 6061-T6", e_mod_mpa: 69000.0, fy_mpa: 270.0, densidade_g_cm3: 2.70 },
    MaterialInfo { id: "aco", nome: "Aço 1020", e_mod_mpa: 205000.0, fy_mpa: 350.0, densidade_g_cm3: 7.85 },
    MaterialInfo { id: "aco_ca50", nome: "Aço CA-50", e_mod_mpa: 200000.0, fy_mpa: 500.0, densidade_g_cm3: 7.85 },
    MaterialInfo { id: "aco4130", nome: "Aço 4130 (Cromoly)", e_mod_mpa: 205000.0, fy_mpa: 460.0, densidade_g_cm3: 7.85 },
    MaterialInfo { id: "inox304", nome: "Aço Inox 304", e_mod_mpa: 193000.0, fy_mpa: 215.0, densidade_g_cm3: 8.00 },
    MaterialInfo { id: "fibra_vidro", nome: "Fibra de Vidro (G10/FRP)", e_mod_mpa: 22000.0, fy_mpa: 240.0, densidade_g_cm3: 1.85 },
    MaterialInfo { id: "madeira", nome: "Compensado Naval", e_mod_mpa: 10000.0, fy_mpa: 35.0, densidade_g_cm3: 0.65 },
];

pub fn material_info(nome: &str) -> Result<MaterialInfo, String> {
    let k = nome.trim().to_lowercase().replace('_', "-").replace(' ', "-");
    let alias = match k.as_str() {
        "" | "pla" => "pla",
        "petg" => "petg",
        "petg-cf" | "petgcf" | "cf" => "petg-cf",
        "abs" => "abs",
        "asa" => "asa",
        "pc" | "policarbonato" => "pc",
        "nylon" | "pa" | "pa12" => "nylon",
        "tpu" => "tpu",
        "aluminio" | "alumínio" | "al" | "al6061" | "6061" => "aluminio",
        "aco" | "aço" | "steel" | "aco1020" | "aço1020" | "1020" => "aco",
        "aco-ca50" | "ca50" | "ca-50" => "aco_ca50",
        "aco4130" | "aço4130" | "4130" | "cromoly" | "chromoly" => "aco4130",
        "inox" | "inox304" | "304" => "inox304",
        "fibra-vidro" | "frp" | "g10" | "fibra" => "fibra_vidro",
        "madeira" | "compensado" | "plywood" => "madeira",
        outro => {
            let nomes: Vec<&str> = MATERIAIS.iter().map(|m| m.id).collect();
            return Err(format!(
                "material desconhecido '{outro}' (use: {})",
                nomes.join(", ")
            ));
        }
    };
    Ok(*MATERIAIS.iter().find(|m| m.id == alias).unwrap())
}

pub fn listar_materiais_json() -> Value {
    let arr: Vec<Value> = MATERIAIS
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.nome,
                "e_mpa": m.e_mod_mpa,
                "yield_mpa": m.fy_mpa,
                "density_g_cm3": m.densidade_g_cm3,
            })
        })
        .collect();
    json!(arr)
}

pub struct EsforcoParte {
    pub name: String,
    pub comprimento_mm: f64,
    pub secao_mm2: f64,
    pub inercia_mm4: f64,
    pub secao_real: bool,
    pub massa_g: f64,
    pub tensao_mpa: f64,
    pub flecha_mm: f64,
    pub fator: f64,
    pub flambagem_n: f64,
    pub fator_flambagem: f64,
    pub ok: bool,
}

pub struct Esforco {
    pub material: String,
    pub e_mod_mpa: f64,
    pub fy_mpa: f64,
    pub densidade_g_cm3: f64,
    pub infill: f64,
    pub carga_n: f64,
    pub engaste: bool,
    pub partes: Vec<EsforcoParte>,
}

/// Estimativa estrutural: para cada peça calcula o momento de inércia real da seção
/// transversal no plano do meio da peça (quando a seção é fechada e consistente); caso
/// contrário, usa seção quadrada equivalente (A = V/L, I = A²/12). Aceita `infill` (0.1..1.0)
/// para escalar rigidez/resistência/massa em peças impressas em 3D.
pub fn esforco(
    solids: &[Solid],
    carga_n: f64,
    mat: &str,
    eixo: Option<usize>,
    engaste: bool,
    infill: Option<f64>,
) -> Result<Esforco, String> {
    let m_info = material_info(mat)?;
    let inf = infill.unwrap_or(1.0).clamp(0.1, 1.0);
    // Aproximação para peças FDM com infill parcial (casca carrega boa parte da flexão).
    let fator_e = if inf >= 0.999 { 1.0 } else { 0.35 + 0.65 * inf };
    let fator_fy = if inf >= 0.999 { 1.0 } else { 0.40 + 0.60 * inf };
    let e_eff = m_info.e_mod_mpa * fator_e;
    let fy_eff = m_info.fy_mpa * fator_fy;
    let dens_eff = m_info.densidade_g_cm3 * (if inf >= 0.999 { 1.0 } else { 0.25 + 0.75 * inf });

    let mut partes = Vec::new();
    for s in solids.iter().filter(|s| s.visible) {
        let tris = geom::tris_do_csg(&s.csg);
        if tris.is_empty() {
            continue;
        }
        let mut mn = [f64::INFINITY; 3];
        let mut mx = [f64::NEG_INFINITY; 3];
        for t in &tris {
            for p in t {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
        }
        let (vol, _) = volume_e_cg(&tris);
        let e = eixo.unwrap_or_else(|| {
            let d = [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]];
            if d[0] >= d[1] && d[0] >= d[2] {
                0
            } else if d[1] >= d[2] {
                1
            } else {
                2
            }
        });
        let l = (mx[e] - mn[e]).max(1e-6);
        if vol <= 1e-9 || l <= 1e-6 {
            continue;
        }
        let mid = 0.5 * (mn[e] + mx[e]);
        let (a, i, c, secao_real) = if let Some((a_r, i_min, _i_max, c_r)) = inercia_secao(&tris, e, mid) {
            (a_r, i_min, c_r, true)
        } else {
            let a_eq = vol / l;
            (a_eq, a_eq * a_eq / 12.0, a_eq.sqrt() / 2.0, false)
        };
        let (m, flecha) = if engaste {
            (carga_n * l, carga_n * l.powi(3) / (3.0 * e_eff * i))
        } else {
            (carga_n * l / 4.0, carga_n * l.powi(3) / (48.0 * e_eff * i))
        };
        let tensao = m * c / i;
        let fator = if tensao > 1e-12 { fy_eff / tensao } else { f64::INFINITY };
        // Flambagem de Euler: P_cr = pi^2 * E * I / (K * L)^2 (K=2.0 engaste, K=1.0 bi-apoiada)
        let k_ef = if engaste { 2.0 } else { 1.0 };
        let kl = (k_ef * l).max(1e-6);
        let flambagem_n = std::f64::consts::PI.powi(2) * e_eff * i / (kl * kl);
        let fator_flambagem = if carga_n > 1e-12 { flambagem_n / carga_n } else { f64::INFINITY };
        let massa_g = (vol / 1000.0) * dens_eff;
        partes.push(EsforcoParte {
            name: s.name.clone(),
            comprimento_mm: l,
            secao_mm2: a,
            inercia_mm4: i,
            secao_real,
            massa_g,
            tensao_mpa: tensao,
            flecha_mm: flecha,
            fator,
            flambagem_n,
            fator_flambagem,
            ok: tensao <= fy_eff && flambagem_n >= carga_n,
        });
    }
    Ok(Esforco {
        material: m_info.id.to_string(),
        e_mod_mpa: e_eff,
        fy_mpa: fy_eff,
        densidade_g_cm3: dens_eff,
        infill: inf,
        carga_n,
        engaste,
        partes,
    })
}

pub fn esforco_json(e: &Esforco) -> Value {
    let ps: Vec<Value> = e
        .partes
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "length_mm": round2(p.comprimento_mm),
                "section_mm2": round2(p.secao_mm2),
                "inertia_mm4": round2(p.inercia_mm4),
                "real_section": p.secao_real,
                "mass_g": round2(p.massa_g),
                "stress_mpa": round3(p.tensao_mpa),
                "deflection_mm": round3(p.flecha_mm),
                "safety_factor": round2(p.fator.min(9999.0)),
                "buckling_load_n": round2(p.flambagem_n.min(9999999.0)),
                "buckling_sf": round2(p.fator_flambagem.min(9999.0)),
                "ok": p.ok,
            })
        })
        .collect();
    json!({
        "material": e.material,
        "e_mpa": round2(e.e_mod_mpa),
        "yield_mpa": round2(e.fy_mpa),
        "density_g_cm3": round3(e.densidade_g_cm3),
        "infill": round2(e.infill),
        "load_n": e.carga_n,
        "cantilever": e.engaste,
        "assumptions": "momento de inércia da seção transversal no meio da peça (fallback: seção quadrada equivalente A=V/L, I=A²/12); bi-apoiada ou engaste; infill parcial reduz E/Fy/densidade por fator empírico",
        "parts": ps,
    })
}

pub fn esforco_texto(e: &Esforco) -> String {
    let inf_txt = if e.infill < 0.999 {
        format!(", infill {:.0}%", e.infill * 100.0)
    } else {
        String::new()
    };
    let mut s = format!(
        "Esforço (estimativa, carga {:.1} N, {}{}, {}):\n",
        e.carga_n,
        e.material,
        inf_txt,
        if e.engaste { "em balanço (engaste)" } else { "bi-apoiada (carga no meio)" }
    );
    for p in &e.partes {
        let tipo_sec = if p.secao_real { "real" } else { "eq." };
        s.push_str(&format!(
            "- {:<14} L {:.1} mm | sec({tipo_sec}) {:.1} mm² | I {:.0} mm⁴ | {:.1} g | tensão {:.2} MPa (lim {:.0}) | flecha {:.2} mm | FS {:.1} | Pcr {:.0} N (FS_fl {:.1}){}\n",
            p.name,
            p.comprimento_mm,
            p.secao_mm2,
            p.inercia_mm4,
            p.massa_g,
            p.tensao_mpa,
            e.fy_mpa,
            p.flecha_mm,
            p.fator,
            p.flambagem_n.min(9999999.0),
            p.fator_flambagem.min(9999.0),
            if p.ok { "" } else { "  ATENÇÃO: acima do limite" }
        ));
    }
    s
}

// ---------- DFM para impressão 3D (overhangs e contato com a mesa) ----------

pub fn dfm_impressao(solids: &[Solid]) -> (Value, String) {
    let mut partes = Vec::new();
    let mut txt = String::new();
    let cos45 = (45.0_f64).to_radians().cos();
    let cos60 = (60.0_f64).to_radians().cos();
    for s in solids.iter().filter(|s| s.visible) {
        let tris = geom::tris_do_csg(&s.csg);
        if tris.is_empty() {
            continue;
        }
        let mut z_min = f64::INFINITY;
        let mut z_max = f64::NEG_INFINITY;
        for t in &tris {
            for p in t {
                z_min = z_min.min(p[2]);
                z_max = z_max.max(p[2]);
            }
        }
        let mut area_total = 0.0f64;
        let mut area_mesa = 0.0f64;
        let mut area_oh45 = 0.0f64;
        let mut area_oh60 = 0.0f64;
        for t in &tris {
            let n_raw = geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0]));
            let area = 0.5 * geom::norm(n_raw);
            if area < 1e-8 {
                continue;
            }
            area_total += area;
            let n = geom::normalize(n_raw);
            let z_avg = (t[0][2] + t[1][2] + t[2][2]) / 3.0;
            // Face apoiada na mesa (z próximo de z_min e normal para baixo)
            if (z_avg - z_min).abs() < 0.2 && n[2] < -0.9 {
                area_mesa += area;
                continue;
            }
            // Overhang: normal apontando para baixo acima de 45° / 60° em relação à vertical
            if n[2] < -cos45 {
                area_oh45 += area;
            }
            if n[2] < -(90.0_f64 - 60.0).to_radians().sin() && n[2] < -cos60 {
                // n[2] < -cos(30°) = -0.866 -> overhang > 60° da vertical (quase horizontal suspenso)
                if n[2] < -(30.0_f64).to_radians().cos() {
                    area_oh60 += area;
                }
            }
        }
        let denom = area_total.max(1e-6);
        let oh45_pct = (area_oh45 / denom) * 100.0;
        let oh60_pct = (area_oh60 / denom) * 100.0;
        let precisa_suporte = oh60_pct > 2.0;
        let pouca_aderencia = area_mesa < 100.0 && (z_max - z_min) > 20.0;
        partes.push(json!({
            "name": s.name,
            "height_mm": round2(z_max - z_min),
            "bed_contact_mm2": round2(area_mesa),
            "overhang_45_pct": round2(oh45_pct),
            "overhang_60_pct": round2(oh60_pct),
            "needs_support": precisa_suporte,
            "low_bed_adhesion": pouca_aderencia,
        }));
        if precisa_suporte || pouca_aderencia {
            let mut flags = Vec::new();
            if precisa_suporte {
                flags.push(format!("overhang>60° {:.1}% (suporte)", oh60_pct));
            }
            if pouca_aderencia {
                flags.push(format!("base pequena {:.0} mm² (brim)", area_mesa));
            }
            txt.push_str(&format!("- {}: {}\n", s.name, flags.join(", ")));
        }
    }
    let out_txt = if txt.is_empty() {
        String::new()
    } else {
        format!("DFM 3D (impressão):\n{txt}")
    };
    (json!(partes), out_txt)
}

/// Testa as 6 orientações ortogonais (±Z, ±X, ±Y para baixo) e ranqueia a melhor
/// para impressão 3D FDM (menor overhang > 60°, maior área de contato na mesa).
pub fn sugerir_orientacao_impressao(tris: &[[[f64; 3]; 3]]) -> Value {
    if tris.is_empty() {
        return json!({"ok": false, "erro": "peça vazia"});
    }
    let dirs: [(&str, [f64; 3], [f64; 3]); 6] = [
        ("atual (-Z para baixo)", [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]),
        ("invertida (+Z para baixo)", [0.0, 0.0, 1.0], [180.0, 0.0, 0.0]),
        ("deitada +X para baixo", [1.0, 0.0, 0.0], [0.0, 90.0, 0.0]),
        ("deitada -X para baixo", [-1.0, 0.0, 0.0], [0.0, -90.0, 0.0]),
        ("deitada +Y para baixo", [0.0, 1.0, 0.0], [-90.0, 0.0, 0.0]),
        ("deitada -Y para baixo", [0.0, -1.0, 0.0], [90.0, 0.0, 0.0]),
    ];
    let cos45 = (45.0_f64).to_radians().cos();
    let cos30 = (30.0_f64).to_radians().cos();
    let mut opcoes: Vec<(f64, Value)> = Vec::with_capacity(6);
    for (nome, down, rot) in dirs {
        let mut pmin = f64::INFINITY;
        let mut pmax = f64::NEG_INFINITY;
        for t in tris {
            for p in t {
                let h = -geom::dot(*p, down);
                pmin = pmin.min(h);
                pmax = pmax.max(h);
            }
        }
        let mut area_total = 0.0f64;
        let mut area_mesa = 0.0f64;
        let mut area_oh45 = 0.0f64;
        let mut area_oh60 = 0.0f64;
        for t in tris {
            let n_raw = geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0]));
            let area = 0.5 * geom::norm(n_raw);
            if area < 1e-8 {
                continue;
            }
            area_total += area;
            let n = geom::normalize(n_raw);
            let h_avg = -(geom::dot(t[0], down) + geom::dot(t[1], down) + geom::dot(t[2], down)) / 3.0;
            let alinhamento = geom::dot(n, down); // 1.0 = face apontando exatamente para a mesa
            if (h_avg - pmin).abs() < 0.25 && alinhamento > 0.9 {
                area_mesa += area;
                continue;
            }
            if alinhamento > cos45 {
                area_oh45 += area;
            }
            if alinhamento > cos30 {
                area_oh60 += area;
            }
        }
        let denom = area_total.max(1e-6);
        let oh45 = (area_oh45 / denom) * 100.0;
        let oh60 = (area_oh60 / denom) * 100.0;
        let altura = pmax - pmin;
        // Pontuação menor = melhor: penaliza muito overhang>60°, premia boa base na mesa.
        let score = oh60 * 10.0 + oh45 * 1.5 - (area_mesa / denom) * 40.0 + altura * 0.02;
        opcoes.push((
            score,
            json!({
                "orientation": nome,
                "recommended_rotate": rot,
                "height_mm": round2(altura),
                "bed_contact_mm2": round2(area_mesa),
                "overhang_45_pct": round2(oh45),
                "overhang_60_pct": round2(oh60),
                "needs_support": oh60 > 2.0,
                "score": round2(score),
            }),
        ));
    }
    opcoes.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let best = opcoes[0].1.clone();
    let ranked: Vec<Value> = opcoes.into_iter().map(|(_, v)| v).collect();
    json!({
        "ok": true,
        "best": best,
        "options": ranked,
    })
}

// ---------- conectividade (detecção de peças soltas / flutuando) ----------

/// Constrói o grafo de contato entre peças visíveis (tolerância `tol_mm`, padrão 1.5 mm)
/// usando poda por bbox + distância mínima real. Retorna lista de peças desconectadas do
/// maior componente (com a distância até o componente principal) e resumo JSON/texto.
pub fn conectividade(
    solids: &[Solid],
    tris_por_peca: &[Vec<[[f64; 3]; 3]>],
    bboxes: &[(usize, [f64; 3], [f64; 3])],
    colisoes: &[Value],
    tol_mm: f64,
) -> (Value, String, Vec<String>) {
    let n = bboxes.len();
    if n <= 1 {
        return (json!({"components": n, "floating": []}), String::new(), Vec::new());
    }
    let colide_par = |a: &str, b: &str| -> bool {
        colisoes.iter().any(|c| {
            let ca = c["a"].as_str().unwrap_or("");
            let cb = c["b"].as_str().unwrap_or("");
            (ca == a && cb == b) || (ca == b && cb == a)
        })
    };
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        let (ia, mina, maxa) = bboxes[i];
        for j in (i + 1)..n {
            let (ib, minb, maxb) = bboxes[j];
            if colide_par(&solids[ia].name, &solids[ib].name) {
                adj[i].push(j);
                adj[j].push(i);
                continue;
            }
            let mut gap2 = 0.0;
            for k in 0..3 {
                let g = if maxa[k] < minb[k] {
                    minb[k] - maxa[k]
                } else if maxb[k] < mina[k] {
                    mina[k] - maxb[k]
                } else {
                    0.0
                };
                gap2 += g * g;
            }
            if gap2 > tol_mm * tol_mm + 1e-6 {
                continue;
            }
            let d = dist_min(&tris_por_peca[ia], &tris_por_peca[ib]);
            if d <= tol_mm {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }
    // Encontra componentes conectados via BFS.
    let mut comp_id = vec![usize::MAX; n];
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for start in 0..n {
        if comp_id[start] != usize::MAX {
            continue;
        }
        let cid = comps.len();
        let mut fila = vec![start];
        comp_id[start] = cid;
        let mut members = Vec::new();
        while let Some(u) = fila.pop() {
            members.push(u);
            for &v in &adj[u] {
                if comp_id[v] == usize::MAX {
                    comp_id[v] = cid;
                    fila.push(v);
                }
            }
        }
        comps.push(members);
    }
    if comps.len() == 1 {
        return (json!({"components": 1, "connected": true, "floating": []}), String::new(), Vec::new());
    }
    // O componente principal é o que tem mais peças.
    let main_cid = comps
        .iter()
        .enumerate()
        .max_by_key(|(_, m)| m.len())
        .map(|(id, _)| id)
        .unwrap_or(0);
    let mut floating = Vec::new();
    let mut alertas = Vec::new();
    let mut txt = String::from("Conectividade (peças soltas / gaps):\n");
    for (cid, members) in comps.iter().enumerate() {
        if cid == main_cid {
            continue;
        }
        for &mi in members {
            let ia = bboxes[mi].0;
            let mut best_d = f64::INFINITY;
            let mut nearest = String::new();
            for &mj in &comps[main_cid] {
                let ib = bboxes[mj].0;
                let d = dist_min(&tris_por_peca[ia], &tris_por_peca[ib]);
                if d < best_d {
                    best_d = d;
                    nearest = solids[ib].name.clone();
                }
            }
            let d_r = round2(best_d);
            floating.push(json!({
                "part": solids[ia].name,
                "nearest_part": nearest,
                "gap_mm": d_r,
            }));
            let msg = format!(
                "peça solta: '{}' não encosta no conjunto principal (gap {:.2} mm até '{}')",
                solids[ia].name, best_d, nearest
            );
            txt.push_str(&format!("- {msg}\n"));
            alertas.push(msg);
        }
    }
    (
        json!({
            "components": comps.len(),
            "connected": false,
            "tolerance_mm": tol_mm,
            "floating": floating,
        }),
        txt,
        alertas,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tris_caixa(x: f64, y: f64, z: f64) -> Vec<[[f64; 3]; 3]> {
        // caixa simples por lista de triângulos (fora do csgrs)
        let _ = (x, y, z);
        Vec::new()
    }

    #[test]
    fn caixa_manifold_e_espessura() {
        // um cubo de 20 mm tem espessura 20 e malha manifold
        let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
        let h = 10.0;
        let c = [
            [-h, -h, -h],
            [h, -h, -h],
            [h, h, -h],
            [-h, h, -h],
            [-h, -h, h],
            [h, -h, h],
            [h, h, h],
            [-h, h, h],
        ];
        let f = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [2, 3, 7],
            [2, 7, 6],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        for t in f {
            tris.push([c[t[0]], c[t[1]], c[t[2]]]);
        }
        let _ = tris_caixa(0.0, 0.0, 0.0);
        let m = soldar(&tris);
        assert_eq!(manifold(&m), (0, 18));
        assert_eq!(auto_intersecao(&m), 0);
        let (emin, n) = espessura_min(&tris, 100);
        assert!(n > 0);
        assert!((emin - 20.0).abs() < 0.1, "espessura {emin}");
        // seção z=0: quadrado 20x20 → perímetro 80, 4 lados
        let s = secao_plano(&tris, 2, 0.0);
        let comp = comprimento_secao(&s);
        assert!((comp - 80.0).abs() < 1e-6, "comprimento {comp}");
    }
}
