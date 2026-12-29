// Cena: leitura do JSON e avaliação (constrói os sólidos com CSG).
use crate::geom::{self, Csg, Solid, PALETA};
use csgrs::csg::CSG;
use csgrs::plane::Plane;
use csgrs::polygon::Polygon;
use csgrs::vertex::Vertex;
use nalgebra::{Point3, Vector3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub unit: Option<String>,
    /// Parâmetros reutilizáveis: {"cel_l": 75.5, "parede": 3.0} (usados como "$cel_l + 2*$parede").
    #[serde(default)]
    pub params: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    pub parts: Vec<Part>,
    /// Crítico (checks antes de exportar): {"espessura_min":0.8,"bloquear":true,"manifold":true,"auto_intersecao":true,"ativo":true}
    #[serde(default)]
    pub critico: Option<CriticoSpec>,
    /// Cortes para o relatório: [{"eixo":"z","pos":24}]
    #[serde(default)]
    pub cortes: Option<Vec<CorteSpec>>,
    /// Estimativa preliminar de esforço/flexão: {"carga_n":20,"material":"pla","eixo":"x","engaste":false}
    #[serde(default)]
    pub esforco: Option<EsforcoSpec>,
    /// Testes de voo/aero/sustentação: {"cd":1.0,"area_m2":0.02,"velocidades_kmh":[20,40,60],
    /// "asa":{"envergadura_mm":1000,"corda_mm":180,"cl_max":1.2}}
    #[serde(default, alias = "aero")]
    pub voo: Option<VooSpec>,
    #[serde(default)]
    pub termica: Option<TermicaSpec>,
    #[serde(default)]
    pub aerodinamica: Option<CenaAeroSpec>,
    #[serde(default)]
    pub projeto: Option<crate::projeto::ProjetoSpec>,
    #[serde(default)]
    pub engenharia: Option<crate::engenharia::Engenharia>,
    #[serde(default)]
    pub suprimentos: Option<crate::suprimentos::Suprimentos>,
    #[serde(default)] pub solar: Option<crate::solar::Solar>,
    #[serde(default)] pub orcamento: Option<crate::orcamento::Orcamento>,
}

/// Modelo térmico concentrado. A massa pode vir da cena inteira.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct TermicaSpec {
    pub potencia_w: f64,
    pub ambiente_c: f64,
    pub area_mm2: f64,
    pub h_w_m2k: f64,
    pub calor_especifico_j_kgk: f64,
    pub massa_g: Option<f64>,
    pub espessura_mm: Option<f64>,
    pub condutividade_w_mk: Option<f64>,
    pub inicial_c: Option<f64>,
    pub tempo_s: Option<f64>,
    pub limite_c: Option<f64>,
}

/// Carga de escoamento externo com Cd fornecido pelo usuário.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CenaAeroSpec {
    pub cd: f64,
    pub velocidades_kmh: Vec<f64>,
    pub eixo: Option<String>,
    pub area_m2: Option<f64>,
    pub comprimento_mm: Option<f64>,
    pub densidade_kg_m3: Option<f64>,
    pub viscosidade_pa_s: Option<f64>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct CriticoSpec {
    #[serde(default)]
    pub ativo: Option<bool>,
    #[serde(default)]
    pub manifold: Option<bool>,
    #[serde(default)]
    pub auto_intersecao: Option<bool>,
    #[serde(default)]
    pub espessura_min: Option<f64>,
    #[serde(default)]
    pub bloquear: Option<bool>,
}

fn padrao_eixo_z() -> String {
    "z".into()
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct CorteSpec {
    #[serde(default = "padrao_eixo_z")]
    pub eixo: String,
    pub pos: f64,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct EsforcoSpec {
    pub carga_n: f64,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub eixo: Option<String>,
    #[serde(default)]
    pub engaste: Option<bool>,
    #[serde(default)]
    pub infill: Option<f64>,
}

/// Encaixe declarado: {"ref":"casco","folga":0.2}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct MateSpec {
    #[serde(rename = "ref")]
    pub alvo: String,
    #[serde(default)]
    pub folga: Option<f64>,
}

/// Nó/frame de montagem: {"origem":[x,y,z],"eixo":[x,y,z]}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct FrameSpec {
    #[serde(default)]
    pub origem: Option<[f64; 3]>,
    #[serde(default)]
    pub eixo: Option<[f64; 3]>,
}

fn padrao_op() -> String {
    "add".to_string()
}

/// Item de perfil/caminho: ponto 2D [x,y] ou 3D [x,y,z], arco (XY) ou curva de Bézier cúbica (2D ou 3D).
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum ProfileItem {
    Ponto([f64; 2]),
    Ponto3([f64; 3]),
    Arco {
        arc: [f64; 3],
        #[serde(default)]
        start: f64,
        #[serde(default)]
        end: f64,
        #[serde(default)]
        segments: Option<usize>,
    },
    Curva {
        curve: [[f64; 2]; 3],
        #[serde(default)]
        segments: Option<usize>,
    },
    Curva3 {
        curve: [[f64; 3]; 3],
        #[serde(default)]
        segments: Option<usize>,
    },
}

/// Espelho: "x" | ["x","y"] | {"axis":"x","plane":0}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum MirrorSpec {
    Eixo(String),
    Eixos(Vec<String>),
    Plano {
        axis: String,
        #[serde(default)]
        plane: f64,
    },
}

/// Padrão: {"count":4,"step":[20,0,0]} ou {"count":6,"axis":"z","center":[0,0,0],"angle":360,"start":0}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum ArraySpec {
    Linear {
        count: usize,
        step: [f64; 3],
    },
    Circular {
        count: usize,
        #[serde(default)]
        axis: Option<String>,
        #[serde(default)]
        center: Option<[f64; 3]>,
        #[serde(default)]
        angle: Option<f64>,
        #[serde(default)]
        start: Option<f64>,
    },
}

/// Encaixe relativo: "base.top" ou {"ref":"base","face":"top","offset":[0,0,0],"own":"bottom"}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum AnchorSpec {
    Texto(String),
    Detalhe {
        #[serde(rename = "ref")]
        alvo: String,
        #[serde(default)]
        face: Option<String>,
        #[serde(default)]
        offset: Option<[f64; 3]>,
        #[serde(default)]
        own: Option<String>,
    },
}

/// Tampas do loft: "dome" (ambas) ou {"start":"dome","end":"flat","height":30}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum CapSpec {
    Texto(String),
    Detalhe {
        #[serde(default)]
        start: Option<String>,
        #[serde(default)]
        end: Option<String>,
        #[serde(default)]
        height: Option<f64>,
    },
}

/// Afinamento do sweep: 0.6 | [[0,1.0],[1,0.6]] | [[0,1.0,1.0],[1,0.6,0.8]] (t, escala_u, escala_v)
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum TaperSpec {
    Numero(f64),
    Lista(Vec<Vec<f64>>),
}

/// Casca oca: 2.5 | {"thickness":2.5,"open":["bottom"]}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum ShellSpec {
    Numero(f64),
    Detalhe {
        thickness: f64,
        #[serde(default)]
        open: Option<Vec<String>>,
    },
}

/// Subdivisão: 2 | {"levels":2,"crease_angle":35}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum SubdivideSpec {
    Numero(u32),
    Detalhe {
        levels: u32,
        #[serde(default)]
        crease_angle: Option<f64>,
    },
}

/// Seção do loft: profile livre (pontos/arcos/curvas), ou size [x,y], ou radius, em at [x,y,z].
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Section {
    #[serde(default)]
    pub profile: Option<Vec<ProfileItem>>,
    #[serde(default)]
    pub size: Option<[f64; 2]>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub at: Option<[f64; 3]>,
    #[serde(default, alias = "rotation")]
    pub rotate: Option<f64>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Part {
    #[serde(default)]
    pub name: String,
    #[serde(default = "padrao_op")]
    pub op: String,
    #[serde(default)]
    pub target: String,
    #[serde(default, alias = "type", alias = "kind")]
    pub shape: String,
    #[serde(default, alias = "dims", alias = "dimensions")]
    pub size: Option<Vec<f64>>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default, alias = "tube")]
    pub radius2: Option<f64>,
    #[serde(default)]
    pub inner_radius: Option<f64>,
    #[serde(default)]
    pub thickness: Option<f64>,
    #[serde(default)]
    pub angle: Option<f64>,
    #[serde(default)]
    pub from: Option<[f64; 3]>,
    #[serde(default)]
    pub to: Option<[f64; 3]>,
    #[serde(default)]
    pub bend_radius: Option<f64>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub counterbore_radius: Option<f64>,
    #[serde(default)]
    pub counterbore_depth: Option<f64>,
    #[serde(default)]
    pub metric: Option<String>,
    #[serde(default)]
    pub fit: Option<String>,
    #[serde(default)]
    pub head: Option<String>,
    #[serde(default)]
    pub teeth: Option<usize>,
    #[serde(default)]
    pub module: Option<f64>,
    #[serde(default)]
    pub bore_radius: Option<f64>,
    #[serde(default)]
    pub groove_radius: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub profile: Option<Vec<ProfileItem>>,
    #[serde(default)]
    pub path: Option<Vec<ProfileItem>>,
    #[serde(default)]
    pub sections: Option<Vec<Section>>,
    #[serde(default)]
    pub cap: Option<CapSpec>,
    #[serde(default)]
    pub taper: Option<TaperSpec>,
    #[serde(default)]
    pub twist: Option<f64>,
    #[serde(default)]
    pub shell: Option<ShellSpec>,
    #[serde(default)]
    pub subdivide: Option<SubdivideSpec>,
    #[serde(default)]
    pub closed: Option<bool>,
    #[serde(default)]
    pub fillet: Option<f64>,
    #[serde(default)]
    pub chamfer: Option<f64>,
    #[serde(default)]
    pub mirror: Option<MirrorSpec>,
    #[serde(default)]
    pub array: Option<ArraySpec>,
    #[serde(default)]
    pub anchor: Option<AnchorSpec>,
    #[serde(default)]
    pub segments: Option<usize>,
    #[serde(default)]
    pub stacks: Option<usize>,
    #[serde(default, alias = "position", alias = "pos")]
    pub at: Option<Vec<f64>>,
    #[serde(default, alias = "rotation")]
    pub rotate: Option<Vec<f64>>,
    #[serde(default)]
    pub scale: Option<Vec<f64>>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub visible: Option<bool>,
    #[serde(default)]
    pub note: Option<String>,
    /// Encaixe declarado com outra peça: {"ref":"casco","folga":0.2}
    #[serde(default)]
    pub mate: Option<MateSpec>,
    /// Frame de montagem (origem/eixo) deste nó: {"origem":[0,0,0],"eixo":[0,0,1]}
    #[serde(default)]
    pub frame: Option<FrameSpec>,
    /// Item do catálogo de peças prontas ("lipo_6s_1300", "motor_2207_1750kv"...).
    /// Completa forma/tamanho/cor se não forem declarados e usa o peso real do item.
    #[serde(default, alias = "peca", alias = "item")]
    pub catalogo: Option<String>,
    /// Peso real da peça em gramas (sobrepõe o cálculo por densidade do material).
    #[serde(default)]
    pub peso_g: Option<f64>,
    /// Folga (mm) de encaixe para formas paramétricas (battery_tray, dovetail, snap_clip).
    #[serde(default)]
    pub folga: Option<f64>,
    /// Parede (mm) para battery_tray, dovetail (fêmea) e snap_clip.
    #[serde(default)]
    pub parede: Option<f64>,
    /// Largura da abertura (mm) do snap_clip.
    #[serde(default)]
    pub abertura: Option<f64>,
    /// Variante da forma (ex.: dovetail "macho" | "femea").
    #[serde(default)]
    pub tipo: Option<String>,
}

pub struct SceneResult {
    pub solids: Vec<Solid>,
    pub ops: usize,
}

/// Caminho único de leitura de uma cena em texto (CLI, servidor, hot-reload e MCP):
/// remove BOM UTF-8 (comum em arquivos salvos no Bloco de Notas/PowerShell), expande
/// `params`/expressões (`$var`, `=expr`) e desserializa em `Scene`.
pub fn interpretar_cena(texto: &str) -> Result<Scene, String> {
    let limpo = texto.trim_start_matches('\u{feff}');
    let raw: serde_json::Value =
        serde_json::from_str(limpo).map_err(|e| format!("JSON inválido: {e}"))?;
    let exp = crate::params::expandir_cena(&raw).map_err(|e| format!("erro em params: {e}"))?;
    serde_json::from_value::<Scene>(exp).map_err(|e| format!("cena inválida: {e}"))
}

fn forma_norm(s: &str) -> String {
    s.trim().to_lowercase()
}

fn op_norm(s: &str) -> Result<&'static str, String> {
    match forma_norm(s).as_str() {
        "" | "add" | "criar" | "novo" | "new" => Ok("add"),
        "union" | "unir" | "somar" | "juntar" => Ok("union"),
        "subtract" | "subtrair" | "cortar" | "difference" | "diferenca" => Ok("subtract"),
        "intersect" | "intersecao" | "intersection" => Ok("intersect"),
        outro => Err(format!(
            "op desconhecida '{outro}' (use add, union, subtract ou intersect)"
        )),
    }
}

fn cor_hex(s: &str) -> Result<[u8; 3], String> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return Err(format!("cor inválida '{s}' (use #rrggbb)"));
    }
    let r = u8::from_str_radix(&h[0..2], 16).map_err(|_| format!("cor inválida '{s}'"))?;
    let g = u8::from_str_radix(&h[2..4], 16).map_err(|_| format!("cor inválida '{s}'"))?;
    let b = u8::from_str_radix(&h[4..6], 16).map_err(|_| format!("cor inválida '{s}'"))?;
    Ok([r, g, b])
}

fn num(v: Option<f64>, padrao: f64, campo: &str) -> Result<f64, String> {
    match v {
        None => Ok(padrao),
        Some(x) if !x.is_finite() => Err(format!("'{campo}' precisa ser um número finito")),
        Some(x) => Ok(x),
    }
}

fn vetor3(v: &Option<Vec<f64>>, campo: &str, padrao: [f64; 3]) -> Result<[f64; 3], String> {
    match v {
        None => Ok(padrao),
        Some(a) => {
            if a.len() != 3 {
                return Err(format!("'{campo}' precisa ter 3 números [x, y, z]"));
            }
            if a.iter().any(|x| !x.is_finite()) {
                return Err(format!("'{campo}' precisa de números finitos"));
            }
            Ok([a[0], a[1], a[2]])
        }
    }
}

fn positivo(v: f64, campo: &str) -> Result<f64, String> {
    if v > 0.0 {
        Ok(v)
    } else {
        Err(format!("'{campo}' precisa ser maior que zero (recebido {v})"))
    }
}

fn eixo_idx(s: &str, campo: &str) -> Result<usize, String> {
    match s.trim().to_lowercase().as_str() {
        "x" => Ok(0),
        "y" => Ok(1),
        "z" => Ok(2),
        outro => Err(format!("'{campo}' inválido '{outro}' (use x, y ou z)")),
    }
}

