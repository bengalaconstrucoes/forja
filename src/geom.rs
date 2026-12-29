// Geometria: sólidos, triângulos, métricas e exportação.
use csgrs::csg::CSG;
use csgrs::float_types::Real;
use nalgebra::Vector3;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub type Csg = CSG<()>;

#[derive(Clone)]
pub struct Solid {
    pub name: String,
    pub color: [u8; 3],
    pub csg: Csg,
    pub visible: bool,
    pub shape: String,
}

#[derive(Clone, Copy)]
pub struct Tri {
    pub p: [[f64; 3]; 3],
    pub color: [u8; 3],
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub volume: f64,
    pub area: f64,
    pub tris: usize,
}

pub const PALETA: [[u8; 3]; 8] = [
    [91, 141, 239],
    [240, 150, 60],
    [90, 200, 140],
    [225, 95, 120],
    [150, 120, 230],
    [235, 200, 80],
    [80, 190, 220],
    [200, 120, 90],
];

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
pub fn normalize(a: [f64; 3]) -> [f64; 3] {
    let l = norm(a);
    if l < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

fn pt(v: &nalgebra::Point3<Real>) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Triângulos de todas as peças visíveis.
pub fn triangulos(solids: &[Solid]) -> Vec<Tri> {
    let mut out = Vec::new();
    for s in solids.iter().filter(|s| s.visible) {
        for poly in &s.csg.polygons {
            for t in poly.triangulate() {
                let p = [pt(&t[0].pos), pt(&t[1].pos), pt(&t[2].pos)];
                if norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) > 1e-12 {
                    out.push(Tri { p, color: s.color });
                }
            }
        }
    }
    out
}

