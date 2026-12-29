// Servidor local (HTTP + JSON) e hot-reload do arquivo de cena.
use crate::critic;
use crate::geom;
use crate::params;
use crate::render;
use crate::report;
use crate::scene::{self, avaliar, Part, Scene};
use crate::tubos;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

pub struct Estado {
    pub cena: Scene,
    pub arquivo: Option<PathBuf>,
    pub out: PathBuf,
    pub render: bool,
    pub largura: u32,
    pub altura: u32,
    pub relatorio: Value,
    pub texto: String,
    pub stamp: u64,
    pub mtime: Option<SystemTime>,
    pub historico: Vec<Value>,
    pub hist_id: u64,
}

impl Estado {
    pub fn novo(cena: Scene, arquivo: Option<PathBuf>, out: PathBuf, render: bool, largura: u32, altura: u32) -> Estado {
        let mtime = arquivo
            .as_ref()
            .and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        Estado {
            cena,
            arquivo,
            out,
            render,
            largura,
            altura,
            relatorio: json!({"ok": false, "erro": "ainda não avaliado"}),
            texto: String::new(),
            stamp: 0,
            mtime,
            historico: Vec::new(),
            hist_id: 0,
        }
    }
}

fn caminho_texto(p: &PathBuf) -> String {
    let s = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()).to_string_lossy().to_string();
    s.replace("\\\\?\\", "")
}

/// Guarda um snapshot da cena (até 50) antes de uma alteração.
pub fn snapshot(e: &mut Estado, rotulo: &str) {
    if let Ok(v) = serde_json::to_value(&e.cena) {
        e.hist_id += 1;
        let id = e.hist_id;
        e.historico.push(json!({"id": id, "label": rotulo, "scene": v}));
        if e.historico.len() > 50 {
            e.historico.remove(0);
        }
    }
}

fn nome_corte(eixo: &str, pos: f64) -> String {
    let p = format!("{:.2}", pos).replace('-', "m").replace('.', "p");
    format!("corte_{}{}.png", eixo, p)
}

/// Gera os cortes declarados em scene.cortes (PNG por corte + comprimentos por peça).
fn gerar_cortes(e: &Estado, solids: &[geom::Solid], alertas: &mut Vec<String>) -> Vec<Value> {
    let mut saida = Vec::new();
    let Some(cortes) = &e.cena.cortes else {
        return saida;
    };
    for c in cortes {
        let eixo = match c.eixo.trim().to_lowercase().as_str() {
            "x" => 0usize,
            "y" => 1usize,
            "z" => 2usize,
            outro => {
                alertas.push(format!("corte: eixo inválido '{outro}' (use x, y ou z)"));
                continue;
            }
        };
        if !c.pos.is_finite() {
            alertas.push("corte: pos inválido".into());
            continue;
        }
        let mut todos: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut partes = Vec::new();
        for s in solids.iter().filter(|s| s.visible) {
            let tris = geom::tris_do_csg(&s.csg);
            let sec = critic::secao_plano(&tris, eixo, c.pos);
            if sec.segmentos.is_empty() {
                continue;
            }
            let comp = critic::comprimento_secao(&sec);
            todos.extend(sec.segmentos.iter().copied());
            partes.push(json!({
                "part": s.name,
                "segments": sec.segmentos.len(),
                "section_length_mm": (comp * 100.0).round() / 100.0,
                "bbox": sec.bbox.map(|(a, b)| json!([[a[0], a[1]], [b[0], b[1]]])),
            }));
        }
        let nome = nome_corte(&c.eixo.to_lowercase(), c.pos);
        let png = if let Some(rgb) = critic::desenhar_secao(&todos, 600, 420) {
            match render::salvar_png(&e.out.join(&nome), 600, 420, &rgb) {
                Ok(()) => Some(nome.clone()),
                Err(err) => {
                    alertas.push(format!("corte: {err}"));
                    None
                }
            }
        } else {
            None
        };
        saida.push(json!({
            "axis": (["x", "y", "z"][eixo]),
            "pos_mm": c.pos,
            "png": png,
            "parts": partes,
        }));
    }
    saida
}