// ---------- vetores 3D auxiliares ----------

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn esc3(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

// ---------- perfis 2D com pontos, arcos e curvas de Bézier ----------

fn push_unico(pts: &mut Vec<[f64; 2]>, p: [f64; 2]) {
    if let Some(u) = pts.last() {
        if (u[0] - p[0]).abs() < 1e-9 && (u[1] - p[1]).abs() < 1e-9 {
            return;
        }
    }
    pts.push(p);
}

fn push_unico3(pts: &mut Vec<[f64; 3]>, p: [f64; 3]) {
    if let Some(u) = pts.last() {
        if (u[0] - p[0]).abs() < 1e-9 && (u[1] - p[1]).abs() < 1e-9 && (u[2] - p[2]).abs() < 1e-9 {
            return;
        }
    }
    pts.push(p);
}

fn area2(pts: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..pts.len() {
        let p = pts[i];
        let q = pts[(i + 1) % pts.len()];
        a += p[0] * q[1] - q[0] * p[1];
    }
    a
}

fn expandir_perfil(itens: &[ProfileItem], campo: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for (i, it) in itens.iter().enumerate() {
        match it {
            ProfileItem::Ponto(p) => {
                if !p[0].is_finite() || !p[1].is_finite() {
                    return Err(format!("{campo}[{i}] tem coordenadas inválidas"));
                }
                push_unico(&mut pts, *p);
            }
            ProfileItem::Ponto3(_) => {
                return Err(format!(
                    "{campo}[{i}]: ponto [x,y,z] só vale no 'path' do sweep; aqui use [x,y]"
                ));
            }
            ProfileItem::Arco { arc, start, end, segments } => {
                let [cx, cy, r] = *arc;
                if !cx.is_finite() || !cy.is_finite() || !r.is_finite() || r <= 0.0 {
                    return Err(format!("{campo}[{i}]: 'arc' precisa ser [cx, cy, raio] com raio > 0"));
                }
                if !start.is_finite() || !end.is_finite() {
                    return Err(format!("{campo}[{i}]: 'start'/'end' do arco precisam ser finitos"));
                }
                let a0 = *start;
                let mut a1 = *end;
                if (a1 - a0).abs() < 1e-9 {
                    a1 = a0 + 360.0; // arco completo
                }
                let n = segments.unwrap_or(16).clamp(2, 512);
                for k in 0..=n {
                    let ang = (a0 + (a1 - a0) * k as f64 / n as f64).to_radians();
                    push_unico(&mut pts, [cx + r * ang.cos(), cy + r * ang.sin()]);
                }
            }
            ProfileItem::Curva { curve, segments } => {
                let Some(&p0) = pts.last() else {
                    return Err(format!(
                        "{campo}[{i}]: 'curve' precisa de um ponto anterior no perfil (o início da curva)"
                    ));
                };
                let [c1, c2, p3] = *curve;
                if [c1, c2, p3].iter().any(|q| !q[0].is_finite() || !q[1].is_finite()) {
                    return Err(format!("{campo}[{i}]: 'curve' tem coordenadas inválidas"));
                }
                let n = segments.unwrap_or(16).clamp(2, 512);
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let u = 1.0 - t;
                    let b0 = u * u * u;
                    let b1 = 3.0 * u * u * t;
                    let b2 = 3.0 * u * t * t;
                    let b3 = t * t * t;
                    push_unico(
                        &mut pts,
                        [
                            b0 * p0[0] + b1 * c1[0] + b2 * c2[0] + b3 * p3[0],
                            b0 * p0[1] + b1 * c1[1] + b2 * c2[1] + b3 * p3[1],
                        ],
                    );
                }
            }
            ProfileItem::Curva3 { .. } => {
                return Err(format!(
                    "{campo}[{i}]: 'curve' 3D só vale no 'path' do sweep; aqui use curvas 2D"
                ));
            }
        }
    }
    if pts.len() > 1 {
        let a = pts[0];
        let b = *pts.last().unwrap();
        if (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9 {
            pts.pop();
        }
    }
    Ok(pts)
}

/// Caminho do sweep: aceita pontos 2D/3D, arcos (XY) e curvas de Bézier 2D/3D.
fn expandir_caminho3(itens: &[ProfileItem], campo: &str) -> Result<Vec<[f64; 3]>, String> {
    let mut pts: Vec<[f64; 3]> = Vec::new();
    for (i, it) in itens.iter().enumerate() {
        match it {
            ProfileItem::Ponto(p) => {
                if !p[0].is_finite() || !p[1].is_finite() {
                    return Err(format!("{campo}[{i}] tem coordenadas inválidas"));
                }
                push_unico3(&mut pts, [p[0], p[1], 0.0]);
            }
            ProfileItem::Ponto3(p) => {
                if p.iter().any(|v| !v.is_finite()) {
                    return Err(format!("{campo}[{i}] tem coordenadas inválidas"));
                }
                push_unico3(&mut pts, *p);
            }
            ProfileItem::Arco { arc, start, end, segments } => {
                let [cx, cy, r] = *arc;
                if !cx.is_finite() || !cy.is_finite() || !r.is_finite() || r <= 0.0 {
                    return Err(format!("{campo}[{i}]: 'arc' precisa ser [cx, cy, raio] com raio > 0"));
                }
                if !start.is_finite() || !end.is_finite() {
                    return Err(format!("{campo}[{i}]: 'start'/'end' do arco precisam ser finitos"));
                }
                let a0 = *start;
                let mut a1 = *end;
                if (a1 - a0).abs() < 1e-9 {
                    a1 = a0 + 360.0;
                }
                let n = segments.unwrap_or(16).clamp(2, 512);
                for k in 0..=n {
                    let ang = (a0 + (a1 - a0) * k as f64 / n as f64).to_radians();
                    push_unico3(&mut pts, [cx + r * ang.cos(), cy + r * ang.sin(), 0.0]);
                }
            }
            ProfileItem::Curva { curve, segments } => {
                let Some(&p0) = pts.last() else {
                    return Err(format!(
                        "{campo}[{i}]: 'curve' precisa de um ponto anterior no caminho"
                    ));
                };
                let [c1, c2, p3] = *curve;
                if [c1, c2, p3].iter().any(|q| !q[0].is_finite() || !q[1].is_finite()) {
                    return Err(format!("{campo}[{i}]: 'curve' tem coordenadas inválidas"));
                }
                let n = segments.unwrap_or(16).clamp(2, 512);
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let u = 1.0 - t;
                    let b0 = u * u * u;
                    let b1 = 3.0 * u * u * t;
                    let b2 = 3.0 * u * t * t;
                    let b3 = t * t * t;
                    push_unico3(
                        &mut pts,
                        [
                            b0 * p0[0] + b1 * c1[0] + b2 * c2[0] + b3 * p3[0],
                            b0 * p0[1] + b1 * c1[1] + b2 * c2[1] + b3 * p3[1],
                            p0[2],
                        ],
                    );
                }
            }
            ProfileItem::Curva3 { curve, segments } => {
                let Some(&p0) = pts.last() else {
                    return Err(format!(
                        "{campo}[{i}]: 'curve' precisa de um ponto anterior no caminho"
                    ));
                };
                let [c1, c2, p3] = *curve;
                if [c1, c2, p3].iter().any(|q| q.iter().any(|v| !v.is_finite())) {
                    return Err(format!("{campo}[{i}]: 'curve' tem coordenadas inválidas"));
                }
                let n = segments.unwrap_or(16).clamp(2, 512);
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let u = 1.0 - t;
                    let b0 = u * u * u;
                    let b1 = 3.0 * u * u * t;
                    let b2 = 3.0 * u * t * t;
                    let b3 = t * t * t;
                    push_unico3(
                        &mut pts,
                        [
                            b0 * p0[0] + b1 * c1[0] + b2 * c2[0] + b3 * p3[0],
                            b0 * p0[1] + b1 * c1[1] + b2 * c2[1] + b3 * p3[1],
                            b0 * p0[2] + b1 * c1[2] + b2 * c2[2] + b3 * p3[2],
                        ],
                    );
                }
            }
        }
    }
    Ok(pts)
}

fn chanfrar(pts: &[[f64; 2]], c: f64) -> Result<Vec<[f64; 2]>, String> {
    if !c.is_finite() || c <= 0.0 {
        return Err("'chamfer' precisa ser maior que zero".into());
    }
    let n = pts.len();
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let d = pts[(i + 1) % n];
        let l1 = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let l2 = ((d[0] - b[0]).powi(2) + (d[1] - b[1]).powi(2)).sqrt();
        if l1 < 1e-9 || l2 < 1e-9 {
            push_unico(&mut out, b);
            continue;
        }
        let t = c.min(0.49 * l1).min(0.49 * l2);
        let p1 = [b[0] + (a[0] - b[0]) / l1 * t, b[1] + (a[1] - b[1]) / l1 * t];
        let p2 = [b[0] + (d[0] - b[0]) / l2 * t, b[1] + (d[1] - b[1]) / l2 * t];
        push_unico(&mut out, p1);
        push_unico(&mut out, p2);
    }
    Ok(out)
}

fn arredondar(pts: &[[f64; 2]], r: f64) -> Result<Vec<[f64; 2]>, String> {
    if !r.is_finite() || r <= 0.0 {
        return Err("'fillet' precisa ser maior que zero".into());
    }
    let n = pts.len();
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let d = pts[(i + 1) % n];
        let l1 = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        let l2 = ((d[0] - b[0]).powi(2) + (d[1] - b[1]).powi(2)).sqrt();
        if l1 < 1e-9 || l2 < 1e-9 {
            push_unico(&mut out, b);
            continue;
        }
        let u = [(a[0] - b[0]) / l1, (a[1] - b[1]) / l1];
        let v = [(d[0] - b[0]) / l2, (d[1] - b[1]) / l2];
        let cosang = (u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0);
        let theta = cosang.acos();
        if theta < 1e-3 || (std::f64::consts::PI - theta).abs() < 1e-3 {
            push_unico(&mut out, b);
            continue;
        }
        let half = theta / 2.0;
        let mut t = r / half.tan();
        t = t.min(0.49 * l1).min(0.49 * l2);
        let r_eff = t * half.tan();
        let p1 = [b[0] + u[0] * t, b[1] + u[1] * t];
        let p2 = [b[0] + v[0] * t, b[1] + v[1] * t];
        let bx = u[0] + v[0];
        let by = u[1] + v[1];
        let bl = (bx * bx + by * by).sqrt();
        if bl < 1e-9 {
            push_unico(&mut out, b);
            continue;
        }
        let dist = r_eff / half.sin();
        let cx = b[0] + bx / bl * dist;
        let cy = b[1] + by / bl * dist;
        let a1 = (p1[1] - cy).atan2(p1[0] - cx);
        let mut a2 = (p2[1] - cy).atan2(p2[0] - cx);
        let mut diff = a2 - a1;
        while diff > std::f64::consts::PI {
            diff -= 2.0 * std::f64::consts::PI;
        }
        while diff < -std::f64::consts::PI {
            diff += 2.0 * std::f64::consts::PI;
        }
        a2 = a1 + diff;
        let segs = ((theta.to_degrees() / 12.0).ceil() as usize).clamp(2, 32);
        for k in 0..=segs {
            let ang = a1 + (a2 - a1) * k as f64 / segs as f64;
            push_unico(&mut out, [cx + r_eff * ang.cos(), cy + r_eff * ang.sin()]);
        }
    }
    Ok(out)
}

fn perfil_final(perfil: &[ProfileItem], p: &Part, campo: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut pts = expandir_perfil(perfil, campo)?;
    if pts.len() < 3 {
        return Err(format!("'{campo}' precisa de pelo menos 3 pontos [x, y]"));
    }
    if area2(&pts).abs() < 1e-9 {
        return Err(format!("'{campo}' tem área zero (pontos colineares?)"));
    }
    if area2(&pts) < 0.0 {
        pts.reverse();
    }
    match (&p.fillet, &p.chamfer) {
        (Some(_), Some(_)) => Err("use 'fillet' ou 'chamfer', não os dois na mesma peça".into()),
        (Some(r), None) => arredondar(&pts, *r),
        (None, Some(c)) => chanfrar(&pts, *c),
        (None, None) => Ok(pts),
    }
}

// ---------- montagem de polígonos 3D (loft e sweep) ----------

fn normal3(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<[f64; 3]> {
    let n = geom::cross(geom::sub(b, a), geom::sub(c, a));
    let l = geom::norm(n);
    if l < 1e-12 {
        None
    } else {
        Some([n[0] / l, n[1] / l, n[2] / l])
    }
}

fn poligono3(pts: &[[f64; 3]]) -> Option<Polygon<()>> {
    if pts.len() < 3 {
        return None;
    }
    // Acha um trio não colinear para a normal.
    let n = normal3(pts[0], pts[1], pts[2])
        .or_else(|| (3..pts.len()).find_map(|k| normal3(pts[0], pts[1], pts[k])))?;
    let nv = Vector3::new(n[0], n[1], n[2]);
    let p0 = Point3::new(pts[0][0], pts[0][1], pts[0][2]);
    let verts: Vec<Vertex> = pts
        .iter()
        .map(|q| Vertex::new(Point3::new(q[0], q[1], q[2]), nv))
        .collect();
    Some(Polygon {
        vertices: verts,
        open: false,
        metadata: None,
        plane: Plane { normal: nv, w: nv.dot(&p0.coords) },
    })
}

fn triangulo_ou_quad(mut polys: Vec<Polygon<()>>, pts: &[[f64; 3]], tri: bool) -> Vec<Polygon<()>> {
    if tri {
        if let Some(pg) = poligono3(pts) {
            polys.push(pg);
        }
    } else {
        let quad = [pts[0], pts[1], pts[2], pts[3]];
        // Quad só fica como quad se for plano de verdade: a BSP do csgrs usa
        // EPSILON 1e-12 em f64 e um quad torto trava a construção do nó. Torto vira dois triângulos.
        let plano = match normal3(quad[0], quad[1], quad[2]).or_else(|| normal3(quad[0], quad[2], quad[3])) {
            Some(n) => [quad[1], quad[2], quad[3]]
                .iter()
                .all(|p| geom::dot(n, geom::sub(*p, quad[0])).abs() < 1e-7),
            None => false,
        };
        if plano {
            if let Some(pg) = poligono3(&quad) {
                polys.push(pg);
            }
        } else {
            if let Some(pg) = poligono3(&quad[0..3]) {
                polys.push(pg);
            }
            if let Some(pg) = poligono3(&[quad[0], quad[2], quad[3]]) {
                polys.push(pg);
            }
        }
    }
    polys
}

#[derive(Clone, Copy)]
enum CapTipo {
    Plana,
    Apex([f64; 3]),
}

/// Liga seções (listas de pontos com o mesmo número de vértices) com laterais e tampas.
fn solido_por_secoes(
    secoes: &[Vec<[f64; 3]>],
    fechado: bool,
    cap_ini: CapTipo,
    cap_fim: CapTipo,
) -> Result<Csg, String> {
    let mut polys: Vec<Polygon<()>> = Vec::new();
    let m = secoes.len();
    if m < 2 {
        return Err("precisa de pelo menos 2 seções".into());
    }
    let k = secoes[0].len();
    for s in secoes {
        if s.len() != k {
            return Err("seções com números de vértices diferentes".into());
        }
    }
    let pares = if fechado { m } else { m - 1 };
    for i in 0..pares {
        let a = &secoes[i];
        let b = &secoes[(i + 1) % m];
        for j in 0..k {
            let j1 = (j + 1) % k;
            polys = triangulo_ou_quad(polys, &[a[j], a[j1], b[j1], b[j]], false);
        }
    }
    if !fechado {
        // Tampa/domo inicial (normal para baixo) e final (normal para cima).
        let ini = &secoes[0];
        match cap_ini {
            CapTipo::Apex(ap) => {
                for j in 0..k {
                    polys = triangulo_ou_quad(polys, &[ap, ini[(j + 1) % k], ini[j]], true);
                }
            }
            CapTipo::Plana => {
                let mut rev: Vec<[f64; 3]> = ini.clone();
                rev.reverse();
                if let Some(pg) = poligono3(&rev) {
                    if pg.vertices.len() <= 4 {
                        polys.push(pg);
                    } else {
                        for t in pg.triangulate() {
                            let tri = [
                                [t[0].pos.x, t[0].pos.y, t[0].pos.z],
                                [t[1].pos.x, t[1].pos.y, t[1].pos.z],
                                [t[2].pos.x, t[2].pos.y, t[2].pos.z],
                            ];
                            if let Some(tp) = poligono3(&tri) {
                                polys.push(tp);
                            }
                        }
                    }
                }
            }
        }
        let fim = &secoes[m - 1];
        match cap_fim {
            CapTipo::Apex(ap) => {
                for j in 0..k {
                    polys = triangulo_ou_quad(polys, &[ap, fim[j], fim[(j + 1) % k]], true);
                }
            }
            CapTipo::Plana => {
                if let Some(pg) = poligono3(fim) {
                    if pg.vertices.len() <= 4 {
                        polys.push(pg);
                    } else {
                        for t in pg.triangulate() {
                            let tri = [
                                [t[0].pos.x, t[0].pos.y, t[0].pos.z],
                                [t[1].pos.x, t[1].pos.y, t[1].pos.z],
                                [t[2].pos.x, t[2].pos.y, t[2].pos.z],
                            ];
                            if let Some(tp) = poligono3(&tri) {
                                polys.push(tp);
                            }
                        }
                    }
                }
            }
        }
    }
    if polys.is_empty() {
        return Err("geometria degenerada (sem faces)".into());
    }
    Ok(CSG::from_polygons(&polys))
}

// ---------- loft polimórfico ----------

fn secao_2d(s: &Section, i: usize) -> Result<Vec<[f64; 2]>, String> {
    match (&s.profile, &s.size, &s.radius) {
        (Some(pr), None, None) => {
            let mut pts = expandir_perfil(pr, &format!("sections[{i}].profile"))?;
            if pts.len() < 3 {
                return Err(format!("sections[{i}].profile precisa de pelo menos 3 pontos"));
            }
            if area2(&pts).abs() < 1e-9 {
                return Err(format!("sections[{i}].profile tem área zero"));
            }
            if area2(&pts) < 0.0 {
                pts.reverse();
            }
            Ok(pts)
        }
        (None, Some(sz), None) => {
            positivo(sz[0], &format!("sections[{i}].size[0]"))?;
            positivo(sz[1], &format!("sections[{i}].size[1]"))?;
            let (hx, hy) = (sz[0] / 2.0, sz[1] / 2.0);
            Ok(vec![[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]])
        }
        (None, None, Some(r)) => {
            positivo(*r, &format!("sections[{i}].radius"))?;
            let n = 64;
            let mut pts = Vec::with_capacity(n);
            for k in 0..n {
                let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                pts.push([r * a.cos(), r * a.sin()]);
            }
            Ok(pts)
        }
        _ => Err(format!(
            "sections[{i}]: use exatamente um de 'profile' (lista de pontos/arcos/curvas), 'size' [x,y] ou 'radius'"
        )),
    }
}

/// Frações de arco de cada vértice de um polígono fechado (0..1), as frações
/// dos cantos (mudança de direção > 12°) e o comprimento total.
fn fracoes_fechado(pts: &[[f64; 2]]) -> (Vec<f64>, Vec<f64>, f64) {
    let n = pts.len();
    let mut acc = vec![0.0; n];
    let mut total = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        acc[i] = total;
        total += l;
    }
    let frac_all: Vec<f64> = acc.iter().map(|s| if total > 0.0 { s / total } else { 0.0 }).collect();
    let mut cantos: Vec<f64> = vec![0.0];
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let lu = (u[0] * u[0] + u[1] * u[1]).sqrt();
        let lv = (v[0] * v[0] + v[1] * v[1]).sqrt();
        if lu < 1e-12 || lv < 1e-12 {
            continue;
        }
        let cosang = ((u[0] * v[0] + u[1] * v[1]) / (lu * lv)).clamp(-1.0, 1.0);
        if cosang.acos() > 12.0f64.to_radians() && frac_all[i] > 1e-9 {
            cantos.push(frac_all[i]);
        }
    }
    (frac_all, cantos, total)
}