pub fn metricas(tris: &[Tri]) -> Option<Metrics> {
    if tris.is_empty() {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut vol = 0.0;
    let mut area = 0.0;
    for t in tris {
        for p in t.p {
            for k in 0..3 {
                if p[k] < min[k] {
                    min[k] = p[k];
                }
                if p[k] > max[k] {
                    max[k] = p[k];
                }
            }
        }
        let cr = cross(t.p[1], t.p[2]);
        vol += dot(t.p[0], cr) / 6.0;
        area += 0.5 * norm(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
    }
    Some(Metrics {
        min,
        max,
        volume: vol.abs(),
        area,
        tris: tris.len(),
    })
}

/// Caixa envolvente (min, max) de um sólido CSG.
pub fn bbox_csg(csg: &Csg) -> Option<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut achou = false;
    for poly in &csg.polygons {
        for v in &poly.vertices {
            let p = [v.pos.x, v.pos.y, v.pos.z];
            achou = true;
            for k in 0..3 {
                if p[k] < min[k] {
                    min[k] = p[k];
                }
                if p[k] > max[k] {
                    max[k] = p[k];
                }
            }
        }
    }
    if achou { Some((min, max)) } else { None }
}

pub fn volume_csg(csg: &Csg) -> f64 {
    let mut vol = 0.0;
    for poly in &csg.polygons {
        for t in poly.triangulate() {
            let a = pt(&t[0].pos);
            let b = pt(&t[1].pos);
            let c = pt(&t[2].pos);
            vol += dot(a, cross(b, c)) / 6.0;
        }
    }
    vol.abs()
}

/// Exporta STL binário (mm).
pub fn exportar_stl(tris: &[Tri], path: &Path) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    let mut head = [0u8; 80];
    let txt = b"Forja - STL binario - unidade mm";
    head[..txt.len()].copy_from_slice(txt);
    w.write_all(&head)?;
    w.write_all(&(tris.len() as u32).to_le_bytes())?;
    for t in tris {
        let n = normalize(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
        for v in n {
            w.write_all(&(v as f32).to_le_bytes())?;
        }
        for p in t.p {
            for v in p {
                w.write_all(&(v as f32).to_le_bytes())?;
            }
        }
        w.write_all(&0u16.to_le_bytes())?;
    }
    w.flush()
}

/// Exporta OBJ (um grupo por peça) em milímetros, Z-up.
pub fn exportar_obj(solids: &[Solid], path: &Path) -> std::io::Result<()> {
    exportar_obj_com_unidade(solids, path, 1.0, false, "mm")
}

/// Exporta OBJ com escala (ex.: 0.001 para metros, 0.1 para cm) e conversão opcional Z-up -> Y-up
/// (ideal para importar direto no Blender sem mexer em Scale nem Forward/Up).
pub fn exportar_obj_com_unidade(
    solids: &[Solid],
    path: &Path,
    escala: f64,
    y_up: bool,
    rotulo_unidade: &str,
) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    writeln!(
        w,
        "# Forja - unidade {rotulo_unidade}{}",
        if y_up { " (Y-up para Blender)" } else { " (Z-up)" }
    )?;
    let mut base_v = 1usize;
    let mut base_n = 1usize;
    let cos_crease = (42.0_f64).to_radians().cos();
    for s in solids.iter().filter(|s| s.visible) {
        writeln!(w, "o {}", s.name)?;
        let mut faces: Vec<[[f64; 3]; 3]> = Vec::new();
        let mut f_norms: Vec<[f64; 3]> = Vec::new();
        for poly in &s.csg.polygons {
            for t in poly.triangulate() {
                let a = pt(&t[0].pos);
                let b = pt(&t[1].pos);
                let c = pt(&t[2].pos);
                let n_raw = cross(sub(b, a), sub(c, a));
                if norm(n_raw) <= 1e-12 {
                    continue;
                }
                let tr = |p: [f64; 3]| -> [f64; 3] {
                    if y_up {
                        [p[0] * escala, p[2] * escala, -p[1] * escala]
                    } else {
                        [p[0] * escala, p[1] * escala, p[2] * escala]
                    }
                };
                let (ta, tb, tc) = (tr(a), tr(b), tr(c));
                let tn = normalize(cross(sub(tb, ta), sub(tc, ta)));
                faces.push([ta, tb, tc]);
                f_norms.push(tn);
            }
        }
        // Agrupa vértices próximos para calcular normais suaves respeitando vincos (> 42°).
        let q_scale = if y_up { 1e6 } else { 1e3 };
        let key_of = |p: [f64; 3]| -> (i64, i64, i64) {
            ((p[0] * q_scale).round() as i64, (p[1] * q_scale).round() as i64, (p[2] * q_scale).round() as i64)
        };
        let mut pos_list: Vec<[f64; 3]> = Vec::new();
        let mut v_map: std::collections::HashMap<(i64, i64, i64), usize> = std::collections::HashMap::new();
        let mut f_vidx: Vec<[usize; 3]> = Vec::with_capacity(faces.len());
        let mut v_faces: Vec<Vec<usize>> = Vec::new();
        for (fi, f) in faces.iter().enumerate() {
            let mut ids = [0usize; 3];
            for k in 0..3 {
                let ch = key_of(f[k]);
                let id = *v_map.entry(ch).or_insert_with(|| {
                    pos_list.push(f[k]);
                    v_faces.push(Vec::new());
                    pos_list.len() - 1
                });
                ids[k] = id;
                v_faces[id].push(fi);
            }
            f_vidx.push(ids);
        }
        for p in &pos_list {
            writeln!(w, "v {:.6} {:.6} {:.6}", p[0], p[1], p[2])?;
        }
        for (fi, ids) in f_vidx.iter().enumerate() {
            let fn0 = f_norms[fi];
            for &vid in ids {
                let mut acc = [0.0f64; 3];
                for &nfi in &v_faces[vid] {
                    let nf = f_norms[nfi];
                    if dot(fn0, nf) >= cos_crease {
                        acc[0] += nf[0];
                        acc[1] += nf[1];
                        acc[2] += nf[2];
                    }
                }
                let sn = if norm(acc) > 1e-9 { normalize(acc) } else { fn0 };
                writeln!(w, "vn {:.5} {:.5} {:.5}", sn[0], sn[1], sn[2])?;
            }
        }
        for (i, ids) in f_vidx.iter().enumerate() {
            let v0 = base_v + ids[0];
            let v1 = base_v + ids[1];
            let v2 = base_v + ids[2];
            let n0 = base_n + i * 3;
            writeln!(w, "f {v0}//{n0} {v1}//{} {v2}//{}", n0 + 1, n0 + 2)?;
        }
        base_v += pos_list.len();
        base_n += faces.len() * 3;
    }
    w.flush()
}