/// Avalia a cena, exporta arquivos, renderiza as vistas e monta o relatório.
pub fn processar(e: &mut Estado) -> Value {
    e.stamp += 1;
    let res = match avaliar(&e.cena) {
        Ok(r) => r,
        Err(msg) => {
            e.relatorio = json!({"ok": false, "erro": msg});
            e.texto = format!("ERRO: {msg}\n");
            return e.relatorio.clone();
        }
    };
    let (mut rel, mut txt) = report::montar(&e.cena, &res);
    let mut alertas: Vec<String> = rel["alerts"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();

    if let Err(err) = std::fs::create_dir_all(&e.out) {
        alertas.push(format!("não consegui criar a pasta de saída {}: {err}", e.out.display()));
    }
    let bloqueado = rel.get("blocked").and_then(|v| v.as_bool()).unwrap_or(false);
    let tris = geom::triangulos(&res.solids);
    let stl = e.out.join("modelo.stl");
    let obj = e.out.join("modelo.obj");
    let obj_blender = e.out.join("modelo_blender.obj");
    let m3f = e.out.join("modelo.3mf");
    let mut exportou = false;
    if bloqueado {
        // Critic bloqueou: não gera nem deixa para trás arquivo de exportação antigo.
        for f in [&stl, &obj, &obj_blender, &m3f] {
            let _ = std::fs::remove_file(f);
        }
    } else {
        exportou = true;
        if let Err(err) = geom::exportar_stl(&tris, &stl) {
            alertas.push(format!("STL: {err}"));
        }
        if let Err(err) = geom::exportar_obj(&res.solids, &obj) {
            alertas.push(format!("OBJ: {err}"));
        }
        if let Err(err) = geom::exportar_obj_com_unidade(&res.solids, &obj_blender, 0.001, true, "m") {
            alertas.push(format!("OBJ Blender: {err}"));
        }
        let esp = rel["critic"]["thickness_min_mm"].as_f64().or_else(|| rel["critic"]["espessura_min"].as_f64()).unwrap_or(0.8);
        let mat = e
            .cena
            .esforco
            .as_ref()
            .and_then(|x| x.material.clone())
            .unwrap_or_else(|| "pla".to_string());
        let metas = vec![
            ("thickness_min_mm".to_string(), format!("{esp:.2}")),
            ("material".to_string(), mat),
            ("critic".to_string(), "ok".to_string()),
            ("cortes".to_string(), e.cena.cortes.as_ref().map(|c| c.len()).unwrap_or(0).to_string()),
        ];
        if let Err(err) = geom::exportar_3mf(&res.solids, &m3f, &e.cena.title, &metas) {
            alertas.push(format!("3MF: {err}"));
        }
    }
    let cortes_rel = gerar_cortes(e, &res.solids, &mut alertas);
    rel["sections"] = json!(cortes_rel);
    let mut vistas_ok = false;
    if e.render {
        match render::renderizar(&res.solids, &e.out, e.largura, e.altura) {
            Ok(()) => vistas_ok = true,
            Err(err) => alertas.push(format!("render: {err}")),
        }
    }

    rel["alerts"] = json!(alertas);
    rel["files"] = json!({
        "dir": caminho_texto(&e.out),
        "report_json": caminho_texto(&e.out.join("relatorio.json")),
        "report_txt": caminho_texto(&e.out.join("relatorio.txt")),
        "stl": if exportou { Some(caminho_texto(&stl)) } else { None },
        "obj": if exportou { Some(caminho_texto(&obj)) } else { None },
        "obj_blender": if exportou { Some(caminho_texto(&obj_blender)) } else { None },
        "3mf": if exportou { Some(caminho_texto(&m3f)) } else { None },
        "blocked": bloqueado,
        "sections": rel["sections"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c["png"].as_str().map(|n| caminho_texto(&e.out.join(n)))).collect::<Vec<_>>())
            .unwrap_or_default(),
        "views": if vistas_ok { Some(caminho_texto(&e.out.join("vistas.png"))) } else { None },
        "view_order": ["frente (esquerda cima)", "lado (direita cima)", "topo (esquerda baixo)", "isometrica (direita baixo)"],
    });
    rel["stamp"] = json!(e.stamp);

    // Reescreve o texto com os alertas atualizados (render/export podem ter falhado).
    if !alertas.is_empty() {
        if let Some(pos) = txt.find("Alertas:") {
            txt.truncate(pos);
        } else if let Some(pos) = txt.find("Colisões:") {
            txt.truncate(pos);
            txt.push_str("Colisões: ver relatório\n");
        }
        txt.push_str("Alertas:\n");
        for a in &alertas {
            txt.push_str(&format!("- {}\n", a));
        }
    }
    if vistas_ok {
        txt.push_str(&format!(
            "Vistas em {}: vistas.png = frente | lado (linha de cima), topo | isométrica (linha de baixo).\n",
            e.out.display()
        ));
    } else if e.render {
        txt.push_str("Vistas: não geradas.\n");
    }
    for c in rel["sections"].as_array().into_iter().flatten() {
        if let Some(png) = c["png"].as_str() {
            let partes: Vec<String> = c["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| format!("{} {} mm", p["part"].as_str().unwrap_or("?"), p["section_length_mm"]))
                .collect();
            txt.push_str(&format!(
                "Corte {}={}: {} (vazio: nenhum corpo no plano)\n",
                c["axis"].as_str().unwrap_or("?"),
                c["pos_mm"],
                if partes.is_empty() { "sem interseção".to_string() } else { partes.join("; ") }
            ));
            txt.push_str(&format!("Corte em {}.\n", e.out.join(png).display()));
        }
    }
    // Moldes desenvolvidos dos cortes de tubos (esquadria/sela): gera/atualiza o PNG.
    let moldes_png = e.out.join("moldes_tubos.png");
    let plano_tubos = tubos::plano(&e.cena);
    if plano_tubos.qtd_moldes() > 0 {
        match tubos::salvar_moldes(&plano_tubos, &moldes_png) {
            Ok(n) => {
                rel["files"]["pipe_cuts_png"] = json!(caminho_texto(&moldes_png));
                txt.push_str(&format!(
                    "Moldes de corte dos tubos ({}): {}\n",
                    n,
                    moldes_png.display()
                ));
            }
            Err(err) => txt.push_str(&format!("Moldes de corte: erro ao gerar PNG: {err}\n")),
        }
    } else {
        let _ = std::fs::remove_file(&moldes_png);
    }
    if bloqueado {
        txt.push_str(&format!(
            "Arquivos em {}: relatorio.json, relatorio.txt{} (STL/OBJ/3MF bloqueados pelo crítico)\n",
            e.out.display(),
            if vistas_ok { ", vistas.png" } else { "" }
        ));
    } else {
        txt.push_str(&format!(
            "Arquivos em {}: modelo.stl (mm), modelo.obj (mm), modelo_blender.obj (m, Y-up), modelo.3mf, relatorio.json, relatorio.txt{}\n",
            e.out.display(),
            if vistas_ok { ", vistas.png" } else { "" }
        ));
    }

    let _ = std::fs::write(e.out.join("relatorio.json"), serde_json::to_string_pretty(&rel).unwrap_or_default());
    let _ = std::fs::write(e.out.join("relatorio.txt"), &txt);
    e.relatorio = rel;
    e.texto = txt;
    e.relatorio.clone()
}

fn resposta(e: &Estado) -> Value {
    let ok = e.relatorio.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut v = json!({
        "ok": ok,
        "stamp": e.stamp,
        "report": e.relatorio,
        "text": e.texto,
        "scene": e.cena,
    });
    if !ok {
        v["erro"] = e.relatorio.get("erro").cloned().unwrap_or(json!("erro"));
    }
    v
}

fn carregar_arquivo(e: &mut Estado, texto: &str, path: PathBuf) -> Result<(), String> {
    let sc: Scene = scene::interpretar_cena(texto)?;
    e.mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    e.cena = sc;
    e.arquivo = Some(path);
    Ok(())
}

pub fn ajuda_rpc() -> Value {
    json!({
        "ok": true,
        "comandos": {
            "ping": "{}",
            "get_scene": "{} → cena atual",
            "get_report": "{} → último relatório",
            "eval": "{} → reavalia, renderiza e exporta",
            "load": "{\"cmd\":\"load\",\"path\":\"exemplos/suporte.json\"} → troca a cena (e passa a observar o arquivo)",
            "set_scene": "{\"cmd\":\"set_scene\",\"scene\":{...}} → substitui a cena inteira",
            "add_part": "{\"cmd\":\"add_part\",\"part\":{\"name\":\"furo\",\"shape\":\"cylinder\",\"radius\":5,\"height\":30,\"at\":[0,0,-5],\"op\":\"subtract\",\"target\":\"base\"}}",
            "update_part": "{\"cmd\":\"update_part\",\"name\":\"base\",\"part\":{\"size\":[80,40,8]}} → muda só os campos enviados",
            "remove_part": "{\"cmd\":\"remove_part\",\"name\":\"furo\"}",
            "secao": "{\"cmd\":\"secao\",\"eixo\":\"z\",\"pos\":24} → corte: comprimentos por peça, bbox e PNG (secao.png) sem alterar a cena",
            "cortes_tubos": "{} → plano de cortes de tubos (esquadria/sela/comprimento) + moldes_tubos.png",
            "historico": "{} → lista de snapshots (id, label) e o id atual",
            "reverter": "{\"cmd\":\"reverter\",\"id\":3} → volta a cena ao snapshot 3 (sem id: desfaz a última alteração)"
        },
        "notas": [
            "Toda alteração já reavalia, renderiza as vistas e devolve o relatório em report/text.",
            "Unidade: mm. X = largura, Y = profundidade, Z = altura.",
            "Formas: box (size [x,y,z]), rounded_box (size [x,y,z], fillet), cylinder (radius, height), cone (radius, radius2, height), sphere (radius), torus (radius, radius2/tube), tube (from/to ou height; radius+thickness/inner_radius ou size [w,h]+thickness para metalon), extrude (profile, height), revolve (profile [r,z], angle?), loft (sections), sweep (profile + path).",
            "extrude/sweep aceitam profile com pontos [x,y], arcos {\"arc\":[cx,cy,raio],\"start\":0,\"end\":90} e curvas {\"curve\":[[c1x,c1y],[c2x,c2y],[ex,ey]]}; fillet r e chamfer c arredondam/chanfram os cantos do perfil 2D.",
            "loft polimórfico: sections [{\"profile\":[...] | \"size\":[x,y] | \"radius\":r, \"at\":[x,y,z], \"rotate\":graus}]; cada seção pode ter perfil livre (pontos/arcos/curvas Bézier); reamostragem por comprimento de arco preserva os cantos. cap: \"flat\" | \"dome\" | {\"start\":\"dome\",\"end\":\"dome\",\"height\":h}.",
            "sweep: profile (seção transversal) + path (caminho 2D/3D: [x,y], [x,y,z], arc, curve) e opcional closed:true; taper: s | [[t,escala],...] | [[t,esc_u,esc_v],...] (t = fração do comprimento de arco); twist: graus totais.",
            "shell: 2.5 | {\"thickness\":2.5,\"open\":[\"bottom\"]} → casca oca (deslocamento de malha; open: bottom|top|front|back|left|right). Funciona em qualquer malha fechada (inclusive loft/sweep/subdivide).",
            "subdivide: 1 | {\"levels\":1..3,\"crease_angle\":35} → Catmull-Clark com vincos por ângulo; a ordem é transformações → subdivide → shell → mirror/array.",
            "mirror: \"x\" | [\"x\",\"y\"] | {\"axis\":\"x\",\"plane\":0}; array: {\"count\":4,\"step\":[20,0,0]} (linear) ou {\"count\":6,\"axis\":\"z\",\"center\":[0,0,0],\"angle\":360,\"start\":0} (circular). Copias podem ser ferramenta (subtract/union) e viram nome_2, nome_3...",
            "anchor: \"base.top\" ou {\"ref\":\"base\",\"face\":\"top\",\"offset\":[0,0,0],\"own\":\"bottom\"} encaixa o ponto own (bottom/top/center) da peça no centro da face (top/bottom/front/back/left/right/center) da peça ref.",
            "ops: add (padrão), union, subtract, intersect — as três últimas precisam de target com o nome de uma peça já criada.",
            "Campos opcionais: at [x,y,z], rotate [rx,ry,rz] em graus, scale [sx,sy,sz], color '#rrggbb', segments, visible, note.",
            "As vistas ficam em /vistas.png (frente | lado / topo | isométrica) e o relatório em /api/report.",
            "Critic: scene.critico {\"ativo\":true,\"manifold\":true,\"auto_intersecao\":true,\"espessura_min\":0.8,\"bloquear\":true}; com problema e bloquear=true, STL/OBJ/3MF não são exportados (report.blocked=true).",
            "Diagnóstico: scene.cortes [{eixo,pos}], scene.esforco {carga_n,material,eixo,engaste,infill}; por peça: material, mate {ref,folga} e frame {origem,eixo}. Relatório traz massa/CG, critic, clearances, mates, frames, effort, sections.",
            "Tubos: tube/redondo/metalon/barra com from/to sem rotate/at/scale/array/anchor ganham juntas automáticas; o relatório traz pipe_cuts (comprimento, esquadria em graus, sela com recuo) e moldes_tubos.png; RPC cortes_tubos mostra só o plano.",
            "Saída: modelo.stl, modelo.obj, modelo_blender.obj (m, Y-up), modelo.3mf (multi-corpo com metadados), corte_*.png, moldes_tubos.png; RPC: secao, cortes_tubos, historico, reverter."
        ]
    })
}

pub fn rpc(e: &mut Estado, req: Value) -> Value {
    let cmd = req.get("cmd").and_then(|v| v.as_str()).unwrap_or("").to_string();
    match cmd.as_str() {
        "ping" => json!({"ok": true, "pong": true, "stamp": e.stamp}),
        "help" | "ajuda" => ajuda_rpc(),
        "get_scene" => json!({"ok": true, "scene": e.cena, "scene_path": e.arquivo.as_ref().map(caminho_texto)}),
        "get_report" => json!({"ok": true, "stamp": e.stamp, "report": e.relatorio, "text": e.texto}),
        "eval" | "render" | "export" | "reavaliar" => {
            processar(e);
            resposta(e)
        }
        "load" | "carregar" => {
            let Some(path) = req.get("path").and_then(|v| v.as_str()) else {
                return json!({"ok": false, "erro": "load precisa de 'path'"});
            };
            let pb = PathBuf::from(path);
            let texto = match std::fs::read_to_string(&pb) {
                Ok(t) => t,
                Err(err) => return json!({"ok": false, "erro": format!("não consegui ler {}: {err}", pb.display())}),
            };
            if let Err(msg) = carregar_arquivo(e, &texto, pb) {
                return json!({"ok": false, "erro": msg});
            }
            e.historico.clear();
            processar(e);
            resposta(e)
        }
        "set_scene" => {
            let Some(v) = req.get("scene") else {
                return json!({"ok": false, "erro": "set_scene precisa de 'scene'"});
            };
            let exp = match params::expandir_cena(v) {
                Ok(x) => x,
                Err(err) => return json!({"ok": false, "erro": format!("erro em params: {err}")}),
            };
            let sc: Scene = match serde_json::from_value(exp) {
                Ok(s) => s,
                Err(err) => return json!({"ok": false, "erro": format!("cena inválida: {err}")}),
            };
            snapshot(e, "set_scene");
            e.cena = sc;
            e.arquivo = None;
            e.mtime = None;
            processar(e);
            resposta(e)
        }
        "add_part" => {
            let Some(v) = req.get("part") else {
                return json!({"ok": false, "erro": "add_part precisa de 'part'"});
            };
            let p: Part = match serde_json::from_value(v.clone()) {
                Ok(p) => p,
                Err(err) => return json!({"ok": false, "erro": format!("peça inválida: {err}")}),
            };
            snapshot(e, &format!("add {}", if p.name.is_empty() { "peça" } else { &p.name }));
            e.cena.parts.push(p);
            processar(e);
            resposta(e)
        }
        "update_part" => {
            let Some(nome) = req.get("name").and_then(|v| v.as_str()) else {
                return json!({"ok": false, "erro": "update_part precisa de 'name'"});
            };
            let Some(mud) = req.get("part").and_then(|v| v.as_object()) else {
                return json!({"ok": false, "erro": "update_part precisa de 'part' (objeto com os campos a mudar)"});
            };
            let Some(idx) = e.cena.parts.iter().position(|p| p.name == nome) else {
                return json!({"ok": false, "erro": format!("peça '{nome}' não existe")});
            };
            let mut base = match serde_json::to_value(&e.cena.parts[idx]) {
                Ok(Value::Object(m)) => m,
                _ => return json!({"ok": false, "erro": "falha interna ao ler a peça"}),
            };
            for (k, v) in mud {
                base.insert(k.clone(), v.clone());
            }
            let p: Part = match serde_json::from_value(Value::Object(base)) {
                Ok(p) => p,
                Err(err) => return json!({"ok": false, "erro": format!("peça inválida: {err}")}),
            };
            if p.name != nome {
                return json!({"ok": false, "erro": "update_part não muda o nome; use remove_part + add_part"});
            }
            snapshot(e, &format!("update {nome}"));
            e.cena.parts[idx] = p;
            processar(e);
            resposta(e)
        }
        "remove_part" => {
            let Some(nome) = req.get("name").and_then(|v| v.as_str()) else {
                return json!({"ok": false, "erro": "remove_part precisa de 'name'"});
            };
            let Some(idx) = e.cena.parts.iter().position(|p| p.name == nome) else {
                return json!({"ok": false, "erro": format!("peça '{nome}' não existe")});
            };
            snapshot(e, &format!("remove {nome}"));
            e.cena.parts.remove(idx);
            processar(e);
            resposta(e)
        }
        "cortes_tubos" | "pipe_cuts" => {
            let plano = tubos::plano(&e.cena);
            let mut png = Value::Null;
            if plano.qtd_moldes() > 0 {
                let _ = std::fs::create_dir_all(&e.out);
                let p = e.out.join("moldes_tubos.png");
                match tubos::salvar_moldes(&plano, &p) {
                    Ok(_) => png = json!(caminho_texto(&p)),
                    Err(err) => return json!({"ok": false, "erro": err}),
                }
            }
            json!({
                "ok": true,
                "text": tubos::texto(&plano),
                "pipe_cuts": plano.json,
                "png": png,
            })
        }
        "historico" | "history" => {
            let lista: Vec<Value> = e
                .historico
                .iter()
                .map(|h| json!({"id": h["id"], "label": h["label"], "parts": h["scene"]["parts"].as_array().map(|a| a.len()).unwrap_or(0)}))
                .collect();
            json!({"ok": true, "atual": e.hist_id, "stamp": e.stamp, "historico": lista})
        }
        "reverter" | "revert" | "undo" => {
            let alvo = req.get("id").and_then(|v| v.as_u64());
            let Some(pos) = e.historico.iter().rposition(|h| match alvo {
                Some(id) => h["id"].as_u64() == Some(id),
                None => true,
            }) else {
                return json!({"ok": false, "erro": if alvo.is_some() { "snapshot não existe" } else { "nada para reverter" }});
            };
            let snap = e.historico.remove(pos);
            let id = snap["id"].clone();
            match serde_json::from_value::<Scene>(snap["scene"].clone()) {
                Ok(sc) => {
                    e.cena = sc;
                    e.hist_id = id.as_u64().unwrap_or(e.hist_id);
                    let _ = e.historico.drain(pos..);
                }
                Err(err) => return json!({"ok": false, "erro": format!("snapshot inválido: {err}")}),
            }
            processar(e);
            let mut r = resposta(e);
            r["reverted_to"] = id;
            r
        }
        "secao" | "section" => {
            let eixo_txt = req.get("eixo").or_else(|| req.get("axis")).and_then(|v| v.as_str()).unwrap_or("z").to_lowercase();
            let eixo = match eixo_txt.as_str() {
                "x" => 0usize,
                "y" => 1usize,
                "z" => 2usize,
                outro => return json!({"ok": false, "erro": format!("eixo inválido '{outro}' (use x, y ou z)")}),
            };
            let Some(pos) = req.get("pos").and_then(|v| v.as_f64()) else {
                return json!({"ok": false, "erro": "secao precisa de 'pos' (número)"});
            };
            let res = match avaliar(&e.cena) {
                Ok(r) => r,
                Err(msg) => return json!({"ok": false, "erro": msg}),
            };
            let mut todos: Vec<([f64; 2], [f64; 2])> = Vec::new();
            let mut partes = Vec::new();
            for s in res.solids.iter().filter(|s| s.visible) {
                let tris = geom::tris_do_csg(&s.csg);
                let sec = critic::secao_plano(&tris, eixo, pos);
                if sec.segmentos.is_empty() {
                    continue;
                }
                let comp = critic::comprimento_secao(&sec);
                todos.extend(sec.segmentos.iter().copied());
                partes.push(json!({
                    "part": s.name,
                    "segments": sec.segmentos.len(),
                    "section_length_mm": (comp * 100.0).round() / 100.0,
                    "bbox": sec.bbox.map(|(a, b)| json!([[a[0], a[1]], [b[0], b[1]]])),
                }));
            }
            let mut png_rel = Value::Null;
            if let Some(rgb) = critic::desenhar_secao(&todos, 600, 420) {
                let _ = std::fs::create_dir_all(&e.out);
                let p = e.out.join("secao.png");
                match render::salvar_png(&p, 600, 420, &rgb) {
                    Ok(()) => png_rel = json!(caminho_texto(&p)),
                    Err(err) => return json!({"ok": false, "erro": err}),
                }
            }
            json!({
                "ok": true,
                "axis": (["x", "y", "z"][eixo]),
                "pos_mm": pos,
                "parts": partes,
                "segments": todos.len(),
                "png": png_rel,
            })
        }
        outro => json!({"ok": false, "erro": format!("comando desconhecido '{outro}' (use help)")}),
    }
}

fn responder(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// Só aceita pedidos endereçados à própria máquina (contra DNS rebinding) e,
/// vindos de navegador, da mesma origem do viewer (contra CSRF).
fn pedido_local(host: &str, origin: Option<&str>) -> bool {
    let nome = host.rsplit_once(':').map_or(host, |(n, _)| n);
    (nome == "127.0.0.1" || nome == "localhost") && origin.map_or(true, |o| o == format!("http://{host}"))
}

fn atender(mut stream: TcpStream, estado: Arc<Mutex<Estado>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let leitor_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut leitor = BufReader::new(leitor_stream);
    let mut linha = String::new();
    if leitor.read_line(&mut linha).unwrap_or(0) == 0 {
        return;
    }
    let mut it = linha.split_whitespace();
    let metodo = it.next().unwrap_or("").to_string();
    let alvo = it.next().unwrap_or("/").to_string();
    let mut content_len = 0usize;
    let mut host = String::new();
    let mut origin: Option<String> = None;
    loop {
        let mut h = String::new();
        match leitor.read_line(&mut h) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if h == "\r\n" || h == "\n" {
            break;
        }
        let low = h.to_ascii_lowercase();
        if let Some(v) = low.strip_prefix("host:") {
            host = v.trim().to_string();
        }
        if let Some(v) = low.strip_prefix("origin:") {
            origin = Some(v.trim().to_string());
        }
        if let Some(v) = low.strip_prefix("content-length:") {
            content_len = v.trim().parse().unwrap_or(0);
        }
    }
    if !pedido_local(&host, origin.as_deref()) {
        responder(&mut stream, "403 Forbidden", "text/plain; charset=utf-8", b"pedido recusado: use o endereco local");
        return;
    }
    let mut body = Vec::new();
    if content_len > 0 && content_len <= 16 * 1024 * 1024 {
        body.resize(content_len, 0);
        if leitor.read_exact(&mut body).is_err() {
            body.clear();
        }
    }
    let caminho = alvo.split('?').next().unwrap_or("/").to_string();

    if metodo == "POST" && (caminho == "/rpc" || caminho == "/api/rpc") {
        let req: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(err) => {
                let r = json!({"ok": false, "erro": format!("JSON inválido: {err}")});
                responder(&mut stream, "200 OK", "application/json; charset=utf-8", r.to_string().as_bytes());
                return;
            }
        };
        let resp = match estado.lock() {
            Ok(mut e) => rpc(&mut e, req),
            Err(_) => json!({"ok": false, "erro": "estado travado"}),
        };
        responder(&mut stream, "200 OK", "application/json; charset=utf-8", resp.to_string().as_bytes());
        return;
    }

    if metodo != "GET" && metodo != "HEAD" {
        responder(&mut stream, "405 Method Not Allowed", "text/plain; charset=utf-8", b"use GET ou POST /rpc");
        return;
    }

    match caminho.as_str() {
        "/" | "/index.html" => {
            responder(&mut stream, "200 OK", "text/html; charset=utf-8", include_str!("viewer.html").as_bytes());
        }
        "/three.module.min.js" => {
            responder(&mut stream, "200 OK", "text/javascript; charset=utf-8", include_str!("three.module.min.js").as_bytes());
        }
        "/api/status" => {
            let resp = match estado.lock() {
                Ok(e) => json!({
                    "ok": e.relatorio.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                    "stamp": e.stamp,
                    "report": e.relatorio,
                    "text": e.texto,
                    "scene": e.cena,
                    "scene_path": e.arquivo.as_ref().map(caminho_texto),
                    "out": caminho_texto(&e.out),
                    "render": e.render,
                }),
                Err(_) => json!({"ok": false, "erro": "estado travado"}),
            };
            responder(&mut stream, "200 OK", "application/json; charset=utf-8", resp.to_string().as_bytes());
        }
        "/api/report" => {
            let resp = match estado.lock() {
                Ok(e) => json!({"ok": true, "stamp": e.stamp, "report": e.relatorio, "text": e.texto}),
                Err(_) => json!({"ok": false, "erro": "estado travado"}),
            };
            responder(&mut stream, "200 OK", "application/json; charset=utf-8", resp.to_string().as_bytes());
        }
        "/api/scene" => {
            let resp = match estado.lock() {
                Ok(e) => serde_json::to_string_pretty(&e.cena).unwrap_or_default(),
                Err(_) => "{}".to_string(),
            };
            responder(&mut stream, "200 OK", "application/json; charset=utf-8", resp.as_bytes());
        }
        "/vistas.png" | "/vista_frente.png" | "/vista_lado.png" | "/vista_topo.png" | "/vista_iso.png" => {
            let nome = &caminho[1..];
            let dados = estado.lock().ok().and_then(|e| std::fs::read(e.out.join(nome)).ok());
            match dados {
                Some(d) => responder(&mut stream, "200 OK", "image/png", &d),
                None => responder(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"imagem ainda nao gerada"),
            }
        }
        "/modelo.stl" | "/modelo.obj" | "/modelo.3mf" => {
            let nome = &caminho[1..];
            let dados = estado.lock().ok().and_then(|e| std::fs::read(e.out.join(nome)).ok());
            let ctype = if nome.ends_with(".stl") {
                "model/stl"
            } else if nome.ends_with(".3mf") {
                "application/vnd.ms-package.3dmanufacturing-3dmodel+xml"
            } else {
                "text/plain; charset=utf-8"
            };
            match dados {
                Some(d) => responder(&mut stream, "200 OK", ctype, &d),
                None => responder(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"arquivo nao gerado"),
            }
        }
        outro if outro.starts_with("/corte_") && outro.ends_with(".png") && outro.len() > 12 && !outro.contains("..") => {
            let nome = &outro[1..];
            let ok_chars = nome.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
            let dados = if ok_chars {
                estado.lock().ok().and_then(|e| std::fs::read(e.out.join(nome)).ok())
            } else {
                None
            };
            match dados {
                Some(d) => responder(&mut stream, "200 OK", "image/png", &d),
                None => responder(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"corte nao gerado"),
            }
        }
        _ => responder(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"404: use / , /api/status , /api/report , /api/scene , /vistas.png , /modelo.stl , /modelo.3mf ou POST /rpc"),
    }
}

/// Sobe o servidor HTTP em 127.0.0.1:porta. Se houver arquivo de cena, observa mudanças (hot-reload).
pub fn servir(estado: Estado, porta: u16) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", porta))
        .map_err(|e| format!("não consegui abrir a porta {porta}: {e}"))?;
    let estado = Arc::new(Mutex::new(estado));

    // Observa o arquivo da cena atual (pode mudar com load/carregar; set_scene desliga o hot-reload).
    {
        let st = estado.clone();
        let _ = std::thread::Builder::new()
            .name("forja-hot-reload".into())
            .stack_size(32 * 1024 * 1024)
            .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(400));
            let mut e = match st.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let Some(path) = e.arquivo.clone() else {
                continue;
            };
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if mt.is_some() && mt != e.mtime {
                e.mtime = mt;
                let lido = std::fs::read_to_string(&path).map_err(|err| err.to_string());
                match lido {
                    Ok(texto) => match scene::interpretar_cena(&texto) {
                        Ok(sc) => {
                            snapshot(&mut e, "hot-reload");
                            e.cena = sc;
                            let rel = processar(&mut e);
                            let ok = rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                            eprintln!("[hot-reload] {} → {}", path.display(), if ok { "ok" } else { "com erro" });
                        }
                        Err(err) => {
                            e.stamp += 1;
                            let msg = format!("{err} ({})", path.display());
                            e.relatorio = json!({"ok": false, "erro": msg, "stamp": e.stamp});
                            e.texto = format!("ERRO: {msg}\n");
                            eprintln!("[hot-reload] {msg}");
                        }
                    },
                    Err(err) => eprintln!("[hot-reload] não consegui ler {}: {err}", path.display()),
                }
            }
        });
    }

    for conexao in listener.incoming() {
        match conexao {
            Ok(stream) => {
                let st = estado.clone();
                let _ = std::thread::Builder::new()
                    .name("forja-http".into())
                    .stack_size(32 * 1024 * 1024)
                    .spawn(move || atender(stream, st));
            }
            Err(err) => eprintln!("[http] erro de conexão: {err}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests_seguranca {
    use super::pedido_local;

    #[test]
    fn so_aceita_pedido_local() {
        assert!(pedido_local("127.0.0.1:4777", None));
        assert!(pedido_local("localhost:4777", Some("http://localhost:4777")));
        assert!(!pedido_local("evil.example:4777", None));
        assert!(!pedido_local("127.0.0.1:4777", Some("https://evil.example")));
    }
}