/// Ponto da polilinha fechada na fração de comprimento t (0..1), interpolando
/// entre os vértices originais (as amostras de arco/Bézier são preservadas).
fn amostrar_fechado(pts: &[[f64; 2]], frac: &[f64], total: f64, t: f64) -> [f64; 2] {
    let n = frac.len();
    let mut t = t - t.floor();
    if t < 0.0 {
        t += 1.0;
    }
    for i in 0..n {
        let a = frac[i];
        let b = if i + 1 < n { frac[i + 1] } else { frac[0] + 1.0 };
        if t >= a && t < b {
            let len = (b - a) * total;
            let pa = pts[i];
            let pb = pts[(i + 1) % n];
            if len < 1e-12 {
                return pa;
            }
            let k = (t - a) * total / len;
            return [pa[0] + (pb[0] - pa[0]) * k, pa[1] + (pb[1] - pa[1]) * k];
        }
    }
    pts[0]
}

/// Reamostra todas as seções para o mesmo número de vértices, preservando os cantos
/// de todas elas (os cantos entram como parâmetros comuns; o resto é preenchido).
fn reamostrar_secoes(polys: &[Vec<[f64; 2]>], alvo: usize) -> Result<Vec<Vec<[f64; 2]>>, String> {
    let mut infos: Vec<(Vec<f64>, f64)> = Vec::new();
    let mut conjunto: BTreeSet<i64> = BTreeSet::new();
    for poly in polys {
        let (frac_all, cantos, total) = fracoes_fechado(poly);
        for f in &cantos {
            conjunto.insert((f * 1_000_000.0).round() as i64);
        }
        infos.push((frac_all, total));
    }
    if conjunto.len() > 400 {
        return Err(format!(
            "loft: perfis com cantos demais ({} parâmetros); reduza arcos/curvas ou 'segments'",
            conjunto.len()
        ));
    }
    // Funde parâmetros quase coincidentes (cantos de seções diferentes caem a ~1e-4 de
    // distância): senão cada seção ganha vértices quase iguais e o loft nasce com
    // micro-arestas (slivers) que furam shell/manifold.
    let mut fund: Vec<f64> = Vec::new();
    for k in &conjunto {
        let f = *k as f64 / 1_000_000.0;
        if fund.last().map(|l| f - l >= 0.0015).unwrap_or(true) {
            fund.push(f);
        }
    }
    if fund.len() > 1 && fund[0] + 1.0 - *fund.last().unwrap() < 0.0015 {
        fund.pop();
    }
    let mut params: Vec<f64> = fund;
    let n_min = 56usize;
    let alvo = alvo.max(n_min).max(params.len()).min(512);
    if params.len() > alvo {
        return Err("loft: seções com parâmetros demais; reduza os segmentos das curvas".into());
    }
    while params.len() < alvo {
        // parte o maior intervalo circular ao meio
        let mut melhor = -1.0;
        let mut bi = 0usize;
        for i in 0..params.len() {
            let a = params[i];
            let b = if i + 1 < params.len() { params[i + 1] } else { params[0] + 1.0 };
            if b - a > melhor {
                melhor = b - a;
                bi = i;
            }
        }
        let mut mid = params[bi] + melhor / 2.0;
        if mid >= 1.0 {
            mid -= 1.0;
        }
        params.push(mid);
        params.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut out = Vec::with_capacity(polys.len());
    for (poly, (frac_all, total)) in polys.iter().zip(infos.iter()) {
        let pts: Vec<[f64; 2]> = params.iter().map(|t| amostrar_fechado(poly, frac_all, *total, *t)).collect();
        out.push(pts);
    }
    Ok(out)
}

fn cap_texto(s: &str, campo: &str) -> Result<String, String> {
    match s.trim().to_lowercase().as_str() {
        "" | "flat" | "plana" | "plano" | "reta" => Ok("flat".into()),
        "dome" | "domo" | "arredondada" | "nariz" => Ok("dome".into()),
        outro => Err(format!("'cap.{campo}' inválido '{outro}' (use flat ou dome)")),
    }
}

fn construir_loft(p: &Part) -> Result<Csg, String> {
    let secs = p
        .sections
        .as_ref()
        .ok_or_else(|| "loft precisa de 'sections': [{\"profile\":[...] | \"size\":[x,y] | \"radius\":r, \"at\":[x,y,z]}]".to_string())?;
    if secs.len() < 2 {
        return Err("loft precisa de pelo menos 2 seções em 'sections'".into());
    }
    let mut dados: Vec<(Vec<[f64; 2]>, [f64; 3], f64)> = Vec::new();
    for (i, s) in secs.iter().enumerate() {
        let at = s.at.unwrap_or([0.0, 0.0, 0.0]);
        if at.iter().any(|v| !v.is_finite()) {
            return Err(format!("sections[{i}]: 'at' inválido"));
        }
        let rot = s.rotate.unwrap_or(0.0);
        if !rot.is_finite() {
            return Err(format!("sections[{i}]: 'rotate' inválido"));
        }
        let pts2 = secao_2d(s, i)?;
        dados.push((pts2, at, rot));
    }
    dados.sort_by(|a, b| a.1[2].partial_cmp(&b.1[2]).unwrap_or(std::cmp::Ordering::Equal));
    for i in 1..dados.len() {
        if (dados[i].1[2] - dados[i - 1].1[2]).abs() < 1e-9 {
            return Err("loft: duas seções com o mesmo z em 'at' (a altura precisa variar)".into());
        }
    }
    let polys2: Vec<Vec<[f64; 2]>> = dados.iter().map(|d| d.0.clone()).collect();
    let reamostradas = reamostrar_secoes(&polys2, p.segments.unwrap_or(64))?;

    let mut secoes: Vec<Vec<[f64; 3]>> = Vec::with_capacity(dados.len());
    for (i, (_, at, rot)) in dados.iter().enumerate() {
        let rad = rot.to_radians();
        let (c, s) = (rad.cos(), rad.sin());
        let sec: Vec<[f64; 3]> = reamostradas[i]
            .iter()
            .map(|q| [at[0] + q[0] * c - q[1] * s, at[1] + q[0] * s + q[1] * c, at[2]])
            .collect();
        secoes.push(sec);
    }

    // Tampas (flat | dome) com altura opcional.
    let (mut cap_i, mut cap_f, mut cap_h) = ("flat".to_string(), "flat".to_string(), None::<f64>);
    if let Some(cs) = &p.cap {
        match cs {
            CapSpec::Texto(t) => {
                let c = cap_texto(t, "text")?;
                cap_i = c.clone();
                cap_f = c;
            }
            CapSpec::Detalhe { start, end, height } => {
                if let Some(s) = start {
                    cap_i = cap_texto(s, "start")?;
                }
                if let Some(e) = end {
                    cap_f = cap_texto(e, "end")?;
                }
                if let Some(h) = height {
                    if !h.is_finite() || *h <= 0.0 {
                        return Err("'cap.height' precisa ser maior que zero".into());
                    }
                    cap_h = Some(*h);
                }
            }
        }
    }
    let caixa_xy = |sec: &[[f64; 3]]| -> ([f64; 2], f64) {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        let mut soma = [0.0; 2];
        for q in sec {
            min[0] = min[0].min(q[0]);
            min[1] = min[1].min(q[1]);
            max[0] = max[0].max(q[0]);
            max[1] = max[1].max(q[1]);
            soma[0] += q[0];
            soma[1] += q[1];
        }
        let n = sec.len() as f64;
        let cxy = [soma[0] / n, soma[1] / n];
        (cxy, (max[0] - min[0]).max(max[1] - min[1]))
    };
    let k_aneis = 6usize;
    let mut cap_ini = CapTipo::Plana;
    let mut cap_fim = CapTipo::Plana;
    if cap_i == "dome" {
        let (cxy, dim) = caixa_xy(&secoes[0]);
        let z0 = secoes[0][0][2];
        let h = cap_h.unwrap_or(0.35 * dim.max(1.0));
        let mut aneis: Vec<Vec<[f64; 3]>> = Vec::new();
        for kk in (1..k_aneis).rev() {
            let a = kk as f64 * (std::f64::consts::FRAC_PI_2) / k_aneis as f64;
            let sc = a.cos();
            let z = z0 - h * a.sin();
            let anel: Vec<[f64; 3]> = secoes[0]
                .iter()
                .map(|q| [cxy[0] + (q[0] - cxy[0]) * sc, cxy[1] + (q[1] - cxy[1]) * sc, z])
                .collect();
            aneis.push(anel);
        }
        aneis.append(&mut secoes);
        secoes = aneis;
        cap_ini = CapTipo::Apex([cxy[0], cxy[1], z0 - h]);
    }
    if cap_f == "dome" {
        let ult = secoes.last().unwrap().clone();
        let (cxy, dim) = caixa_xy(&ult);
        let z1 = ult[0][2];
        let h = cap_h.unwrap_or(0.35 * dim.max(1.0));
        for kk in 1..k_aneis {
            let a = kk as f64 * (std::f64::consts::FRAC_PI_2) / k_aneis as f64;
            let sc = a.cos();
            let z = z1 + h * a.sin();
            let anel: Vec<[f64; 3]> = ult
                .iter()
                .map(|q| [cxy[0] + (q[0] - cxy[0]) * sc, cxy[1] + (q[1] - cxy[1]) * sc, z])
                .collect();
            secoes.push(anel);
        }
        cap_fim = CapTipo::Apex([cxy[0], cxy[1], z1 + h]);
    }
    solido_por_secoes(&secoes, false, cap_ini, cap_fim)
}

// ---------- sweep com caminho 3D, taper e twist ----------

fn tabela_taper(p: &Part) -> Result<Vec<(f64, f64, f64)>, String> {
    let Some(spec) = &p.taper else {
        return Ok(Vec::new());
    };
    let mut tab: Vec<(f64, f64, f64)> = Vec::new();
    match spec {
        TaperSpec::Numero(s) => {
            if !s.is_finite() || *s <= 0.0 {
                return Err("'taper' precisa ser maior que zero".into());
            }
            tab.push((0.0, 1.0, 1.0));
            tab.push((1.0, *s, *s));
        }
        TaperSpec::Lista(v) => {
            if v.is_empty() {
                return Err("'taper' vazio (use lista [[t, escala], ...] ou [[t, escala_u, escala_v], ...])".into());
            }
            for (i, e) in v.iter().enumerate() {
                let (t, sw, sh) = match e.len() {
                    2 => (e[0], e[1], e[1]),
                    3 => (e[0], e[1], e[2]),
                    _ => return Err(format!("taper[{i}]: use [t, escala] ou [t, escala_u, escala_v]")),
                };
                if !t.is_finite() || !sw.is_finite() || !sh.is_finite() || sw <= 0.0 || sh <= 0.0 {
                    return Err(format!("taper[{i}]: t finito e escalas > 0"));
                }
                tab.push((t, sw, sh));
            }
            tab.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        }
    }
    Ok(tab)
}

fn escala_em(tab: &[(f64, f64, f64)], t: f64) -> (f64, f64) {
    if tab.is_empty() {
        return (1.0, 1.0);
    }
    if t <= tab[0].0 {
        return (tab[0].1, tab[0].2);
    }
    let ult = tab[tab.len() - 1];
    if t >= ult.0 {
        return (ult.1, ult.2);
    }
    for i in 0..tab.len() - 1 {
        let a = tab[i];
        let b = tab[i + 1];
        if t >= a.0 && t <= b.0 {
            let k = if (b.0 - a.0).abs() < 1e-12 { 0.0 } else { (t - a.0) / (b.0 - a.0) };
            return (a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k);
        }
    }
    (ult.1, ult.2)
}

fn construir_sweep(p: &Part) -> Result<Csg, String> {
    let perfil = p
        .profile
        .as_ref()
        .ok_or_else(|| "sweep precisa de 'profile' (seção 2D transversal, ex. quadrado [[-3,-3],[3,-3],[3,3],[-3,3]])".to_string())?;
    let caminho = p
        .path
        .as_ref()
        .ok_or_else(|| "sweep precisa de 'path': pontos [x,y] ou [x,y,z], arcos e curvas (2D/3D)".to_string())?;
    let sec2 = perfil_final(perfil, p, "profile")?;
    let mut cam = expandir_caminho3(caminho, "path")?;
    if cam.len() < 2 {
        return Err("'path' precisa de pelo menos 2 pontos".into());
    }
    let fecha = p.closed.unwrap_or(false);
    if !fecha && cam.len() > 2 {
        let a = cam[0];
        let b = *cam.last().unwrap();
        if geom::norm(geom::sub(a, b)) < 1e-6 {
            cam.pop();
        }
    }
    let n = cam.len();
    if fecha && n < 3 {
        return Err("'path' fechado precisa de pelo menos 3 pontos".into());
    }
    // Tangente suavizada em cada ponto do caminho.
    let mut tang: Vec<[f64; 3]> = Vec::with_capacity(n);
    for i in 0..n {
        let mut t = [0.0, 0.0, 0.0];
        if i > 0 || fecha {
            let a = cam[(i + n - 1) % n];
            let b = cam[i];
            let d = geom::sub(b, a);
            let l = geom::norm(d);
            if l > 1e-12 {
                t = add3(t, esc3(d, 1.0 / l));
            }
        }
        if i + 1 < n || fecha {
            let a = cam[i];
            let b = cam[(i + 1) % n];
            let d = geom::sub(b, a);
            let l = geom::norm(d);
            if l > 1e-12 {
                t = add3(t, esc3(d, 1.0 / l));
            }
        }
        let l = geom::norm(t);
        if l < 1e-9 {
            return Err(format!("'path': pontos repetidos ou curva sem direção no ponto {i}"));
        }
        tang.push(esc3(t, 1.0 / l));
    }
    // Quadros que acompanham a curva (transporte paralelo: sem giro do perfil).
    let mut e1s: Vec<[f64; 3]> = Vec::with_capacity(n);
    let mut e2s: Vec<[f64; 3]> = Vec::with_capacity(n);
    let mut e1 = geom::normalize(geom::cross(tang[0], [0.0, 0.0, 1.0]));
    if geom::norm(geom::cross(tang[0], [0.0, 0.0, 1.0])) < 1e-9 {
        e1 = [1.0, 0.0, 0.0];
    }
    for i in 0..n {
        if i > 0 {
            // Rotação mínima que leva tang[i-1] em tang[i] (Rodrigues).
            let a = tang[i - 1];
            let b = tang[i];
            let c = geom::dot(a, b).clamp(-1.0, 1.0);
            let axis = geom::cross(a, b);
            let s = geom::norm(axis);
            if s > 1e-12 {
                let k = esc3(axis, 1.0 / s);
                let kd = geom::dot(k, e1);
                let kx = geom::cross(k, e1);
                e1 = add3(add3(esc3(e1, c), esc3(kx, s)), esc3(k, kd * (1.0 - c)));
            }
        }
        // Reortogonaliza em relação à tangente atual.
        let proj = geom::dot(e1, tang[i]);
        e1 = geom::normalize(geom::sub(e1, esc3(tang[i], proj)));
        if geom::norm(geom::sub(e1, esc3(tang[i], proj))) < 1e-9 {
            let alt = geom::cross(tang[i], [0.0, 0.0, 1.0]);
            e1 = if geom::norm(alt) > 1e-9 {
                geom::normalize(alt)
            } else {
                [1.0, 0.0, 0.0]
            };
        }
        let e2 = geom::normalize(geom::cross(tang[i], e1));
        e1s.push(e1);
        e2s.push(e2);
    }
    let tab = tabela_taper(p)?;
    let twist = p.twist.unwrap_or(0.0);
    if !twist.is_finite() {
        return Err("'twist' precisa ser finito".into());
    }
    // Fração do caminho por comprimento de arco (t=0 na base, t=1 na ponta).
    let mut cum: Vec<f64> = Vec::with_capacity(n);
    let mut total_cum = 0.0;
    for i in 0..n {
        cum.push(total_cum);
        if i + 1 < n {
            total_cum += geom::norm(geom::sub(cam[i + 1], cam[i]));
        } else if fecha {
            total_cum += geom::norm(geom::sub(cam[0], cam[i]));
        }
    }
    let total_cum = total_cum.max(1e-12);
    let mut secoes: Vec<Vec<[f64; 3]>> = Vec::with_capacity(n);
    for i in 0..n {
        let t = cum[i] / total_cum;
        let (sw, sh) = escala_em(&tab, t);
        let ang = (twist * t).to_radians();
        let (ca, sa) = (ang.cos(), ang.sin());
        let base = cam[i];
        let sec: Vec<[f64; 3]> = sec2
            .iter()
            .map(|q| {
                let u = q[0] * sw;
                let v = q[1] * sh;
                let ur = u * ca - v * sa;
                let vr = u * sa + v * ca;
                add3(base, add3(esc3(e1s[i], ur), esc3(e2s[i], vr)))
            })
            .collect();
        secoes.push(sec);
    }
    solido_por_secoes(&secoes, fecha, CapTipo::Plana, CapTipo::Plana)
}

// ---------- casca oca (shell) ----------

/// Resolve G y = b (G simétrica k×k, k pequeno) por eliminação de Gauss com pivô parcial.
fn resolver_sistema(mut g: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let k = b.len();
    for c in 0..k {
        let mut piv = c;
        for r in c + 1..k {
            if g[r][c].abs() > g[piv][c].abs() {
                piv = r;
            }
        }
        if g[piv][c].abs() < 1e-12 {
            return None;
        }
        g.swap(c, piv);
        b.swap(c, piv);
        for r in c + 1..k {
            let f = g[r][c] / g[c][c];
            for j in c..k {
                g[r][j] -= f * g[c][j];
            }
            b[r] -= f * b[c];
        }
    }
    let mut y = vec![0.0; k];
    for c in (0..k).rev() {
        let mut s = b[c];
        for j in c + 1..k {
            s -= g[c][j] * y[j];
        }
        y[c] = s / g[c][c];
    }
    Some(y)
}

/// Casca oca por deslocamento de malha (estilo Solidify): cada vértice da superfície
/// externa é recuado pela interseção (mínimos quadrados) dos planos das faces vizinhas
/// recuados em 'thickness' — espessura uniforme inclusive em quinas. A borda onde as faces
/// foram abertas ('open') é costurada com quads. Funciona em qualquer malha fechada
/// (loft, sweep, subdivide...), inclusive côncava. Limite: se 'thickness' passar do raio
/// de curvatura local a casca interna se auto-intersecta.
fn aplicar_shell(forma: &Csg, p: &Part, rotulo: &str) -> Result<Csg, String> {
    let Some(spec) = &p.shell else {
        return Ok(forma.clone());
    };
    let (t, opens) = match spec {
        ShellSpec::Numero(t) => (*t, Vec::new()),
        ShellSpec::Detalhe { thickness, open } => (*thickness, open.clone().unwrap_or_default()),
    };
    if !t.is_finite() || t <= 0.0 {
        return Err(format!("{rotulo}: 'shell.thickness' precisa ser maior que zero"));
    }
    let malha = malha_do_csg(forma);
    if malha.faces.len() < 4 {
        return Err(format!("{rotulo}: shell em peça vazia"));
    }
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for q in &malha.pos {
        for d in 0..3 {
            bmin[d] = bmin[d].min(q[d]);
            bmax[d] = bmax[d].max(q[d]);
        }
    }
    // Direções para fora das faces de abertura.
    let mut aberturas: Vec<[f64; 3]> = Vec::new();
    for face in &opens {
        let dir = match face.trim().to_lowercase().as_str() {
            "bottom" | "base" | "fundo" => [0.0, 0.0, -1.0],
            "top" | "topo" => [0.0, 0.0, 1.0],
            "front" | "frente" => [0.0, -1.0, 0.0],
            "back" | "trás" | "tras" => [0.0, 1.0, 0.0],
            "left" | "esquerda" => [-1.0, 0.0, 0.0],
            "right" | "direita" => [1.0, 0.0, 0.0],
            outro => {
                return Err(format!(
                    "{rotulo}: 'shell.open' inválido '{outro}' (use bottom/top/front/back/left/right)"
                ))
            }
        };
        aberturas.push(dir);
    }
    // Normais e planos das faces.
    let nf = malha.faces.len();
    let mut fplane: Vec<([f64; 3], f64)> = Vec::with_capacity(nf);
    for f in &malha.faces {
        let pts: Vec<[f64; 3]> = f.iter().map(|&v| malha.pos[v]).collect();
        let n = normal_newell(&pts);
        let w = geom::dot(n, pts[0]);
        fplane.push((n, w));
    }
    // Quais faces externas ficam (as voltadas para a abertura saem).
    let mut fica = vec![true; nf];
    let mut semente = vec![false; nf];
    let mut usado = vec![false; malha.pos.len()];
    for (fi, f) in malha.faces.iter().enumerate() {
        let (n, _) = fplane[fi];
        let mut c = [0.0; 3];
        for &v in f {
            c = add3(c, malha.pos[v]);
        }
        c = esc3(c, 1.0 / f.len() as f64);
        for dir in &aberturas {
            let mut ext = 0.0;
            for d in 0..3 {
                if dir[d] > 0.0 {
                    ext += dir[d] * bmax[d];
                } else if dir[d] < 0.0 {
                    ext += dir[d] * bmin[d];
                }
            }
            // Abertura = placa plana no extremo (normal alinhada com dir e centrada no
            // plano de apoio). Antes pegava também quinas curvas perto do extremo, o que
            // deixava a borda da abertura irregular (bico/pinça) e gerava aresta
            // não-manifold na costura. A placa toda é removida por flood-fill nas faces
            // coplanares vizinhas, então a borda é um laço fechado.
            if geom::dot(n, *dir) > 0.85 && geom::dot(c, *dir) >= ext - 0.05 {
                semente[fi] = true;
            }
        }
    }
    // As faces planas do extremo já são todas sementes; ficam=false para elas.
    for fi in 0..nf {
        if semente[fi] {
            fica[fi] = false;
        }
    }
    for (fi, f) in malha.faces.iter().enumerate() {
        if fica[fi] {
            for &v in f {
                usado[v] = true;
            }
        }
    }
    // Planos das faces que ficam, por vértice.
    let mut incid: Vec<Vec<([f64; 3], f64)>> = vec![Vec::new(); malha.pos.len()];
    for (fi, f) in malha.faces.iter().enumerate() {
        if !fica[fi] {
            continue;
        }
        let (n, w) = fplane[fi];
        for &v in f {
            incid[v].push((n, w - t));
        }
    }
    // Posições internas: mínimos quadrados dos planos recuados das faces vizinhas.
    let mut pos_in: Vec<[f64; 3]> = malha.pos.clone();
    for v in 0..malha.pos.len() {
        if !usado[v] {
            continue;
        }
        let pl = &incid[v];
        let k = pl.len();
        let mut g = vec![vec![0.0; k]; k];
        let mut rhs = vec![0.0; k];
        let p = malha.pos[v];
        for i in 0..k {
            rhs[i] = pl[i].1 - geom::dot(pl[i].0, p);
            for j in 0..k {
                g[i][j] = geom::dot(pl[i].0, pl[j].0);
            }
        }
        // Ridge pequeno: em superfícies suaves os planos vizinhos são quase paralelos
        // (G quase singular); sem ele a solução explode. Em qunas de 3 planos ortogonais
        // o efeito do ridge é desprezível.
        let ridge = 1e-4 * k as f64;
        for i in 0..k {
            g[i][i] += ridge;
        }
        let mut delta = match resolver_sistema(g, rhs) {
            Some(y) => {
                let mut d = [0.0; 3];
                for i in 0..k {
                    d = add3(d, esc3(pl[i].0, y[i]));
                }
                d
            }
            None => [f64::NAN; 3],
        };
        // Validação do recuo: precisa ser para dentro (>= 0.75t na direção -normal média) e
        // não pode passar de 2x a espessura. Se o mínimos quadrados falhar (superfície
        // quase plana, k grande, planos quase paralelos), usa a normal média.
        let mut navg = [0.0; 3];
        for (n, _) in pl {
            navg = add3(navg, *n);
        }
        let ln = geom::norm(navg);
        let nu = if ln > 1e-12 { esc3(navg, 1.0 / ln) } else { [0.0, 0.0, 0.0] };
        let para_dentro = -geom::dot(delta, nu);
        if delta.iter().any(|v| !v.is_finite()) || para_dentro < 0.75 * t || geom::norm(delta) > 2.0 * t {
            delta = if ln > 1e-12 { esc3(nu, -t) } else { [0.0, 0.0, 0.0] };
        }
        pos_in[v] = add3(p, delta);
    }
    // Monta os polígonos: casca externa + casca interna invertida + bordas costuradas.
    let mut polys: Vec<Polygon<()>> = Vec::new();
    let mut contagem: HashMap<(usize, usize), (usize, usize, usize)> = HashMap::new();
    for (fi, f) in malha.faces.iter().enumerate() {
        if !fica[fi] {
            continue;
        }
        let p0 = malha.pos[f[0]];
        let p0i = pos_in[f[0]];
        for i in 1..f.len() - 1 {
            if let Some(pg) = poligono3(&[p0, malha.pos[f[i]], malha.pos[f[i + 1]]]) {
                polys.push(pg);
            }
            if let Some(pg) = poligono3(&[p0i, pos_in[f[i + 1]], pos_in[f[i]]]) {
                polys.push(pg);
            }
        }
        for i in 0..f.len() {
            let a = f[i];
            let b = f[(i + 1) % f.len()];
            let chave = if a < b { (a, b) } else { (b, a) };
            let e = contagem.entry(chave).or_insert((0, a, b));
            e.0 += 1;
            if e.0 == 1 {
                e.1 = a;
                e.2 = b;
            }
        }
    }
    let mut chaves: Vec<(usize, usize)> = contagem.keys().copied().collect();
    chaves.sort();
    for ch in chaves {
        let (cnt, a, b) = contagem[&ch];
        if cnt == 1 {
            // aresta de borda: costura externa↔interna (orientação para fora)
            let quad = [malha.pos[a], pos_in[a], pos_in[b], malha.pos[b]];
            if let Some(pg) = poligono3(&quad) {
                polys.push(pg);
            }
        }
    }
    if polys.is_empty() {
        return Err(format!("{rotulo}: shell não gerou malha (diminua 'thickness')"));
    }
    let casco = CSG::from_polygons(&polys);
    if geom::volume_csg(&casco) < 1e-6 {
        return Err(format!(
            "{rotulo}: shell com espessura {t} mm não cabe na peça (casca vazia); diminua 'thickness'"
        ));
    }
    Ok(casco)
}

// ---------- subdivisão orgânica (Catmull-Clark com vincos por ângulo) ----------

#[derive(Clone, Default)]
struct Malha {
    pos: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
}

fn malha_do_csg(csg: &Csg) -> Malha {
    // Solda por distância real (eps 1e-3 mm): solda por grade (round) quebra a costura
    // quando dois vértices iguais caem em células vizinhas, e aí o shell nasce com
    // bordas abertas e arestas não-manifold na costura.
    const EPS: f64 = 1e-3;
    let chave = |p: [f64; 3]| -> (i64, i64, i64) {
        (
            (p[0] / EPS).floor() as i64,
            (p[1] / EPS).floor() as i64,
            (p[2] / EPS).floor() as i64,
        )
    };
    let mut mapa: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    let mut pos: Vec<[f64; 3]> = Vec::new();
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for poly in &csg.polygons {
        let mut idvs: Vec<usize> = Vec::new();
        for v in &poly.vertices {
            let p = [v.pos.x, v.pos.y, v.pos.z];
            let (cx, cy, cz) = chave(p);
            let mut achado: Option<usize> = None;
            'busca: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(vs) = mapa.get(&(cx + dx, cy + dy, cz + dz)) {
                            for &id in vs {
                                if geom::norm(geom::sub(pos[id], p)) <= EPS {
                                    achado = Some(id);
                                    break 'busca;
                                }
                            }
                        }
                    }
                }
            }
            let id = match achado {
                Some(id) => id,
                None => {
                    pos.push(p);
                    let id = pos.len() - 1;
                    mapa.entry((cx, cy, cz)).or_default().push(id);
                    id
                }
            };
            if idvs.last() != Some(&id) {
                idvs.push(id);
            }
        }
        if idvs.len() >= 3 && idvs.first() == idvs.last() {
            idvs.pop();
        }
        if idvs.len() >= 3 {
            faces.push(idvs);
        }
    }
    Malha { pos, faces }
}