pub fn vetor(x: f64, y: f64, z: f64) -> Vector3<Real> {
    Vector3::new(x, y, z)
}

// ---------- colisão entre malhas densas (sem BSP) ----------

pub fn tris_do_csg(csg: &Csg) -> Vec<[[f64; 3]; 3]> {
    let mut out = Vec::new();
    for poly in &csg.polygons {
        for t in poly.triangulate() {
            let p = [pt(&t[0].pos), pt(&t[1].pos), pt(&t[2].pos)];
            out.push(p);
        }
    }
    out
}

/// Interseção raio-triângulo (Möller–Trumbore) com margens: exige baricêntricas
/// estritamente dentro do triângulo (`eps_bary`) e `tt` no intervalo (`t_min`, `t_max`).
/// As margens evitam contar toques em aresta/vértice como penetração.
fn raio_tri(o: [f64; 3], d: [f64; 3], t: &[[f64; 3]; 3], eps_bary: f64, t_min: f64, t_max: f64) -> Option<f64> {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let h = cross(d, e2);
    let a = dot(e1, h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = sub(o, t[0]);
    let u = f * dot(s, h);
    if u <= eps_bary || u >= 1.0 - eps_bary {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(d, q);
    if v <= eps_bary || u + v >= 1.0 - eps_bary {
        return None;
    }
    let tt = f * dot(e2, q);
    if tt > t_min && tt < t_max {
        Some(tt)
    } else {
        None
    }
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul3(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// Distância ao quadrado de um ponto a um triângulo (Ericson, Real-Time Collision Detection).
fn ponto_tri_dist2(p: [f64; 3], t: &[[f64; 3]; 3]) -> f64 {
    let a = t[0];
    let b = t[1];
    let c = t[2];
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return dot(ap, ap);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return dot(bp, bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = add3(a, mul3(ab, v));
        let d = sub(p, q);
        return dot(d, d);
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return dot(cp, cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = add3(a, mul3(ac, w));
        let d = sub(p, q);
        return dot(d, d);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = add3(b, mul3(sub(c, b), w));
        let d = sub(p, q);
        return dot(d, d);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = add3(a, add3(mul3(ab, v), mul3(ac, w)));
    let d = sub(p, q);
    dot(d, d)
}

fn tri_caixa(t: &[[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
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

/// Colisão entre duas malhas por teste direto (vértice dentro + aresta cruzando face),
/// usado quando as malhas são densas demais para a BSP do csgrs (subdivide/shell).
/// Contatos apenas encostados (faces coplanares, tangência, arestas compartilhadas)
/// não contam como colisão: só há colisão com penetração real (vértice estritamente
/// dentro e afastado da superfície oposta, ou aresta cruzando o interior de uma face).
pub fn malhas_colidem(a: &Csg, b: &Csg) -> bool {
    let ta = tris_do_csg(a);
    let tb = tris_do_csg(b);
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    // Tolerância de contato (mm): pontos a menos disso da outra superfície são toque, não invasão.
    const CONTATO2: f64 = 1e-8; // (1e-4 mm)^2
    let dir = [1.0, 0.0037, 0.0029];
    let dentro = |p: [f64; 3], tris: &[[[f64; 3]; 3]]| -> bool {
        let mut n = 0usize;
        for t in tris {
            if ponto_tri_dist2(p, t) < CONTATO2 {
                return false; // ponto encostado na superfície: contato
            }
            if raio_tri(p, dir, t, 1e-9, 1e-9, f64::INFINITY).is_some() {
                n += 1;
            }
        }
        n % 2 == 1
    };
    let (pequena, grande): (&Vec<[[f64; 3]; 3]>, &Vec<[[f64; 3]; 3]>) = if ta.len() <= tb.len() {
        (&ta, &tb)
    } else {
        (&tb, &ta)
    };
    // Vértices e centroides da malha menor contra a maior. O centroide pega sobreposições
    // parciais em que nenhum vértice cai dentro (ex.: duas barras com faces coplanares
    // que se penetram só num trecho).
    for t in pequena.iter() {
        let c = [
            (t[0][0] + t[1][0] + t[2][0]) / 3.0,
            (t[0][1] + t[1][1] + t[2][1]) / 3.0,
            (t[0][2] + t[1][2] + t[2][2]) / 3.0,
        ];
        if dentro(c, grande) || dentro(t[0], grande) {
            return true;
        }
    }
    // Arestas cruzando faces (com poda por caixa envolvente). Só conta cruzamento
    // estritamente interior à aresta e à face (toques em quina/borda são ignorados).
    let caixas: Vec<([f64; 3], [f64; 3])> = grande.iter().map(tri_caixa).collect();
    let eps = 1e-7;
    for ts in pequena.iter() {
        let (mn, mx) = tri_caixa(ts);
        for (j, tg) in grande.iter().enumerate() {
            let (gmn, gmx) = caixas[j];
            if (0..3).any(|k| mn[k] > gmx[k] + eps || gmn[k] > mx[k] + eps) {
                continue;
            }
            let mut cruza = false;
            for i in 0..3 {
                let o = ts[i];
                let d = sub(ts[(i + 1) % 3], o);
                if raio_tri(o, d, tg, 1e-6, 1e-5, 1.0 - 1e-5).is_some() {
                    cruza = true;
                    break;
                }
            }
            if !cruza {
                for i in 0..3 {
                    let o = tg[i];
                    let d = sub(tg[(i + 1) % 3], o);
                    if raio_tri(o, d, ts, 1e-6, 1e-5, 1.0 - 1e-5).is_some() {
                        cruza = true;
                        break;
                    }
                }
            }
            if cruza {
                return true;
            }
        }
    }
    false
}

// ---------- exportação 3MF multi-corpo (zip sem compressão) ----------

fn crc32(dados: &[u8]) -> u32 {
    let mut tabela = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        tabela[i as usize] = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for b in dados {
        c = tabela[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// Zip mínimo (método 0 = armazenado) com os itens (nome, conteúdo).
pub fn zip_armazenado(itens: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut centrais: Vec<u8> = Vec::new();
    let hora = 0u16;
    let data = ((2026u16 - 1980) << 9) | (1 << 5) | 1;
    for (nome, dados) in itens {
        let crc = crc32(dados);
        let off = out.len() as u32;
        let n = nome.as_bytes();
        // local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&hora.to_le_bytes());
        out.extend_from_slice(&data.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        out.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(dados);
        // central directory header
        centrais.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        centrais.extend_from_slice(&20u16.to_le_bytes());
        centrais.extend_from_slice(&20u16.to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&hora.to_le_bytes());
        centrais.extend_from_slice(&data.to_le_bytes());
        centrais.extend_from_slice(&crc.to_le_bytes());
        centrais.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        centrais.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        centrais.extend_from_slice(&(n.len() as u16).to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&0u16.to_le_bytes());
        centrais.extend_from_slice(&0u32.to_le_bytes());
        centrais.extend_from_slice(&off.to_le_bytes());
        centrais.extend_from_slice(n);
    }
    let inicio_cd = out.len() as u32;
    let tam_cd = centrais.len() as u32;
    out.extend_from_slice(&centrais);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(itens.len() as u16).to_le_bytes());
    out.extend_from_slice(&(itens.len() as u16).to_le_bytes());
    out.extend_from_slice(&tam_cd.to_le_bytes());
    out.extend_from_slice(&inicio_cd.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 3MF multi-corpo: um objeto por peça visível, com nome, cor, forma, volume e frames de montagem.
#[cfg(test)]
mod tests_colisao {
    use super::*;

    fn barra(x0: f64, x1: f64) -> Csg {
        Csg::cube(x1 - x0, 10.0, 10.0, None).translate(vetor(0.5 * (x0 + x1), 0.0, 0.0))
    }

    #[test]
    fn contato_nao_e_colisao_mas_penetracao_e() {
        let a = barra(0.0, 10.0);
        let encostada = barra(10.0, 20.0);
        assert!(!malhas_colidem(&a, &encostada), "faces encostadas nao sao colisao");
        let invadindo = barra(9.0, 20.0);
        assert!(malhas_colidem(&a, &invadindo), "sobreposicao real deve colidir");
    }
}

pub fn exportar_3mf(solids: &[Solid], path: &Path, titulo: &str, metadados: &[(String, String)]) -> Result<(), String> {
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"pt-BR\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n");
    xml.push_str("<metadata name=\"Title\">");
    xml.push_str(&xml_esc(if titulo.is_empty() { "Forja" } else { titulo }));
    xml.push_str("</metadata>\n<metadata name=\"Application\">Forja 0.1.0</metadata>\n<metadata name=\"Forja:unit\">millimeter</metadata>\n");
    for (k, v) in metadados {
        xml.push_str(&format!("<metadata name=\"Forja:{}\">{}</metadata>\n", xml_esc(k), xml_esc(v)));
    }
    xml.push_str("<resources>\n");
    let mut corpos: Vec<(usize, String, String, [[f64; 3]; 2])> = Vec::new();
    let mut id = 0usize;
    for s in solids.iter().filter(|s| s.visible) {
        let mut tris: Vec<([[f64; 3]; 3], [u8; 3])> = Vec::new();
        for poly in &s.csg.polygons {
            for t in poly.triangulate() {
                let p = [pt(&t[0].pos), pt(&t[1].pos), pt(&t[2].pos)];
                if norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) > 1e-12 {
                    tris.push((p, s.color));
                }
            }
        }
        if tris.is_empty() {
            continue;
        }
        let mut mn = [f64::INFINITY; 3];
        let mut mx = [f64::NEG_INFINITY; 3];
        for (t, _) in &tris {
            for p in t {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
        }
        id += 1;
        let cor = format!("#{:02x}{:02x}{:02x}", s.color[0], s.color[1], s.color[2]);
        let vol = volume_csg(&s.csg);
        xml.push_str(&format!(
            "<object id=\"{id}\" type=\"model\" name=\"{}\" partnumber=\"{}\">\n<metadatagroup>\n",
            xml_esc(&s.name),
            xml_esc(&s.name)
        ));
        xml.push_str(&format!("<metadata name=\"color\">{cor}</metadata>\n"));
        xml.push_str(&format!("<metadata name=\"shape\">{}</metadata>\n", xml_esc(&s.shape)));
        xml.push_str(&format!("<metadata name=\"volume_mm3\">{:.2}</metadata>\n", vol));
        xml.push_str("</metadatagroup>\n<mesh><vertices>\n");
        let mut idx = 0usize;
        for (t, _) in &tris {
            for p in t {
                xml.push_str(&format!("<vertex x=\"{:.4}\" y=\"{:.4}\" z=\"{:.4}\"/>\n", p[0], p[1], p[2]));
            }
            let _ = idx;
            idx += 3;
        }
        xml.push_str("</vertices><triangles>\n");
        let mut vi = 0usize;
        for _ in &tris {
            xml.push_str(&format!("<triangle v1=\"{vi}\" v2=\"{}\" v3=\"{}\"/>\n", vi + 1, vi + 2));
            vi += 3;
        }
        xml.push_str("</triangles></mesh>\n</object>\n");
        corpos.push((id, s.name.clone(), s.shape.clone(), [mn, mx]));
    }
    xml.push_str("</resources>\n<build>\n");
    for (id, _, _, _) in &corpos {
        xml.push_str(&format!("<item objectid=\"{id}\"/>\n"));
    }
    xml.push_str("</build>\n</model>\n");

    let content_types = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#.as_bytes().to_vec();
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#.as_bytes().to_vec();
    let zip = zip_armazenado(&[
        ("[Content_Types].xml".to_string(), content_types),
        ("_rels/.rels".to_string(), rels),
        ("3D/3dmodel.model".to_string(), xml.into_bytes()),
    ]);
    std::fs::write(path, zip).map_err(|e| format!("não consegui escrever {}: {e}", path.display()))
}