fn normal_newell(pts: &[[f64; 3]]) -> [f64; 3] {
    let mut n = [0.0; 3];
    let m = pts.len();
    for i in 0..m {
        let a = pts[i];
        let b = pts[(i + 1) % m];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    geom::normalize(n)
}

struct Aresta {
    a: usize,
    b: usize,
    f0: usize,
    f1: Option<usize>,
}

fn um_nivel(m: &Malha, crease_graus: f64) -> Malha {
    let nv = m.pos.len();
    let nf = m.faces.len();
    // Pontos de face (centroide).
    let mut fp: Vec<[f64; 3]> = Vec::with_capacity(nf);
    let mut fnorm: Vec<[f64; 3]> = Vec::with_capacity(nf);
    for f in &m.faces {
        let mut s = [0.0; 3];
        for &v in f {
            s = add3(s, m.pos[v]);
        }
        fp.push(esc3(s, 1.0 / f.len() as f64));
        let pts: Vec<[f64; 3]> = f.iter().map(|&v| m.pos[v]).collect();
        fnorm.push(normal_newell(&pts));
    }
    // Arestas e faces vizinhas.
    let mut emapa: HashMap<(usize, usize), usize> = HashMap::new();
    let mut arestas: Vec<Aresta> = Vec::new();
    for (fi, f) in m.faces.iter().enumerate() {
        let k = f.len();
        for i in 0..k {
            let a = f[i];
            let b = f[(i + 1) % k];
            let chave = if a < b { (a, b) } else { (b, a) };
            match emapa.get(&chave) {
                Some(&ei) => {
                    if arestas[ei].f1.is_none() {
                        arestas[ei].f1 = Some(fi);
                    }
                }
                None => {
                    let ei = arestas.len();
                    emapa.insert(chave, ei);
                    arestas.push(Aresta { a, b, f0: fi, f1: None });
                }
            }
        }
    }
    let cos_lim = crease_graus.to_radians().cos();
    let mut sharp: Vec<bool> = Vec::with_capacity(arestas.len());
    for e in &arestas {
        let s = match e.f1 {
            None => true, // borda aberta (ex.: shell com abertura) conta como vinco
            Some(f1) => geom::dot(fnorm[e.f0], fnorm[f1]) < cos_lim,
        };
        sharp.push(s);
    }
    // Pontos de aresta.
    let mut ep: Vec<[f64; 3]> = Vec::with_capacity(arestas.len());
    for (ei, e) in arestas.iter().enumerate() {
        let mid = esc3(add3(m.pos[e.a], m.pos[e.b]), 0.5);
        if sharp[ei] {
            ep.push(mid);
        } else {
            let f1 = e.f1.unwrap_or(e.f0);
            let s = add3(add3(m.pos[e.a], m.pos[e.b]), add3(fp[e.f0], fp[f1]));
            ep.push(esc3(s, 0.25));
        }
    }
    // Novas posições dos vértices originais.
    let mut n_faces = vec![0usize; nv];
    let mut soma_fp = vec![[0.0; 3]; nv];
    for (fi, f) in m.faces.iter().enumerate() {
        for &v in f {
            n_faces[v] += 1;
            soma_fp[v] = add3(soma_fp[v], fp[fi]);
        }
    }
    let mut n_arestas = vec![0usize; nv];
    let mut soma_mid = vec![[0.0; 3]; nv];
    let mut n_vincos = vec![0usize; nv];
    let mut mids_vincos: Vec<Vec<[f64; 3]>> = vec![Vec::new(); nv];
    for (ei, e) in arestas.iter().enumerate() {
        let mid = esc3(add3(m.pos[e.a], m.pos[e.b]), 0.5);
        for v in [e.a, e.b] {
            n_arestas[v] += 1;
            soma_mid[v] = add3(soma_mid[v], mid);
            if sharp[ei] {
                n_vincos[v] += 1;
                if mids_vincos[v].len() < 2 {
                    mids_vincos[v].push(mid);
                }
            }
        }
    }
    let mut novo_pos: Vec<[f64; 3]> = Vec::with_capacity(nv + nf + arestas.len());
    for v in 0..nv {
        let p = m.pos[v];
        let pos_new = if n_faces[v] == 0 {
            p
        } else if n_vincos[v] >= 3 {
            p // canto: mantém
        } else if n_vincos[v] >= 1 {
            // aresta/vinco: regra de crease (suaviza só ao longo do vinco)
            let m1 = mids_vincos[v][0];
            let m2 = *mids_vincos[v].get(1).unwrap_or(&m1);
            esc3(add3(add3(m1, esc3(p, 6.0)), m2), 0.125)
        } else {
            let n = n_faces[v] as f64;
            let f = esc3(soma_fp[v], 1.0 / n);
            let r = esc3(soma_mid[v], 1.0 / (n_arestas[v].max(1) as f64));
            // v' = (F + 2R + (n-3)v) / n
            esc3(add3(add3(f, esc3(r, 2.0)), esc3(p, n - 3.0)), 1.0 / n)
        };
        novo_pos.push(pos_new);
    }
    let base_fp = nv;
    let base_ep = nv + nf;
    novo_pos.extend(fp.iter().copied());
    novo_pos.extend(ep.iter().copied());
    // Novas faces: um quad por canto de cada face.
    let mut novas_faces: Vec<Vec<usize>> = Vec::with_capacity(nf * 4);
    for (fi, f) in m.faces.iter().enumerate() {
        let k = f.len();
        for i in 0..k {
            let v = f[i];
            let v_next = f[(i + 1) % k];
            let v_prev = f[(i + k - 1) % k];
            let ch_next = if v < v_next { (v, v_next) } else { (v_next, v) };
            let ch_prev = if v_prev < v { (v_prev, v) } else { (v, v_prev) };
            let e_next = base_ep + emapa[&ch_next];
            let e_prev = base_ep + emapa[&ch_prev];
            novas_faces.push(vec![v, e_next, base_fp + fi, e_prev]);
        }
    }
    Malha { pos: novo_pos, faces: novas_faces }
}

fn csg_da_malha(m: &Malha) -> Result<Csg, String> {
    let mut polys: Vec<Polygon<()>> = Vec::new();
    for f in &m.faces {
        if f.len() == 4 {
            // Quad do Catmull-Clark costuma ser levemente não-plano: escolhe a diagonal
            // que dobra menos (menor ângulo entre as normais dos dois triângulos).
            let q: Vec<[f64; 3]> = f.iter().map(|&v| m.pos[v]).collect();
            let ang = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| -> f64 {
                let n1 = normal3(a, b, c);
                let n2 = normal3(a, c, d);
                match (n1, n2) {
                    (Some(x), Some(y)) => geom::dot(x, y),
                    _ => -2.0,
                }
            };
            let d02 = ang(q[0], q[1], q[2], q[3]);
            let d13 = ang(q[1], q[2], q[3], q[0]);
            let tris: [[[f64; 3]; 3]; 2] = if d02 >= d13 {
                [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
            } else {
                [[q[1], q[2], q[3]], [q[1], q[3], q[0]]]
            };
            for t in tris {
                if let Some(pg) = poligono3(&t) {
                    polys.push(pg);
                }
            }
            continue;
        }
        let p0 = m.pos[f[0]];
        for i in 1..f.len() - 1 {
            if let Some(pg) = poligono3(&[p0, m.pos[f[i]], m.pos[f[i + 1]]]) {
                polys.push(pg);
            }
        }
    }
    if polys.is_empty() {
        return Err("subdivide deixou a malha vazia".into());
    }
    Ok(CSG::from_polygons(&polys))
}

fn aplicar_subdivide(forma: &Csg, p: &Part, rotulo: &str) -> Result<Csg, String> {
    let Some(spec) = &p.subdivide else {
        return Ok(forma.clone());
    };
    let (levels, crease) = match spec {
        SubdivideSpec::Numero(l) => (*l, 35.0),
        SubdivideSpec::Detalhe { levels, crease_angle } => (*levels, crease_angle.unwrap_or(35.0)),
    };
    if levels > 3 {
        return Err(format!("{rotulo}: 'subdivide.levels' máximo é 3 (recebido {levels})"));
    }
    if !crease.is_finite() || !(0.0..=180.0).contains(&crease) {
        return Err(format!("{rotulo}: 'subdivide.crease_angle' precisa estar entre 0 e 180 graus"));
    }
    if levels == 0 {
        return Ok(forma.clone());
    }
    let malha = malha_do_csg(forma);
    if malha.faces.is_empty() {
        return Err(format!("{rotulo}: subdivide em peça sem faces"));
    }
    if malha.faces.len() > 8000 && levels > 2 {
        return Err(format!(
            "{rotulo}: malha com {} faces é grande demais para subdivide level {levels} (use level <= 2)",
            malha.faces.len()
        ));
    }
    let mut m = malha;
    for _ in 0..levels {
        m = um_nivel(&m, crease);
        if m.faces.len() > 400_000 {
            return Err(format!("{rotulo}: subdivide passaria de 400 mil faces; use menos 'levels'"));
        }
    }
    csg_da_malha(&m)
}

// ---------- formas ----------

// ---------- formas novas: tube, revolve, torus, rounded_box ----------

fn orientar_para_segmento(csg: Csg, from: [f64; 3], to: [f64; 3]) -> Csg {
    let dir = geom::sub(to, from);
    let len = geom::norm(dir);
    if len < 1e-9 {
        return csg;
    }
    let w = [dir[0] / len, dir[1] / len, dir[2] / len];
    let ref_v = if w[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let u = geom::normalize(geom::cross(ref_v, w));
    let v = geom::normalize(geom::cross(w, u));
    let polys: Vec<Polygon<()>> = csg
        .polygons
        .iter()
        .map(|poly| {
            let verts: Vec<Vertex> = poly
                .vertices
                .iter()
                .map(|vt| {
                    let x = vt.pos.x;
                    let y = vt.pos.y;
                    let z = vt.pos.z;
                    let px = from[0] + u[0] * x + v[0] * y + w[0] * z;
                    let py = from[1] + u[1] * x + v[1] * y + w[1] * z;
                    let pz = from[2] + u[2] * x + v[2] * y + w[2] * z;
                    let nx = u[0] * vt.normal.x + v[0] * vt.normal.y + w[0] * vt.normal.z;
                    let ny = u[1] * vt.normal.x + v[1] * vt.normal.y + w[1] * vt.normal.z;
                    let nz = u[2] * vt.normal.x + v[2] * vt.normal.y + w[2] * vt.normal.z;
                    Vertex::new(Point3::new(px, py, pz), Vector3::new(nx, ny, nz))
                })
                .collect();
            Polygon::new(verts, poly.open, poly.metadata.clone())
        })
        .collect();
    CSG::from_polygons(&polys)
}

/// Arredonda os vértices internos de uma polilinha 3D com arcos tangentes de raio `bend_radius`
/// (simula uma dobradora/calandra de tubos real).
fn arredondar_caminho3(pts: &[[f64; 3]], bend_r: f64, seg_arco: usize) -> Vec<[f64; 3]> {
    if pts.len() < 3 || bend_r <= 1e-4 {
        return pts.to_vec();
    }
    let mut out: Vec<[f64; 3]> = Vec::new();
    out.push(pts[0]);
    for i in 1..(pts.len() - 1) {
        let p0 = pts[i - 1];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let v_in = geom::sub(p0, p1);
        let v_out = geom::sub(p2, p1);
        let l1 = geom::norm(v_in);
        let l2 = geom::norm(v_out);
        if l1 < 1e-6 || l2 < 1e-6 {
            out.push(p1);
            continue;
        }
        let u1 = [v_in[0] / l1, v_in[1] / l1, v_in[2] / l1];
        let u2 = [v_out[0] / l2, v_out[1] / l2, v_out[2] / l2];
        let cos_ang = geom::dot(u1, u2).clamp(-1.0, 1.0);
        let ang = cos_ang.acos(); // ângulo interno entre u1 e u2
        if ang < 0.05 || (std::f64::consts::PI - ang) < 0.05 {
            out.push(p1);
            continue;
        }
        // Distância de recuo t ao longo de cada segmento: t = r / tan(ang / 2)
        let half = ang * 0.5;
        let t_max = (l1 * 0.45).min(l2 * 0.45);
        let tan_h = half.tan();
        if tan_h.abs() < 1e-6 {
            out.push(p1);
            continue;
        }
        let t = (bend_r / tan_h).min(t_max);
        let r_eff = t * tan_h;
        if r_eff < 1e-3 {
            out.push(p1);
            continue;
        }
        let a = [p1[0] + u1[0] * t, p1[1] + u1[1] * t, p1[2] + u1[2] * t];
        let b = [p1[0] + u2[0] * t, p1[1] + u2[1] * t, p1[2] + u2[2] * t];
        let bis = geom::normalize([u1[0] + u2[0], u1[1] + u2[1], u1[2] + u2[2]]);
        let dist_c = r_eff / half.sin();
        let center = [p1[0] + bis[0] * dist_c, p1[1] + bis[1] * dist_c, p1[2] + bis[2] * dist_c];
        let va = geom::sub(a, center);
        let vb = geom::sub(b, center);
        let normal = geom::normalize(geom::cross(va, vb));
        let e1 = geom::normalize(va);
        let e2 = geom::normalize(geom::cross(normal, e1));
        let arc_ang = std::f64::consts::PI - ang;
        for k in 0..=seg_arco {
            let th = arc_ang * (k as f64) / (seg_arco as f64);
            let (ct, st) = (th.cos(), th.sin());
            out.push([
                center[0] + r_eff * (ct * e1[0] + st * e2[0]),
                center[1] + r_eff * (ct * e1[1] + st * e2[1]),
                center[2] + r_eff * (ct * e1[2] + st * e2[2]),
            ]);
        }
    }
    out.push(*pts.last().unwrap());
    out
}

fn construir_tube_path(p: &Part, path_items: &[ProfileItem]) -> Result<Csg, String> {
    let raw_pts = expandir_caminho3(path_items, "tube.path")?;
    if raw_pts.len() < 2 {
        return Err("tube.path precisa de pelo menos 2 pontos".into());
    }
    let bend_r = num(p.bend_radius, 0.0, "bend_radius")?.max(0.0);
    let pts = arredondar_caminho3(&raw_pts, bend_r, 10);
    let seg = p.segments.unwrap_or(28).clamp(6, 128);
    let (prof_ext, prof_in) = if let Some(sz) = &p.size {
        if sz.len() < 2 {
            return Err("tube: 'size' precisa ter 2 números [largura, altura]".into());
        }
        let w = positivo(sz[0], "size[0]")?;
        let h = positivo(sz[1], "size[1]")?;
        let ext = vec![[-w * 0.5, -h * 0.5], [w * 0.5, -h * 0.5], [w * 0.5, h * 0.5], [-w * 0.5, h * 0.5]];
        let inn = if let Some(t) = p.thickness {
            positivo(t, "thickness")?;
            let iw = (w - 2.0 * t).max(0.0);
            let ih = (h - 2.0 * t).max(0.0);
            if iw > 0.2 && ih > 0.2 {
                Some(vec![[-iw * 0.5, -ih * 0.5], [iw * 0.5, -ih * 0.5], [iw * 0.5, ih * 0.5], [-iw * 0.5, ih * 0.5]])
            } else {
                None
            }
        } else {
            None
        };
        (ext, inn)
    } else {
        let r_ext = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
        let ext: Vec<[f64; 2]> = (0..seg)
            .map(|i| {
                let a = std::f64::consts::TAU * (i as f64) / (seg as f64);
                [r_ext * a.cos(), r_ext * a.sin()]
            })
            .collect();
        let r_in = match (p.inner_radius, p.thickness) {
            (Some(ri), _) if ri > 0.0 => ri,
            (None, Some(t)) if t > 0.0 => (r_ext - t).max(0.0),
            _ => 0.0,
        };
        let inn = if r_in > 0.2 && r_in < r_ext {
            Some(
                (0..seg)
                    .map(|i| {
                        let a = std::f64::consts::TAU * (i as f64) / (seg as f64);
                        [r_in * a.cos(), r_in * a.sin()]
                    })
                    .collect(),
            )
        } else {
            None
        };
        (ext, inn)
    };
    let closed = p.closed.unwrap_or(false);
    let path_prof: Vec<ProfileItem> = pts.iter().map(|pt| ProfileItem::Ponto3(*pt)).collect();
    let mk_part = |prof: Vec<[f64; 2]>| -> Part {
        let mut temp = p.clone();
        temp.profile = Some(prof.into_iter().map(ProfileItem::Ponto).collect());
        temp.path = Some(path_prof.clone());
        temp.closed = Some(closed);
        temp.taper = None;
        temp.twist = None;
        temp.fillet = None;
        temp.chamfer = None;
        temp
    };
    let ext_csg = construir_sweep(&mk_part(prof_ext))?;
    if let Some(pin) = prof_in {
        if closed {
            let inn_csg = construir_sweep(&mk_part(pin))?;
            Ok(ext_csg.difference(&inn_csg))
        } else {
            Ok(ext_csg)
        }
    } else {
        Ok(ext_csg)
    }
}

fn construir_tube(p: &Part) -> Result<Csg, String> {
    if let Some(path_items) = &p.path {
        return construir_tube_path(p, path_items);
    }
    let seg_vec = match (p.from, p.to) {
        (Some(a), Some(b)) => {
            if a.iter().chain(b.iter()).any(|v| !v.is_finite()) {
                return Err("'from'/'to' precisam ser números finitos".into());
            }
            let len = geom::norm(geom::sub(b, a));
            if len < 1e-6 {
                return Err("tube: 'from' e 'to' são idênticos".into());
            }
            Some((a, b, len))
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err("tube: informe ambos 'from' e 'to' (ou nenhum e use 'height')".into());
        }
        (None, None) => None,
    };
    let len = match &seg_vec {
        Some((_, _, l)) => *l,
        None => positivo(num(p.height, 0.0, "height")?, "height")?,
    };
    let local = if let Some(sz) = &p.size {
        if sz.len() != 2 && sz.len() != 3 {
            return Err("tube: 'size' precisa ter 2 números [largura, altura] (metalon retangular)".into());
        }
        let w = positivo(sz[0], "size[0]")?;
        let h = positivo(sz[1], "size[1]")?;
        let ext = Csg::cube(w, h, len, None).translate(geom::vetor(-w / 2.0, -h / 2.0, 0.0));
        if let Some(t) = p.thickness {
            positivo(t, "thickness")?;
            if t * 2.0 >= w || t * 2.0 >= h {
                return Err("tube: 'thickness' é grande demais para o tamanho do metalon".into());
            }
            let iw = w - 2.0 * t;
            let ih = h - 2.0 * t;
            let miolo = Csg::cube(iw, ih, len + 2.0, None).translate(geom::vetor(-iw / 2.0, -ih / 2.0, -1.0));
            ext.difference(&miolo)
        } else {
            ext
        }
    } else {
        let r_ext = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
        let seg = p.segments.unwrap_or(32).clamp(6, 256);
        let r_in = match (p.inner_radius, p.thickness) {
            (Some(ri), _) => {
                if !ri.is_finite() || ri < 0.0 {
                    return Err("tube: 'inner_radius' precisa ser >= 0".into());
                }
                ri
            }
            (None, Some(t)) => {
                positivo(t, "thickness")?;
                r_ext - t
            }
            (None, None) => 0.0,
        };
        if r_in >= r_ext {
            return Err("tube: 'inner_radius' (ou radius - thickness) precisa ser menor que 'radius'".into());
        }
        let ext = Csg::cylinder(r_ext, len, seg, None);
        if r_in > 1e-6 {
            let miolo = Csg::cylinder(r_in, len + 2.0, seg, None).translate(geom::vetor(0.0, 0.0, -1.0));
            ext.difference(&miolo)
        } else {
            ext
        }
    };
    Ok(match seg_vec {
        Some((a, b, _)) => orientar_para_segmento(local, a, b),
        None => local,
    })
}

fn construir_torus(p: &Part) -> Result<Csg, String> {
    let r_maj = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
    let r_min = positivo(num(p.radius2, 0.0, "radius2")?, "radius2")?;
    if r_min >= r_maj {
        return Err("torus: 'radius2' (raio do tubo) precisa ser menor que 'radius' (raio principal)".into());
    }
    let seg = p.segments.unwrap_or(48).clamp(8, 256);
    let st = p.stacks.unwrap_or(20).clamp(6, 128);
    let mut polys: Vec<Polygon<()>> = Vec::with_capacity(seg * st * 2);
    let pt_toro = |u: f64, v: f64| -> (Point3<f64>, Vector3<f64>) {
        let (cu, su) = (u.cos(), u.sin());
        let (cv, sv) = (v.cos(), v.sin());
        let rr = r_maj + r_min * cv;
        let pos = Point3::new(rr * cu, rr * su, r_min * sv);
        let nrm = Vector3::new(cv * cu, cv * su, sv);
        (pos, nrm)
    };
    for i in 0..seg {
        let u0 = std::f64::consts::TAU * (i as f64) / (seg as f64);
        let u1 = std::f64::consts::TAU * ((i + 1) as f64) / (seg as f64);
        for j in 0..st {
            let v0 = std::f64::consts::TAU * (j as f64) / (st as f64);
            let v1 = std::f64::consts::TAU * ((j + 1) as f64) / (st as f64);
            let (p00, n00) = pt_toro(u0, v0);
            let (p10, n10) = pt_toro(u1, v0);
            let (p11, n11) = pt_toro(u1, v1);
            let (p01, n01) = pt_toro(u0, v1);
            polys.push(Polygon::new(
                vec![Vertex::new(p00, n00), Vertex::new(p10, n10), Vertex::new(p11, n11)],
                false,
                None,
            ));
            polys.push(Polygon::new(
                vec![Vertex::new(p00, n00), Vertex::new(p11, n11), Vertex::new(p01, n01)],
                false,
                None,
            ));
        }
    }
    Ok(CSG::from_polygons(&polys))
}

fn construir_revolve(p: &Part) -> Result<Csg, String> {
    let perfil = p
        .profile
        .as_ref()
        .ok_or_else(|| "revolve precisa de 'profile': lista [[r, z], ...] (X = raio >= 0, Y = altura Z)".to_string())?;
    let pts = perfil_final(perfil, p, "profile")?;
    if pts.len() < 3 {
        return Err("revolve: 'profile' precisa de pelo menos 3 pontos".into());
    }
    for pt in &pts {
        if pt[0] < -1e-6 {
            return Err("revolve: todos os pontos do 'profile' precisam ter raio (X) >= 0".into());
        }
    }
    let ang_deg = num(p.angle, 360.0, "angle")?;
    if ang_deg.abs() < 1.0 || ang_deg.abs() > 360.0 {
        return Err("revolve: 'angle' precisa estar entre 1 e 360 graus".into());
    }
    let full = (ang_deg.abs() - 360.0).abs() < 1e-6;
    let steps = p.segments.unwrap_or(48).clamp(6, 256);
    let total_rad = ang_deg.to_radians();
    let mut polys: Vec<Polygon<()>> = Vec::new();
    let np = pts.len();
    let mk_pt = |r: f64, z: f64, a: f64| -> Point3<f64> {
        let rr = r.max(0.0);
        Point3::new(rr * a.cos(), rr * a.sin(), z)
    };
    let push_tri = |polys: &mut Vec<Polygon<()>>, a: Point3<f64>, b: Point3<f64>, c: Point3<f64>| {
        let n = (b - a).cross(&(c - a));
        if n.norm() > 1e-12 {
            let nu = n.normalize();
            polys.push(Polygon::new(vec![Vertex::new(a, nu), Vertex::new(b, nu), Vertex::new(c, nu)], false, None));
        }
    };
    for s in 0..steps {
        let a0 = total_rad * (s as f64) / (steps as f64);
        let a1 = total_rad * ((s + 1) as f64) / (steps as f64);
        for i in 0..np {
            let j = (i + 1) % np;
            let p00 = mk_pt(pts[i][0], pts[i][1], a0);
            let p10 = mk_pt(pts[i][0], pts[i][1], a1);
            let p11 = mk_pt(pts[j][0], pts[j][1], a1);
            let p01 = mk_pt(pts[j][0], pts[j][1], a0);
            if total_rad > 0.0 {
                push_tri(&mut polys, p00, p10, p11);
                push_tri(&mut polys, p00, p11, p01);
            } else {
                push_tri(&mut polys, p00, p11, p10);
                push_tri(&mut polys, p00, p01, p11);
            }
        }
    }
    if !full {
        for &(ang, rev) in &[(0.0_f64, true), (total_rad, false)] {
            let mut ring: Vec<Point3<f64>> = pts.iter().map(|pt| mk_pt(pt[0], pt[1], ang)).collect();
            if rev {
                ring.reverse();
            }
            if ring.len() >= 3 {
                let p0 = ring[0];
                for i in 1..(ring.len() - 1) {
                    push_tri(&mut polys, p0, ring[i], ring[i + 1]);
                }
            }
        }
    }
    Ok(CSG::from_polygons(&polys))
}

fn construir_rounded_box(p: &Part) -> Result<Csg, String> {
    let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
    for (v, n) in s.iter().zip(["size[0] (x)", "size[1] (y)", "size[2] (z)"]) {
        positivo(*v, n)?;
    }
    let hx = s[0] * 0.5;
    let hy = s[1] * 0.5;
    let r = num(p.fillet, 0.0, "fillet")?.max(0.0).min(hx.min(hy) - 0.05);
    let rect = vec![
        ProfileItem::Ponto([-hx, -hy]),
        ProfileItem::Ponto([hx, -hy]),
        ProfileItem::Ponto([hx, hy]),
        ProfileItem::Ponto([-hx, hy]),
    ];
    let mut temp = p.clone();
    temp.fillet = if r > 1e-4 { Some(r) } else { None };
    let pts = perfil_final(&rect, &temp, "rounded_box")?;
    Ok(Csg::polygon_2d(&pts, None).extrude(s[2]))
}

fn construir_slot(p: &Part) -> Result<Csg, String> {
    let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
    for (v, n) in s.iter().zip(["size[0] (comprimento)", "size[1] (largura)", "size[2] (altura)"]) {
        positivo(*v, n)?;
    }
    let len = s[0];
    let w = s[1];
    let h = s[2];
    if len < w {
        return Err("slot: 'size[0]' (comprimento) precisa ser >= 'size[1]' (largura)".into());
    }
    let r = w * 0.5;
    let dx = (len - w) * 0.5;
    let seg = p.segments.unwrap_or(16).clamp(6, 128);
    let perfil = vec![
        ProfileItem::Arco { arc: [dx, 0.0, r], start: -90.0, end: 90.0, segments: Some(seg) },
        ProfileItem::Arco { arc: [-dx, 0.0, r], start: 90.0, end: 270.0, segments: Some(seg) },
    ];
    let pts = expandir_perfil(&perfil, "slot")?;
    Ok(Csg::polygon_2d(&pts, None).extrude(h))
}

fn construir_gusset(p: &Part) -> Result<Csg, String> {
    // Mão-francesa / nervura triangular no plano XZ (base em Z=0, cateto em X=0..base, Y centrado).
    let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
    for (v, n) in s.iter().zip(["size[0] (base)", "size[1] (altura)", "size[2] (espessura)"]) {
        positivo(*v, n)?;
    }
    let base = s[0];
    let alt = s[1];
    let esp = s[2];
    let tri = vec![[0.0, 0.0], [base, 0.0], [0.0, alt]];
    // Extruda em +Z (espessura), depois rotaciona para ficar em pé no plano XZ e centrada em Y.
    Ok(Csg::polygon_2d(&tri, None)
        .extrude(esp)
        .rotate(90.0, 0.0, 0.0)
        .translate(geom::vetor(0.0, esp * 0.5, 0.0)))
}

fn construir_hole(p: &Part) -> Result<Csg, String> {
    let r = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
    let h = positivo(num(p.height, 0.0, "height")?, "height")?;
    let seg = p.segments.unwrap_or(32).clamp(6, 256);
    let furo = Csg::cylinder(r, h, seg, None);
    if let (Some(cbr), Some(cbd)) = (p.counterbore_radius, p.counterbore_depth) {
        positivo(cbr, "counterbore_radius")?;
        positivo(cbd, "counterbore_depth")?;
        if cbr <= r {
            return Err("hole: 'counterbore_radius' precisa ser maior que 'radius'".into());
        }
        if cbd >= h {
            return Err("hole: 'counterbore_depth' precisa ser menor que 'height'".into());
        }
        let rebaixo = Csg::cylinder(cbr, cbd, seg, None).translate(geom::vetor(0.0, 0.0, h - cbd));
        Ok(furo.union(&rebaixo))
    } else {
        Ok(furo)
    }
}

fn construir_hex_nut(p: &Part) -> Result<Csg, String> {
    let metric = p.metric.as_deref().unwrap_or("M4");
    let spec = crate::hardware::lookup(metric)?;
    let af = p.radius.map(|r| r * 2.0).unwrap_or(spec.hex_af);
    let h = positivo(num(p.height, spec.hex_h, "height")?, "height")?;
    // Raio circunscrito do hexágono regular a partir da medida entre faces (AF).
    let r_circ = af / 3.0_f64.sqrt();
    let pts: Vec<[f64; 2]> = (0..6)
        .map(|i| {
            let a = (i as f64) * std::f64::consts::FRAC_PI_3;
            [r_circ * a.cos(), r_circ * a.sin()]
        })
        .collect();
    Ok(Csg::polygon_2d(&pts, None).extrude(h))
}

fn construir_bolt_hole(p: &Part) -> Result<Csg, String> {
    let metric = p.metric.as_deref().ok_or_else(|| "bolt_hole precisa de 'metric' (ex.: \"M3\", \"M4\", \"M6\", \"M8\")".to_string())?;
    let spec = crate::hardware::lookup(metric)?;
    let h = positivo(num(p.height, 20.0, "height")?, "height")?;
    let seg = p.segments.unwrap_or(32).clamp(6, 256);
    let d_furo = match p.fit.as_deref().unwrap_or("clearance").trim().to_lowercase().as_str() {
        "clearance" | "passante" | "" => spec.clearance_d,
        "tap" | "rosca" => spec.tap_d,
        "insert" | "inserto" => spec.insert_d,
        outro => return Err(format!("bolt_hole: 'fit' inválido '{outro}' (use clearance, tap ou insert)")),
    };
    let r = d_furo * 0.5;
    let furo = Csg::cylinder(r, h, seg, None);
    let head = p.head.as_deref().unwrap_or("none").trim().to_lowercase();
    match head.as_str() {
        "none" | "" => Ok(furo),
        "socket" | "allen" | "counterbore" => {
            let cbh = spec.socket_head_h.min(h - 0.1).max(0.5);
            let rebaixo = Csg::cylinder(spec.socket_head_d * 0.5, cbh, seg, None)
                .translate(geom::vetor(0.0, 0.0, h - cbh));
            Ok(furo.union(&rebaixo))
        }
        "hex" | "porca" | "nut" => {
            let cbh = spec.hex_h.min(h - 0.1).max(0.5);
            let r_circ = spec.hex_af / 3.0_f64.sqrt();
            let pts: Vec<[f64; 2]> = (0..6)
                .map(|i| {
                    let a = (i as f64) * std::f64::consts::FRAC_PI_3;
                    [r_circ * a.cos(), r_circ * a.sin()]
                })
                .collect();
            let sext = Csg::polygon_2d(&pts, None)
                .extrude(cbh)
                .translate(geom::vetor(0.0, 0.0, h - cbh));
            Ok(furo.union(&sext))
        }
        outro => Err(format!("bolt_hole: 'head' inválido '{outro}' (use none, socket ou hex)")),
    }
}

fn construir_pulley(p: &Part) -> Result<Csg, String> {
    let r_ext = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
    let h = positivo(num(p.height, 0.0, "height")?, "height")?;
    let gr = positivo(num(p.groove_radius, (h * 0.28).min(r_ext * 0.25), "groove_radius")?, "groove_radius")?;
    if gr * 2.0 >= h {
        return Err("pulley: 'groove_radius' precisa ser menor que height/2".into());
    }
    let bore = num(p.bore_radius, 0.0, "bore_radius")?.max(0.0);
    if bore >= r_ext - gr - 0.5 {
        return Err("pulley: 'bore_radius' grande demais para o raio externo e o canal".into());
    }
    let seg_canal = 10usize;
    let mut prof: Vec<ProfileItem> = vec![
        ProfileItem::Ponto([bore, 0.0]),
        ProfileItem::Ponto([r_ext, 0.0]),
        ProfileItem::Ponto([r_ext, h * 0.5 - gr]),
    ];
    // Canal semicircular voltado para dentro em torno de (r_ext, h/2).
    prof.push(ProfileItem::Arco {
        arc: [r_ext, h * 0.5, gr],
        start: 270.0,
        end: 90.0,
        segments: Some(seg_canal),
    });
    prof.push(ProfileItem::Ponto([r_ext, h]));
    prof.push(ProfileItem::Ponto([bore, h]));
    prof.reverse();
    let mut temp = p.clone();
    temp.profile = Some(prof);
    temp.angle = Some(360.0);
    temp.fillet = None;
    temp.chamfer = None;
    construir_revolve(&temp)
}

fn construir_gear(p: &Part) -> Result<Csg, String> {
    let z = p.teeth.ok_or_else(|| "gear precisa de 'teeth' (número de dentes >= 6)".to_string())?;
    if z < 6 || z > 200 {
        return Err("gear: 'teeth' precisa estar entre 6 e 200".into());
    }
    let m = positivo(num(p.module, 2.0, "module")?, "module")?;
    let h = positivo(num(p.height, 6.0, "height")?, "height")?;
    let rp = 0.5 * m * (z as f64); // raio primitivo
    let ra = rp + 0.9 * m;         // raio externo (cabeça do dente)
    let rf = (rp - 1.15 * m).max(0.5); // raio raiz
    let bore = num(p.bore_radius, 0.0, "bore_radius")?.max(0.0);
    if bore >= rf - 0.5 {
        return Err("gear: 'bore_radius' grande demais para o raio da raiz".into());
    }
    let pitch = std::f64::consts::TAU / (z as f64);
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(z * 4);
    for i in 0..z {
        let a = (i as f64) * pitch;
        let a0 = a - pitch * 0.30;
        let a1 = a - pitch * 0.17;
        let a2 = a + pitch * 0.17;
        let a3 = a + pitch * 0.30;
        pts.push([rf * a0.cos(), rf * a0.sin()]);
        pts.push([ra * a1.cos(), ra * a1.sin()]);
        pts.push([ra * a2.cos(), ra * a2.sin()]);
        pts.push([rf * a3.cos(), rf * a3.sin()]);
    }
    let corpo = Csg::polygon_2d(&pts, None).extrude(h);
    if bore > 1e-4 {
        let seg = p.segments.unwrap_or(32).clamp(12, 128);
        let furo = Csg::cylinder(bore, h + 2.0, seg, None).translate(geom::vetor(0.0, 0.0, -1.0));
        Ok(corpo.difference(&furo))
    } else {
        Ok(corpo)
    }
}

fn passo_rosca_iso(metric: &str) -> f64 {
    match metric.trim().to_ascii_uppercase().as_str() {
        "M2" => 0.4,
        "M2.5" => 0.45,
        "M3" => 0.5,
        "M4" => 0.7,
        "M5" => 0.8,
        "M6" => 1.0,
        "M8" => 1.25,
        "M10" => 1.5,
        "M12" => 1.75,
        _ => 1.0,
    }
}

fn construir_bolt(p: &Part) -> Result<Csg, String> {
    let metric = p.metric.as_deref().unwrap_or("M6");
    let spec = crate::hardware::lookup(metric)?;
    let len = positivo(num(p.height, 25.0, "height")?, "height")?;
    let seg = p.segments.unwrap_or(28).clamp(8, 128);
    let head_tipo = p.head.as_deref().unwrap_or("hex").trim().to_lowercase();
    let head_h = if head_tipo == "socket" || head_tipo == "allen" {
        spec.socket_head_h
    } else {
        spec.hex_h.max(spec.nominal_d * 0.65)
    };
    let head_csg = if head_tipo == "socket" || head_tipo == "allen" {
        let ext = Csg::cylinder(spec.socket_head_d * 0.5, head_h, seg, None);
        // Alojamento allen sextavado no topo da cabeça.
        let r_allen = (spec.nominal_d * 0.42) / 3.0_f64.sqrt();
        let a_pts: Vec<[f64; 2]> = (0..6)
            .map(|i| {
                let a = (i as f64) * std::f64::consts::FRAC_PI_3;
                [r_allen * a.cos(), r_allen * a.sin()]
            })
            .collect();
        let cav = Csg::polygon_2d(&a_pts, None)
            .extrude(head_h * 0.65)
            .translate(geom::vetor(0.0, 0.0, head_h * 0.4));
        ext.difference(&cav)
    } else {
        let r_circ = spec.hex_af / 3.0_f64.sqrt();
        let pts: Vec<[f64; 2]> = (0..6)
            .map(|i| {
                let a = (i as f64) * std::f64::consts::FRAC_PI_3;
                [r_circ * a.cos(), r_circ * a.sin()]
            })
            .collect();
        Csg::polygon_2d(&pts, None).extrude(head_h)
    };
    // Haste roscada (por revolução com perfil dente-de-serra ISO) começando em z=head_h.
    let r_maj = spec.nominal_d * 0.5;
    let pitch = passo_rosca_iso(metric);
    let prof_h = (pitch * 0.52).min(r_maj * 0.25);
    let r_min = (r_maj - prof_h).max(0.4);
    let n_voltas = ((len / pitch).floor() as usize).clamp(3, 40);
    let p_eff = len / (n_voltas as f64);
    let mut prof: Vec<ProfileItem> = Vec::with_capacity(n_voltas * 2 + 4);
    prof.push(ProfileItem::Ponto([0.0, head_h]));
    prof.push(ProfileItem::Ponto([r_min, head_h]));
    for i in 0..n_voltas {
        let z0 = head_h + (i as f64) * p_eff;
        prof.push(ProfileItem::Ponto([r_maj, z0 + p_eff * 0.5]));
        prof.push(ProfileItem::Ponto([r_min, z0 + p_eff]));
    }
    prof.push(ProfileItem::Ponto([0.0, head_h + len]));
    prof.reverse();
    let mut temp = p.clone();
    temp.profile = Some(prof);
    temp.angle = Some(360.0);
    temp.fillet = None;
    temp.chamfer = None;
    temp.segments = Some(seg);
    let haste = construir_revolve(&temp)?;
    Ok(head_csg.union(&haste))
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct VooSpec {
    /// Coeficiente de arrasto do conjunto (padrão 1.0 para quadricóptero exposto).
    #[serde(default)]
    pub cd: Option<f64>,
    /// Área frontal em m² (padrão: 0.30 × largura × altura da caixa envolvente).
    #[serde(default)]
    pub area_m2: Option<f64>,
    /// Velocidades (km/h) para a tabela de arrasto e de sustentação.
    #[serde(default)]
    pub velocidades_kmh: Option<Vec<f64>>,
    /// Asa (sustentação): envergadura e corda em mm, CL máximo (padrão 1.2).
    #[serde(default)]
    pub asa: Option<AsaSpec>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct AsaSpec {
    pub envergadura_mm: f64,
    pub corda_mm: f64,
    #[serde(default)]
    pub cl_max: Option<f64>,
}

fn caixa_min_max(x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64) -> Csg {
    Csg::cube((x1 - x0).max(1e-6), (y1 - y0).max(1e-6), (z1 - z0).max(1e-6), None)
        .translate(geom::vetor(x0, y0, z0))
}

fn construir_battery_tray(p: &Part) -> Result<Csg, String> {
    // Berço de bateria: piso + 4 paredes, aberto em cima, com folga de encaixe.
    // Tamanho da bateria: "catalogo" (item de categoria bateria) ou "size": [x, y, z].
    let (bx, by, bz) = if let Some(id) = p.catalogo.as_deref() {
        let it = crate::catalogo::lookup(id)?;
        if it.categoria != "bateria" {
            return Err(format!("battery_tray: '{id}' é '{}', use uma bateria do catálogo", it.categoria));
        }
        let s = vetor3(&p.size, "size", it.dims)?;
        (s[0], s[1], s[2])
    } else if p.size.is_some() {
        let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
        (s[0], s[1], s[2])
    } else {
        return Err("battery_tray precisa de 'catalogo' (ex.: \"lipo_4s_1300\") ou 'size': [x, y, z] da bateria".into());
    };
    for (v, n) in [
        (bx, "largura da bateria"),
        (by, "profundidade da bateria"),
        (bz, "altura da bateria"),
    ] {
        positivo(v, n)?;
    }
    let folga = p.folga.unwrap_or(0.5);
    if !folga.is_finite() || folga < 0.0 {
        return Err("'folga' precisa ser >= 0".into());
    }
    let parede = p.parede.unwrap_or(2.0);
    positivo(parede, "parede")?;
    let piso = match p.thickness {
        Some(t) => positivo(t, "thickness")?,
        None => parede,
    };
    let altura = match p.height {
        Some(h) => positivo(h, "height")?,
        None => bz + folga + parede,
    };
    let hx = (bx + 2.0 * folga) / 2.0;
    let hy = (by + 2.0 * folga) / 2.0;
    let mut c = caixa_min_max(-hx - parede, hx + parede, -hy - parede, hy + parede, 0.0, piso);
    c = c.union(&caixa_min_max(-hx - parede, -hx, -hy - parede, hy + parede, piso, altura));
    c = c.union(&caixa_min_max(hx, hx + parede, -hy - parede, hy + parede, piso, altura));
    c = c.union(&caixa_min_max(-hx, hx, -hy - parede, -hy, piso, altura));
    c = c.union(&caixa_min_max(-hx, hx, hy, hy + parede, piso, altura));
    Ok(c)
}

fn construir_dovetail(p: &Part) -> Result<Csg, String> {
    // Trilho/cauda de andorinha: perfil trapezoidal no plano XY (X largura, Y altura),
    // comprimento em Z. "tipo": "macho" (padrão) ou "femea" (canal que recebe o macho).
    let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
    for (v, n) in s
        .iter()
        .zip(["size[0] (largura)", "size[1] (altura)", "size[2] (comprimento)"])
    {
        positivo(*v, n)?;
    }
    let (larg, alt, comp) = (s[0], s[1], s[2]);
    let ang = p.angle.unwrap_or(60.0);
    if !(ang > 5.0 && ang < 89.0) {
        return Err("dovetail: 'angle' (graus) precisa estar entre 5 e 89".into());
    }
    let folga = p.folga.unwrap_or(0.25);
    if !folga.is_finite() || folga < 0.0 {
        return Err("'folga' precisa ser >= 0".into());
    }
    let recuo = alt / ang.to_radians().tan();
    if 2.0 * recuo >= larg - 0.4 {
        return Err(format!(
            "dovetail: ângulo {ang}° alto demais para largura {larg} x altura {alt} (o topo some); reduza a altura ou o ângulo"
        ));
    }
    let tipo = p.tipo.as_deref().unwrap_or("macho").trim().to_lowercase();
    let macho = vec![
        [-larg / 2.0, 0.0],
        [larg / 2.0, 0.0],
        [larg / 2.0 - recuo, alt],
        [-larg / 2.0 + recuo, alt],
    ];
    match tipo.as_str() {
        "macho" | "rail" | "trilho" => Ok(Csg::polygon_2d(&macho, None).extrude(comp)),
        "femea" | "fêmea" | "groove" | "canal" => {
            let parede = p.parede.unwrap_or(2.5);
            positivo(parede, "parede")?;
            let ox = larg / 2.0 + parede;
            let oh = parede + alt + folga;
            let outer = vec![[-ox, 0.0], [ox, 0.0], [ox, oh], [-ox, oh]];
            // cavidade do tamanho do macho + folga, aberta em cima (topo 1 mm acima do bloco)
            let topo_larg = larg / 2.0 - recuo + folga + (recuo / alt) * 1.0;
            let base = larg / 2.0 + folga;
            let cav = vec![
                [-base, parede],
                [base, parede],
                [topo_larg, oh + 1.0],
                [-topo_larg, oh + 1.0],
            ];
            let o = Csg::polygon_2d(&outer, None).extrude(comp);
            let c = Csg::polygon_2d(&cav, None)
                .extrude(comp + 2.0)
                .translate(geom::vetor(0.0, 0.0, -1.0));
            Ok(o.difference(&c))
        }
        outro => Err(format!("dovetail: tipo '{outro}' inválido (use macho ou femea)")),
    }
}

fn construir_snap_clip(p: &Part) -> Result<Csg, String> {
    // Clipe "C" de encaixe (abracadeira) para tubo/cabo: anel com fenda frontal (-Y).
    // "radius" = raio do tubo/cabo; "height" = largura do clipe (Z); "abertura" = fenda.
    let r_tubo = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
    let folga = p.folga.unwrap_or(0.2);
    if !folga.is_finite() || folga < 0.0 {
        return Err("'folga' precisa ser >= 0".into());
    }
    let parede = p.parede.unwrap_or(2.0);
    positivo(parede, "parede")?;
    let larg = match p.height {
        Some(h) => positivo(h, "height")?,
        None => 8.0,
    };
    let ri = r_tubo + folga;
    let ro = ri + parede;
    let abertura = p.abertura.unwrap_or(0.8 * 2.0 * ri);
    if !(abertura > 0.0 && abertura < 2.0 * ri) {
        return Err(format!(
            "snap_clip: 'abertura' precisa estar entre 0 e {:.1} mm (diâmetro interno)",
            2.0 * ri
        ));
    }
    let seg = p.segments.unwrap_or(40).clamp(12, 256);
    let anel = Csg::cylinder(ro, larg, seg, None).difference(
        &Csg::cylinder(ri, larg + 2.0, seg, None).translate(geom::vetor(0.0, 0.0, -1.0)),
    );
    let fenda = caixa_min_max(-abertura / 2.0, abertura / 2.0, -ro - 1.0, 0.0, -1.0, larg + 1.0);
    Ok(anel.difference(&fenda))
}

fn construir_forma(p: &Part) -> Result<Csg, String> {
    let forma = forma_norm(&p.shape);
    let tem_perfil = matches!(
        forma.as_str(),
        "extrude" | "extrusao" | "prisma" | "polygon" | "sweep" | "revolve" | "revolucao" | "rounded_box" | "caixa_arredondada"
    );
    if !tem_perfil && (p.fillet.is_some() || p.chamfer.is_some()) {
        return Err(format!(
            "'fillet'/'chamfer' só vale para extrude, sweep, revolve ou rounded_box; '{forma}' não tem perfil"
        ));
    }
    if forma != "loft" && p.cap.is_some() {
        return Err(format!("'cap' (flat|dome) só vale para loft; '{forma}' não é loft"));
    }
    if forma != "sweep" && (p.taper.is_some() || p.twist.is_some()) {
        return Err(format!("'taper'/'twist' só valem para sweep; '{forma}' não é sweep"));
    }
    match forma.as_str() {
        "box" | "caixa" | "cube" | "cubo" => {
            let s = vetor3(&p.size, "size", [0.0, 0.0, 0.0])?;
            for (v, n) in s.iter().zip(["size[0] (x)", "size[1] (y)", "size[2] (z)"]) {
                positivo(*v, n)?;
            }
            // Caixa centrada em X/Y e apoiada em z=0.
            Ok(Csg::cube(s[0], s[1], s[2], None).translate(geom::vetor(-s[0] / 2.0, -s[1] / 2.0, 0.0)))
        }
        "cylinder" | "cilindro" => {
            let r = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
            let h = positivo(num(p.height, 0.0, "height")?, "height")?;
            let seg = p.segments.unwrap_or(48).clamp(3, 512);
            Ok(Csg::cylinder(r, h, seg, None))
        }
        "cone" => {
            let r = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
            let r2 = match p.radius2 {
                Some(x) => {
                    if x < 0.0 || !x.is_finite() {
                        return Err("'radius2' precisa ser >= 0".into());
                    }
                    x
                }
                None => {
                    return Err("cone precisa de 'radius2' (raio do topo; use 0 para ponta)".into())
                }
            };
            if r == 0.0 && r2 == 0.0 {
                return Err("cone precisa de radius ou radius2 maior que zero".into());
            }
            let h = positivo(num(p.height, 0.0, "height")?, "height")?;
            let seg = p.segments.unwrap_or(48).clamp(3, 512);
            Ok(Csg::frustrum(r, r2, h, seg, None))
        }
        "sphere" | "esfera" | "bola" => {
            let r = positivo(num(p.radius, 0.0, "radius")?, "radius")?;
            let seg = p.segments.unwrap_or(32).clamp(6, 256);
            let stacks = p.stacks.unwrap_or((seg / 2).max(6)).clamp(3, 256);
            Ok(Csg::sphere(r, seg, stacks, None))
        }
        "extrude" | "extrusao" | "prisma" | "polygon" => {
            let perfil = p
                .profile
                .as_ref()
                .ok_or_else(|| "extrude precisa de 'profile': lista de pontos [[x, y], ...] (aceita arc/curve)".to_string())?;
            let pts = perfil_final(perfil, p, "profile")?;
            let h = positivo(num(p.height, 0.0, "height")?, "height")?;
            Ok(Csg::polygon_2d(&pts, None).extrude(h))
        }
        "loft" => construir_loft(p),
        "sweep" => construir_sweep(p),
        "tube" | "tubo" | "metalon" | "barra" => construir_tube(p),
        "torus" | "toro" | "anel" | "ring" => construir_torus(p),
        "revolve" | "revolucao" | "lathe" | "torno" => construir_revolve(p),
        "rounded_box" | "caixa_arredondada" | "rbox" => construir_rounded_box(p),
        "slot" | "oblongo" | "rasgo" => construir_slot(p),
        "gusset" | "nervura" | "mao_francesa" | "rib" => construir_gusset(p),
        "hole" | "furo" | "counterbore" => construir_hole(p),
        "bolt_hole" | "parafuso" | "furo_iso" => construir_bolt_hole(p),
        "hex_nut" | "porca" | "nut" => construir_hex_nut(p),
        "bolt" | "parafuso_3d" | "screw" => construir_bolt(p),
        "pulley" | "polia" | "roldana" => construir_pulley(p),
        "gear" | "engrenagem" => construir_gear(p),
        "battery_tray" | "berco_bateria" | "suporte_bateria" => construir_battery_tray(p),
        "dovetail" | "cauda_andorinha" | "trilho" => construir_dovetail(p),
        "snap_clip" | "clipe" | "abracadeira" => construir_snap_clip(p),
        outro => Err(format!(
            "forma desconhecida '{outro}' (use box, rounded_box, cylinder, cone, sphere, torus, tube, slot, gusset, hole, bolt_hole, hex_nut, bolt, pulley, gear, extrude, revolve, loft, sweep, battery_tray, dovetail ou snap_clip)"
        )),
    }
}

fn aplicar_transformacao(mut c: Csg, p: &Part) -> Result<Csg, String> {
    let esc = vetor3(&p.scale, "scale", [1.0, 1.0, 1.0])?;
    if esc.iter().any(|x| x.abs() < 1e-9) {
        return Err("'scale' não pode ter zero".into());
    }
    if esc != [1.0, 1.0, 1.0] {
        c = c.scale(esc[0], esc[1], esc[2]);
    }
    let rot = vetor3(&p.rotate, "rotate", [0.0, 0.0, 0.0])?;
    if rot != [0.0, 0.0, 0.0] {
        c = c.rotate(rot[0], rot[1], rot[2]);
    }
    let at = vetor3(&p.at, "at", [0.0, 0.0, 0.0])?;
    if at != [0.0, 0.0, 0.0] {
        c = c.translate(geom::vetor(at[0], at[1], at[2]));
    }
    Ok(c)
}

// ---------- encaixe relativo (anchor) ----------

fn ponto_da_face(min: &[f64; 3], max: &[f64; 3], face: &str) -> Result<[f64; 3], String> {
    let c = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, (min[2] + max[2]) / 2.0];
    match face.trim().to_lowercase().as_str() {
        "top" | "topo" => Ok([c[0], c[1], max[2]]),
        "bottom" | "base" | "fundo" => Ok([c[0], c[1], min[2]]),
        "front" | "frente" => Ok([c[0], min[1], c[2]]),
        "back" | "tras" | "trás" => Ok([c[0], max[1], c[2]]),
        "left" | "esquerda" => Ok([min[0], c[1], c[2]]),
        "right" | "direita" => Ok([max[0], c[1], c[2]]),
        "center" | "centro" => Ok(c),
        outro => Err(format!(
            "face inválida '{outro}' (use top, bottom, front, back, left, right ou center)"
        )),
    }
}

fn aplicar_anchor(forma: Csg, p: &Part, solids: &[Solid], rotulo: &str) -> Result<Csg, String> {
    let Some(anchor) = &p.anchor else {
        return Ok(forma);
    };
    let (alvo, face, offset, own) = match anchor {
        AnchorSpec::Texto(t) => {
            let s = t.trim();
            if let Some(pos) = s.rfind('.') {
                (s[..pos].to_string(), s[pos + 1..].to_string(), [0.0; 3], "bottom".to_string())
            } else {
                return Err("'anchor' em texto precisa ser \"peca.face\" (ex.: \"base.top\")".into());
            }
        }
        AnchorSpec::Detalhe { alvo, face, offset, own } => {
            let off = offset.unwrap_or([0.0; 3]);
            if off.iter().any(|v| !v.is_finite()) {
                return Err("'anchor.offset' inválido".into());
            }
            (
                alvo.clone(),
                face.clone().unwrap_or_else(|| "top".to_string()),
                off,
                own.clone().unwrap_or_else(|| "bottom".to_string()),
            )
        }
    };
    let Some(idx) = solids.iter().position(|s| s.name == alvo) else {
        let disp: Vec<&str> = solids.iter().map(|s| s.name.as_str()).collect();
        return Err(format!(
            "{rotulo}: anchor aponta para '{alvo}', que não existe ainda (peças: {:?})",
            disp
        ));
    };
    let Some((rmin, rmax)) = geom::bbox_csg(&solids[idx].csg) else {
        return Err(format!("{rotulo}: peça alvo do anchor ('{alvo}') está vazia"));
    };
    let Some((amin, amax)) = geom::bbox_csg(&forma) else {
        return Err(format!("{rotulo}: peça vazia ao aplicar anchor"));
    };
    let pref = ponto_da_face(&rmin, &rmax, &face).map_err(|e| format!("{rotulo}: {e}"))?;
    let pown = match own.trim().to_lowercase().as_str() {
        "bottom" | "base" | "fundo" | "" => ponto_da_face(&amin, &amax, "bottom")?,
        "top" | "topo" => ponto_da_face(&amin, &amax, "top")?,
        "center" | "centro" => ponto_da_face(&amin, &amax, "center")?,
        outro => {
            return Err(format!(
                "{rotulo}: anchor.own inválido '{outro}' (use bottom, top ou center)"
            ))
        }
    };
    let d = [
        pref[0] - pown[0] + offset[0],
        pref[1] - pown[1] + offset[1],
        pref[2] - pown[2] + offset[2],
    ];
    Ok(forma.translate(geom::vetor(d[0], d[1], d[2])))
}

// ---------- espelho e padrões (array) ----------

const MAX_COPIAS: usize = 400;

fn expandir_copias(base: Csg, p: &Part, rotulo: &str) -> Result<Vec<Csg>, String> {
    let mut copias = vec![base];
    if let Some(m) = &p.mirror {
        let mut planos: Vec<(usize, f64)> = Vec::new();
        match m {
            MirrorSpec::Eixo(s) => planos.push((eixo_idx(s, "mirror")?, 0.0)),
            MirrorSpec::Eixos(v) => {
                if v.is_empty() {
                    return Err(format!("{rotulo}: 'mirror' está vazio"));
                }
                for s in v {
                    planos.push((eixo_idx(s, "mirror")?, 0.0));
                }
            }
            MirrorSpec::Plano { axis, plane } => {
                if !plane.is_finite() {
                    return Err(format!("{rotulo}: 'mirror.plane' precisa ser finito"));
                }
                planos.push((eixo_idx(axis, "mirror.axis")?, *plane));
            }
        }
        for (eixo, plano) in planos {
            let atuais = copias.clone();
            for c in atuais {
                if copias.len() >= MAX_COPIAS {
                    return Err(format!("{rotulo}: passa de {MAX_COPIAS} cópias (espelho + array)"));
                }
                let mut n = Vector3::zeros();
                n[eixo] = 1.0;
                // O espelho do csgrs inverte o sentido dos polígonos (reflexão);
                // inverse() desvira para o sólido continuar "para fora".
                copias.push(c.mirror(Plane { normal: n, w: plano }).inverse());
            }
        }
    }
    if let Some(arr) = &p.array {
        match arr {
            ArraySpec::Linear { count, step } => {
                if *count < 1 {
                    return Err(format!("{rotulo}: 'array.count' precisa ser >= 1"));
                }
                if step.iter().any(|v| !v.is_finite()) {
                    return Err(format!("{rotulo}: 'array.step' inválido"));
                }
                if *count > 1 {
                    let atuais = copias.clone();
                    let mut novo = Vec::new();
                    for c in &atuais {
                        for i in 0..*count {
                            if novo.len() >= MAX_COPIAS {
                                return Err(format!("{rotulo}: passa de {MAX_COPIAS} cópias (espelho + array)"));
                            }
                            let k = i as f64;
                            novo.push(c.translate(geom::vetor(step[0] * k, step[1] * k, step[2] * k)));
                        }
                    }
                    copias = novo;
                }
            }
            ArraySpec::Circular { count, axis, center, angle, start } => {
                if *count < 2 {
                    return Err(format!("{rotulo}: 'array.count' circular precisa ser >= 2"));
                }
                let eixo = match axis {
                    Some(a) => eixo_idx(a, "array.axis")?,
                    None => 2,
                };
                let centro = center.unwrap_or([0.0, 0.0, 0.0]);
                if centro.iter().any(|v| !v.is_finite()) {
                    return Err(format!("{rotulo}: 'array.center' inválido"));
                }
                let ang = angle.unwrap_or(360.0);
                let ini = start.unwrap_or(0.0);
                if !ang.is_finite() || !ini.is_finite() || ang.abs() < 1e-9 {
                    return Err(format!("{rotulo}: 'array.angle'/'start' inválidos"));
                }
                let passo = if (ang.abs() - 360.0).abs() < 1e-6 {
                    ang / *count as f64
                } else {
                    ang / (*count - 1) as f64
                };
                let cv = geom::vetor(centro[0], centro[1], centro[2]);
                let atuais = copias.clone();
                let mut novo = Vec::new();
                for c in &atuais {
                    for i in 0..*count {
                        if novo.len() >= MAX_COPIAS {
                            return Err(format!("{rotulo}: passa de {MAX_COPIAS} cópias (espelho + array)"));
                        }
                        let a = ini + passo * i as f64;
                        let mut r = c.translate(-cv);
                        r = match eixo {
                            0 => r.rotate(a, 0.0, 0.0),
                            1 => r.rotate(0.0, a, 0.0),
                            _ => r.rotate(0.0, 0.0, a),
                        };
                        novo.push(r.translate(cv));
                    }
                }
                copias = novo;
            }
        }
    }
    Ok(copias)
}

// ---------- solver automático de juntas de tubos (meia-esquadria 45° e junta em T) ----------

#[derive(Clone)]
struct TubeSeg {
    part_idx: usize,
    solid_idx: usize,
    from: [f64; 3],
    to: [f64; 3],
    r_max: f64,
    r_cross: f64,
}

fn meio_espaco_corte(origem: [f64; 3], normal_fora: [f64; 3], tam: f64) -> Csg {
    // Cria uma caixa gigante posicionada do lado +normal_fora do plano (origem, normal_fora).
    // Ao subtrair de um tubo, remove tudo com dot(p - origem, normal_fora) > 0.
    let n = geom::normalize(normal_fora);
    let caixa = Csg::cube(tam, tam, tam, None).translate(geom::vetor(-tam * 0.5, -tam * 0.5, 0.0));
    orientar_para_segmento(caixa, origem, [origem[0] + n[0], origem[1] + n[1], origem[2] + n[2]])
}

fn construir_tube_estendido(p: &Part, from: [f64; 3], to: [f64; 3], ext_from: f64, ext_to: f64) -> Result<Csg, String> {
    let dir = geom::sub(to, from);
    let len = geom::norm(dir);
    if len < 1e-6 {
        return Err("tube: 'from' e 'to' são idênticos".into());
    }
    let w = [dir[0] / len, dir[1] / len, dir[2] / len];
    let a = [from[0] - w[0] * ext_from, from[1] - w[1] * ext_from, from[2] - w[2] * ext_from];
    let b = [to[0] + w[0] * ext_to, to[1] + w[1] * ext_to, to[2] + w[2] * ext_to];
    let mut temp = p.clone();
    temp.from = Some(a);
    temp.to = Some(b);
    temp.path = None;
    construir_tube(&temp)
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

fn r_do_tube(p: &Part) -> (f64, f64) {
    if let Some(sz) = &p.size {
        if sz.len() >= 2 {
            let hx = sz[0] * 0.5;
            let hy = sz[1] * 0.5;
            return ((hx * hx + hy * hy).sqrt(), hx.max(hy));
        }
    }
    let r = p.radius.unwrap_or(10.0);
    (r, r)
}

fn refletir_pt_mirror(mut pt: [f64; 3], m: &MirrorSpec) -> Vec<[f64; 3]> {
    let mut out = vec![pt];
    let planos: Vec<(usize, f64)> = match m {
        MirrorSpec::Eixo(s) => vec![(eixo_idx(s, "mirror").unwrap_or(0), 0.0)],
        MirrorSpec::Eixos(v) => v.iter().map(|s| (eixo_idx(s, "mirror").unwrap_or(0), 0.0)).collect(),
        MirrorSpec::Plano { axis, plane } => vec![(eixo_idx(axis, "mirror").unwrap_or(0), *plane)],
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

fn aplicar_juntas_tubos(cena: &Scene, solids: &mut [Solid], segs: &[TubeSeg]) {
    if segs.len() < 2 {
        return;
    }
    let tol = 3.0;
    for i in 0..segs.len() {
        let si = &segs[i];
        let p = &cena.parts[si.part_idx];
        let mut ext = [0.0f64; 2]; // [ext_from, ext_to]
        let mut cortes: Vec<([f64; 3], [f64; 3])> = Vec::new();
        let dir_ab = geom::normalize(geom::sub(si.to, si.from));
        let len_i = geom::norm(geom::sub(si.to, si.from));
        if len_i < 1e-3 {
            continue;
        }
        let ends = [
            (si.from, dir_ab),                             // from: dir aponta para dentro
            (si.to, [-dir_ab[0], -dir_ab[1], -dir_ab[2]]), // to: dir aponta para dentro
        ];
        for (ei, (ep, d_in)) in ends.iter().enumerate() {
            // 1) Verifica junta em L (ponta com ponta) -> corte bissetor exato (45° em 90°!).
            let mut fez_miter = false;
            for (j, sj) in segs.iter().enumerate() {
                if i == j {
                    continue;
                }
                let dir_j_ab = geom::normalize(geom::sub(sj.to, sj.from));
                let cand = [
                    (sj.from, dir_j_ab),
                    (sj.to, [-dir_j_ab[0], -dir_j_ab[1], -dir_j_ab[2]]),
                ];
                for (jp, dj_in) in cand {
                    if geom::norm(geom::sub(*ep, jp)) > tol {
                        continue;
                    }
                    let c_ang = geom::dot(*d_in, dj_in).clamp(-1.0, 1.0);
                    let ang = c_ang.acos();
                    // Só faz meia-esquadria em cantos reais (15° a 165°).
                    if ang < 0.26 || ang > 2.88 {
                        continue;
                    }
                    // Normal do plano que corta o lado de fora (aponta para o lado da barra j).
                    let n_fora = geom::normalize(geom::sub(dj_in, *d_in));
                    if geom::norm(n_fora) < 1e-6 {
                        continue;
                    }
                    let ext_val = (si.r_max / (ang * 0.5).tan().max(0.25)) + 1.5;
                    ext[ei] = ext[ei].max(ext_val);
                    cortes.push((*ep, n_fora));
                    fez_miter = true;
                    break;
                }
                if fez_miter {
                    break;
                }
            }
            if fez_miter {
                continue;
            }
            // 2) Verifica junta em T (ponta de i encosta no meio de j) -> recuo limpo face-a-face.
            for (j, sj) in segs.iter().enumerate() {
                if i == j {
                    continue;
                }
                let (d_seg, t) = dist_ponto_seg3(*ep, sj.from, sj.to);
                if d_seg <= tol && t > 0.04 && t < 0.96 {
                    let recuo = sj.r_cross;
                    if len_i > recuo * 2.0 + 10.0 {
                        ext[ei] = ext[ei].min(-recuo);
                    }
                    break;
                }
            }
        }
        if ext[0].abs() < 1e-4 && ext[1].abs() < 1e-4 && cortes.is_empty() {
            continue;
        }
        if let Ok(mut novo) = construir_tube_estendido(p, si.from, si.to, ext[0], ext[1]) {
            for (pt_c, n_fora) in cortes {
                let tam = (si.r_max * 10.0).max(200.0);
                let cut = meio_espaco_corte(pt_c, n_fora, tam);
                novo = novo.difference(&cut);
            }
            if !novo.polygons.is_empty() {
                solids[si.solid_idx].csg = novo;
            }
        }
    }
}

pub fn avaliar(cena: &Scene) -> Result<SceneResult, String> {
    if cena.parts.is_empty() {
        return Err("a cena não tem peças (lista 'parts' vazia)".into());
    }
    let mut solids: Vec<Solid> = Vec::new();
    let mut nomes: HashSet<String> = HashSet::new();
    let mut tube_segs: Vec<TubeSeg> = Vec::new();
    let mut ops = 0usize;

    for (i, p0) in cena.parts.iter().enumerate() {
        let ajustada;
        let p = match p0.catalogo.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
            Some(id) => {
                ajustada = crate::catalogo::aplicar(p0, id).map_err(|e| format!("peça #{}: {e}", i + 1))?;
                &ajustada
            }
            None => p0,
        };
        let nome = if p.name.trim().is_empty() {
            format!("peca_{}", i + 1)
        } else {
            p.name.trim().to_string()
        };
        let rotulo = format!("peça #{} ('{}')", i + 1, nome);
        let op = op_norm(&p.op).map_err(|e| format!("{rotulo}: {e}"))?;
        let base = construir_forma(p).map_err(|e| format!("{rotulo}: {e}"))?;
        let mut forma = aplicar_transformacao(base, p).map_err(|e| format!("{rotulo}: {e}"))?;
        forma = aplicar_anchor(forma, p, &solids, &rotulo)?;
        // Ordem: suaviza a superfície (subdivide) e depois faz a casca oca (shell).
        forma = aplicar_subdivide(&forma, p, &rotulo)?;
        forma = aplicar_shell(&forma, p, &rotulo)?;
        let copias = expandir_copias(forma, p, &rotulo)?;

        for (k, forma) in copias.into_iter().enumerate() {
            let nome_k = if k == 0 {
                nome.clone()
            } else {
                format!("{nome}_{}", k + 1)
            };
            if !nomes.insert(nome_k.clone()) {
                return Err(format!(
                    "peça #{} ('{}'): nome repetido ('{}' já existe; com espelho/array as cópias viram _2, _3, ...)",
                    i + 1,
                    nome,
                    nome_k
                ));
            }

            if op == "add" {
                let cor = match &p.color {
                    Some(c) => cor_hex(c).map_err(|e| format!("{rotulo}: {e}"))?,
                    None => PALETA[solids.len() % PALETA.len()],
                };
                let solid_idx = solids.len();
                solids.push(Solid {
                    name: nome_k,
                    color: cor,
                    csg: forma,
                    visible: p.visible.unwrap_or(true),
                    shape: forma_norm(&p.shape),
                });
                // Registra segmentos retos de `tube` (add, sem array/subdivide/shell) para auto-juntas 45°/T.
                if matches!(forma_norm(&p.shape).as_str(), "tube" | "tubo" | "metalon" | "barra")
                    && p.path.is_none()
                    && p.array.is_none()
                    && p.anchor.is_none()
                    && p.rotate.is_none()
                    && p.at.is_none()
                    && p.scale.is_none()
                    && p.subdivide.is_none()
                    && p.shell.is_none()
                    && p.visible.unwrap_or(true)
                {
                    if let (Some(a), Some(b)) = (p.from, p.to) {
                        let (r_max, r_cross) = r_do_tube(p);
                        let (fa, tb) = if let Some(m) = &p.mirror {
                            let fas = refletir_pt_mirror(a, m);
                            let tbs = refletir_pt_mirror(b, m);
                            (fas.get(k).copied().unwrap_or(a), tbs.get(k).copied().unwrap_or(b))
                        } else {
                            (a, b)
                        };
                        tube_segs.push(TubeSeg {
                            part_idx: i,
                            solid_idx,
                            from: fa,
                            to: tb,
                            r_max,
                            r_cross,
                        });
                    }
                }
                continue;
            }

            let alvo_nome = p.target.trim();
            if alvo_nome.is_empty() {
                return Err(format!("{rotulo}: op '{op}' precisa de 'target' (nome da peça alvo)"));
            }
            let Some(idx) = solids.iter().position(|s| s.name == alvo_nome) else {
                let disp: Vec<&str> = solids.iter().map(|s| s.name.as_str()).collect();
                return Err(format!(
                    "{rotulo}: alvo '{alvo_nome}' não existe (peças disponíveis: {:?})",
                    disp
                ));
            };
            let atual = solids[idx].csg.clone();
            solids[idx].csg = match op {
                "union" => atual.union(&forma),
                "subtract" => atual.difference(&forma),
                "intersect" => atual.intersection(&forma),
                _ => unreachable!(),
            };
            ops += 1;
        }
    }

    aplicar_juntas_tubos(cena, &mut solids, &tube_segs);

    Ok(SceneResult { solids, ops })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avaliar_com_pilha(cena_json: &str) -> Result<SceneResult, String> {
        let cena: Scene = serde_json::from_str(cena_json).unwrap();
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || avaliar(&cena))
            .unwrap()
            .join()
            .unwrap()
    }

    /// Regressão: sweep com perfil redondo em curva dentro de uma booleana
    /// (quads quase planos travavam a BSP do csgrs com stack overflow).
    #[test]
    fn sweep_redondo_em_booleana() {
        let r = avaliar_com_pilha(
            r#"{"title":"t","parts":[
              {"name":"placa","shape":"box","size":[100,60,5]},
              {"name":"cano","shape":"sweep","profile":[{"arc":[0,0,3],"start":0,"end":360,"segments":16}],
               "path":[{"arc":[0,0,20],"start":0,"end":180,"segments":16}],"op":"union","target":"placa"}
            ]}"#,
        )
        .expect("avaliar deveria funcionar");
        assert_eq!(r.solids.len(), 1);
        assert!(r.solids[0].csg.polygons.len() > 50);
    }

    /// Loft polimórfico: seções de formatos diferentes (retângulo → perfil arredondado → círculo) + dome.
    #[test]
    fn loft_polimorfico_com_dome() {
        let r = avaliar_com_pilha(
            r#"{"title":"t","parts":[
              {"name":"casco","shape":"loft","cap":"dome","segments":48,"sections":[
                {"size":[60,40],"at":[0,0,0]},
                {"profile":[[-30,-22],[30,-22],[30,22],[-30,22]],"at":[0,0,40],"rotate":10},
                {"radius":18,"at":[0,0,80]}
              ]}
            ]}"#,
        )
        .expect("loft polimórfico deveria funcionar");
        let (min, max) = geom::bbox_csg(&r.solids[0].csg).unwrap();
        assert!(max[2] > 80.0 + 1.0 && min[2] < -1.0, "domo deveria passar das pontas: {:?} {:?}", min, max);
        let vol = geom::volume_csg(&r.solids[0].csg);
        assert!(vol > 40_000.0, "volume inesperado: {vol}");
    }

    /// Sweep 3D com Bézier e afinamento: volume menor que o mesmo sweep sem taper.
    #[test]
    fn sweep_3d_com_taper() {
        let cena = |taper: &str| {
            format!(
                r#"{{"title":"t","parts":[
                  {{"name":"garfo","shape":"sweep","segments":0,"profile":[[-8,-6],[8,-6],[8,6],[-8,6]],
                    "path":[[0,0,0],[0,0,60],{{"curve":[[0,0,120],[0,40,150],[0,80,150]],"segments":16}}]
                    {taper}}}
                ]}}"#
            )
        };
        let sem = avaliar_com_pilha(&cena("")).expect("sweep 3D sem taper");
        let com = avaliar_com_pilha(&cena(r#","taper":[[0,1.0],[0.5,0.9],[1,0.35]],"twist":0"#)).expect("sweep 3D com taper");
        let v_sem = geom::volume_csg(&sem.solids[0].csg);
        let v_com = geom::volume_csg(&com.solids[0].csg);
        assert!(v_sem > 20_000.0, "volume base: {v_sem}");
        assert!(v_com < v_sem * 0.75, "taper deveria afinar: sem={v_sem} com={v_com}");
        let (_, max) = geom::bbox_csg(&com.solids[0].csg).unwrap();
        assert!(max[2] > 140.0, "caminho 3D deveria subir: {:?}", max);
    }

    /// Shell: caixa 40³ com parede 3 e abertura embaixo = 40³ - 34²·37.
    #[test]
    fn shell_caixa_oca() {
        let r = avaliar_com_pilha(
            r#"{"title":"t","parts":[{"name":"casco","shape":"box","size":[40,40,40],
                "shell":{"thickness":3,"open":["bottom"]}}]}"#,
        )
        .expect("shell deveria funcionar");
        let v = geom::volume_csg(&r.solids[0].csg);
        // paredes 3 mm em volta e teto, sem placa de baixo: 40*40*40 - 34*34*37 = 21228
        let esperado = 40.0 * 40.0 * 40.0 - 34.0 * 34.0 * 37.0;
        assert!((v - esperado).abs() / esperado < 0.02, "vol {v} != {esperado}");
    }

    /// Subdivide com crease: cubo com vincos a 35° continua cubo (volume igual).
    #[test]
    fn subdivide_preserva_cubo_com_vincos() {
        let r = avaliar_com_pilha(
            r#"{"title":"t","parts":[{"name":"cubo","shape":"box","size":[40,40,40],
                "subdivide":{"levels":2,"crease_angle":35}}]}"#,
        )
        .expect("subdivide deveria funcionar");
        let v = geom::volume_csg(&r.solids[0].csg);
        assert!((v - 64_000.0).abs() / 64_000.0 < 0.005, "cubo subdividido mudou de volume: {v}");
        assert!(r.solids[0].csg.polygons.len() > 100);
    }
}

#[cfg(test)]
mod tests_caminho {
    use super::*;

    /// Curva 2D depois de um ponto 3D mantém a altura.
    #[test]
    fn curva_2d_mantem_z() {
        let itens: Vec<ProfileItem> =
            serde_json::from_str(r#"[[0,0,50],{"curve":[[10,0],[20,10],[30,10]]}]"#).unwrap();
        let pts = expandir_caminho3(&itens, "path").unwrap();
        assert!(pts.iter().all(|p| (p[2] - 50.0).abs() < 1e-9));
    }
}

#[cfg(test)]
mod tests_entrada {
    use super::*;

    /// `interpretar_cena` remove BOM UTF-8 e expande `params`/`$var` (CLI, serve, hot-reload e MCP).
    #[test]
    fn interpretar_cena_aceita_bom_e_params() {
        let txt = "\u{feff}{\"title\":\"t\",\"params\":{\"lado\":20},\"parts\":[{\"name\":\"c\",\"shape\":\"box\",\"size\":[\"$lado\",10,10]}]}";
        let sc = interpretar_cena(txt).expect("deveria aceitar BOM e params");
        assert_eq!(sc.parts[0].size.as_ref().unwrap()[0], 20.0);
    }

    /// Suporte: base (com boss) e parede só se encostam; a colisão direta não deve acusar sobreposição.
    #[test]
    fn base_e_parede_encostadas_nao_colidem() {
        let cena = interpretar_cena(include_str!("../exemplos/suporte.json")).unwrap();
        let r = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || avaliar(&cena))
            .unwrap()
            .join()
            .unwrap()
            .expect("suporte deveria avaliar");
        let base = r.solids.iter().find(|s| s.name == "base").unwrap();
        let parede = r.solids.iter().find(|s| s.name == "parede").unwrap();
        assert!(
            !geom::malhas_colidem(&base.csg, &parede.csg),
            "contato tangente nao deveria contar como colisao"
        );
    }
}
