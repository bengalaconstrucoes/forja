// Servidor MCP (Model Context Protocol) via stdio (JSON-RPC 2.0, uma mensagem por linha).
// Permite que qualquer IA (Claude Code, Cursor, Antigravity, etc.) controle o Forja diretamente.
use crate::critic;
use crate::geom;
use crate::hardware;
use crate::render;
use crate::scene::{self, Scene};
use crate::server::{self, Estado};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

const PROTOCOL_VERSION: &str = "2024-11-05";

fn schema_json() -> Value {
    json!({
        "unit": "mm",
        "axes": {"X": "largura", "Y": "profundidade", "Z": "altura"},
        "shapes": {
            "box": "size [x,y,z] (centrada em X/Y, base em z=0)",
            "rounded_box": "size [x,y,z], fillet (arredonda cantos XY)",
            "cylinder": "radius, height, segments?",
            "cone": "radius, radius2 (0=ponta), height, segments?",
            "sphere": "radius, segments?, stacks?",
            "torus": "radius (maior), radius2/tube (raio do tubo), segments?, stacks?",
            "tube": "from [x,y,z] + to [x,y,z] (ou height vertical); redondo (radius, inner_radius?|thickness?) ou metalon retangular (size [w,h], thickness?)",
            "extrude": "profile (pontos [x,y], arc, curve), height, fillet?|chamfer?",
            "slot": "size [comp,larg,alt], segments? (furo/chapa oblonga com pontas semicirculares)",
            "gusset": "size [base,altura,espessura] (nervura/mão-francesa triangular em XZ)",
            "hole": "radius, height, counterbore_radius?, counterbore_depth? (furo com rebaixo opcional)",
            "bolt_hole": "metric (M2..M12), height, fit? (clearance|tap|insert), head? (none|socket|hex) — tabela ISO automática",
            "hex_nut": "metric (M2..M12), height?, radius? (meia-chave AF opcional) — porca sextavada real ou cavidade para porca presa",
            "bolt": "metric (M2..M12), height? (comprimento da haste, padrão 25), head? (hex|socket) — parafuso imprimível em 3D com rosca simplificada ISO",
            "pulley": "radius, height, groove_radius?, bore_radius? — polia/roldana com canal semicircular e furo central",
            "gear": "teeth (6..200), module? (padrão 2.0), height?, bore_radius? — engrenagem reta",
            "revolve": "profile [[r,z], ...] (r >= 0), angle? (1..360, padrão 360), segments?, fillet?|chamfer?",
            "loft": "sections [{profile|size|radius, at [x,y,z], rotate?}], cap? (flat|dome|{start,end,height}), segments?",
            "sweep": "profile, path (2D/3D: [x,y], [x,y,z], arc, curve), closed?, taper?, twist?, fillet?|chamfer?"
        },
        "ops": ["add", "union", "subtract", "intersect"],
        "common_part_fields": [
            "name", "shape", "op", "target", "at", "rotate", "scale", "anchor",
            "mirror", "array", "subdivide", "shell", "color", "material", "visible",
            "note", "mate", "frame"
        ],
        "pipe_cuts_note": "Tubos (tube/tubo/metalon/barra) com from/to, sem rotate/at/scale/array/anchor, ganham juntas automáticas: pontas que se encontram viram esquadria (45° em canto de 90°); ponta no meio de outro tubo vira sela com recuo. Use forja_pipe_cuts para o plano de cortes + moldes.",
        "scene_fields": ["title", "unit", "params", "parts", "critico", "cortes", "esforco"],
        "params_note": "Declare 'params': {'cel_l': 75.5, 'parede': 3.0} e use '$cel_l + 2*$parede' ou '=sqrt($a^2+$b^2)' em qualquer campo numérico.",
        "esforco_fields": {
            "carga_n": "carga aplicada em Newtons",
            "material": "id de material (ver forja_materials)",
            "eixo": "x|y|z (opcional; padrão: maior dimensão da peça)",
            "engaste": "bool (false=bi-apoiada, true=balanço/engaste)",
            "infill": "0.1..1.0 (opcional; reduz E, Fy e densidade em peças FDM)"
        },
        "materials": critic::listar_materiais_json()
    })
}

fn tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "forja_help",
                "description": "Guia rápido do Forja: formas CAD, operações booleanas, encaixes, materiais e fluxo de trabalho para projetar peças imprimíveis em 3D ou estruturas/chassis.",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_schema",
                "description": "Devolve o schema estruturado do JSON da cena (formas, campos, materiais e unidades).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_materials",
                "description": "Lista os materiais disponíveis para cálculo de massa, centro de gravidade (CG) e resistência estrutural (E, Fy, densidade).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_get_scene",
                "description": "Retorna a cena JSON atual em memória e o caminho do arquivo (se houver).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_set_scene",
                "description": "Substitui a cena inteira por um novo JSON de cena, avalia a geometria, roda o crítico, calcula massa/CG/esforço e exporta vistas PNG + STL/OBJ/3MF.",
                "inputSchema": {
                    "type": "object",
                    "required": ["scene"],
                    "properties": {
                        "scene": {"type": "object", "description": "Objeto cena {title, parts, critico?, cortes?, esforco?}"}
                    }
                }
            },
            {
                "name": "forja_load",
                "description": "Carrega um arquivo cena.json do disco e avalia imediatamente.",
                "inputSchema": {
                    "type": "object",
                    "required": ["path"],
                    "properties": {
                        "path": {"type": "string", "description": "Caminho do arquivo JSON"}
                    }
                }
            },
            {
                "name": "forja_save",
                "description": "Salva a cena atual em um arquivo JSON no disco.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Caminho de destino (opcional se já carregou um arquivo)"}
                    }
                }
            },
            {
                "name": "forja_add_part",
                "description": "Adiciona uma peça (ou ferramenta booleana subtract/union/intersect) à cena e reavalia tudo.",
                "inputSchema": {
                    "type": "object",
                    "required": ["part"],
                    "properties": {
                        "part": {"type": "object", "description": "Definição da peça (ver forja_schema)"}
                    }
                }
            },
            {
                "name": "forja_update_part",
                "description": "Atualiza apenas os campos informados de uma peça existente (por nome) e reavalia.",
                "inputSchema": {
                    "type": "object",
                    "required": ["name", "part"],
                    "properties": {
                        "name": {"type": "string"},
                        "part": {"type": "object"}
                    }
                }
            },
            {
                "name": "forja_remove_part",
                "description": "Remove uma peça existente pelo nome e reavalia.",
                "inputSchema": {
                    "type": "object",
                    "required": ["name"],
                    "properties": {
                        "name": {"type": "string"}
                    }
                }
            },
            {
                "name": "forja_eval",
                "description": "Reavalia a cena atual: gera relatório completo (dimensões, volume, massa, CG, colisões, clearances, mates, esforço, crítico), vistas PNG e exporta STL/OBJ/3MF.",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_section",
                "description": "Corta a cena com um plano (eixo x|y|z na posição pos em mm), devolve comprimento/bbox por peça e salva secao.png.",
                "inputSchema": {
                    "type": "object",
                    "required": ["pos"],
                    "properties": {
                        "axis": {"type": "string", "enum": ["x", "y", "z"], "default": "z"},
                        "pos": {"type": "number", "description": "Posição do plano em mm"}
                    }
                }
            },
            {
                "name": "forja_pipe_cuts",
                "description": "Plano de cortes dos tubos (tube/metalon/redondo): comprimento de cada corte, tipo de corte em cada ponta (reta, esquadria em graus ou sela/cope com recuo), peça de referência e moldes desenvolvidos em moldes_tubos.png (em base64).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_mass_properties",
                "description": "Retorna massa (g/kg), volume, centro de gravidade (CG) e bounding box de cada peça e do conjunto total (útil para equilibrar Picavet/gimbal ou distribuição de peso de chassi).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_history",
                "description": "Lista os snapshots recentes da cena para undo/rollback.",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_revert",
                "description": "Reverte a cena para o último snapshot (ou para um id específico) e reavalia.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "description": "ID opcional do snapshot"}
                    }
                }
            },
            {
                "name": "forja_fastener_specs",
                "description": "Tabela ISO de fixadores métricos M2..M12 (furo passante, rosca, inserto térmico, cabeça allen DIN 912 e porca sextavada DIN 934).",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "forja_render_view",
                "description": "Renderiza uma vista específica (front, back, left, right, top, bottom, iso, iso_back, iso_bottom) com foco opcional em uma peça (close-up) e opção isolate=true. Devolve a imagem PNG em base64.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "view": {"type": "string", "enum": ["front", "back", "left", "right", "top", "bottom", "iso", "iso_back", "iso_bottom"], "default": "iso"},
                        "focus_part": {"type": "string", "description": "Nome da peça para dar zoom/enquadrar"},
                        "isolate": {"type": "boolean", "default": false, "description": "Se true, esconde as outras peças"}
                    }
                }
            },
            {
                "name": "forja_measure",
                "description": "Mede distância mínima real entre duas peças, distância entre CGs, deltas [dx,dy,dz] e (se forem tubes com from/to) o ângulo em graus entre elas.",
                "inputSchema": {
                    "type": "object",
                    "required": ["a", "b"],
                    "properties": {
                        "a": {"type": "string", "description": "Nome da primeira peça"},
                        "b": {"type": "string", "description": "Nome da segunda peça"}
                    }
                }
            },
            {
                "name": "forja_export_parts",
                "description": "Exporta cada peça visível em seu próprio arquivo STL individual (<pasta>/<nome>.stl), opcionalmente assentada em Z=0 (lay_flat=true) pronta para o fatiador 3D.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "dir": {"type": "string", "description": "Subpasta ou caminho de saída (padrão: <out>/pecas)"},
                        "lay_flat": {"type": "boolean", "default": true, "description": "Se true, move cada peça para apoiar em Z=0"}
                    }
                }
            },
            {
                "name": "forja_suggest_orientation",
                "description": "Testa as 6 orientações ortogonais de uma peça para impressão 3D FDM e sugere a melhor (menor overhang > 60° e maior área de contato com a mesa).",
                "inputSchema": {
                    "type": "object",
                    "required": ["part"],
                    "properties": {
                        "part": {"type": "string", "description": "Nome da peça"}
                    }
                }
            }
        ]
    })
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 { chunk[1] as usize } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as usize } else { 0 };
        out.push(T[b0 >> 2] as char);
        out.push(T[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 { T[((b1 & 0x0f) << 2) | (b2 >> 6)] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[b2 & 0x3f] as char } else { '=' });
    }
    out
}

fn ler_png_content(path: &std::path::Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(json!({
        "type": "image",
        "data": base64_encode(&bytes),
        "mimeType": "image/png"
    }))
}

fn tool_ok(v: &Value) -> Value {
    let txt = match v.get("text").and_then(|t| t.as_str()) {
        Some(t) if !t.is_empty() => format!("{t}\n{}", serde_json::to_string_pretty(v).unwrap_or_default()),
        _ => serde_json::to_string_pretty(v).unwrap_or_default(),
    };
    json!({
        "content": [{"type": "text", "text": txt}],
        "isError": false
    })
}

fn tool_ok_com_imagem(v: &Value, img_path: Option<&std::path::Path>) -> Value {
    let txt = match v.get("text").and_then(|t| t.as_str()) {
        Some(t) if !t.is_empty() => format!("{t}\n{}", serde_json::to_string_pretty(v).unwrap_or_default()),
        _ => serde_json::to_string_pretty(v).unwrap_or_default(),
    };
    let mut content = vec![json!({"type": "text", "text": txt})];
    if let Some(p) = img_path {
        if let Some(img) = ler_png_content(p) {
            content.push(img);
        }
    }
    json!({
        "content": content,
        "isError": false
    })
}

fn tool_err(msg: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": msg}],
        "isError": true
    })
}

fn chamar_tool(estado: &mut Estado, nome: &str, args: &Value) -> Value {
    match nome {
        "forja_help" => tool_ok(&server::ajuda_rpc()),
        "forja_schema" => tool_ok(&schema_json()),
        "forja_materials" => tool_ok(&json!({"ok": true, "materials": critic::listar_materiais_json()})),
        "forja_get_scene" => tool_ok(&server::rpc(estado, json!({"cmd": "get_scene"}))),
        "forja_set_scene" => {
            let Some(sc) = args.get("scene") else {
                return tool_err("forja_set_scene precisa do argumento 'scene'");
            };
            let r = server::rpc(estado, json!({"cmd": "set_scene", "scene": sc}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_load" => {
            let Some(p) = args.get("path").and_then(|x| x.as_str()) else {
                return tool_err("forja_load precisa de 'path'");
            };
            let r = server::rpc(estado, json!({"cmd": "load", "path": p}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_save" => {
            let path = args
                .get("path")
                .and_then(|x| x.as_str())
                .map(PathBuf::from)
                .or_else(|| estado.arquivo.clone());
            let Some(p) = path else {
                return tool_err("informe 'path' (nenhum arquivo carregado ainda)");
            };
            let txt = match serde_json::to_string_pretty(&estado.cena) {
                Ok(t) => t,
                Err(e) => return tool_err(&format!("erro ao serializar cena: {e}")),
            };
            if let Err(e) = std::fs::write(&p, txt) {
                return tool_err(&format!("erro ao salvar {}: {e}", p.display()));
            }
            estado.arquivo = Some(p.clone());
            estado.mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            tool_ok(&json!({"ok": true, "saved": p.display().to_string()}))
        }
        "forja_add_part" => {
            let Some(part) = args.get("part") else {
                return tool_err("forja_add_part precisa de 'part'");
            };
            let r = server::rpc(estado, json!({"cmd": "add_part", "part": part}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_update_part" => {
            let (Some(n), Some(part)) = (args.get("name").and_then(|x| x.as_str()), args.get("part")) else {
                return tool_err("forja_update_part precisa de 'name' e 'part'");
            };
            let r = server::rpc(estado, json!({"cmd": "update_part", "name": n, "part": part}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_remove_part" => {
            let Some(n) = args.get("name").and_then(|x| x.as_str()) else {
                return tool_err("forja_remove_part precisa de 'name'");
            };
            let r = server::rpc(estado, json!({"cmd": "remove_part", "name": n}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_eval" => {
            let r = server::rpc(estado, json!({"cmd": "eval"}));
            let vpath = estado.render.then(|| estado.out.join("vistas.png"));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, vpath.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_section" => {
            let axis = args.get("axis").and_then(|x| x.as_str()).unwrap_or("z");
            let Some(pos) = args.get("pos").and_then(|x| x.as_f64()) else {
                return tool_err("forja_section precisa de 'pos' (número)");
            };
            let r = server::rpc(estado, json!({"cmd": "secao", "eixo": axis, "pos": pos}));
            let spath = estado.out.join("secao.png");
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                tool_ok_com_imagem(&r, Some(spath.as_path()))
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_pipe_cuts" => {
            let r = server::rpc(estado, json!({"cmd": "cortes_tubos"}));
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                let img = r["png"]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.exists());
                tool_ok_com_imagem(&r, img.as_deref())
            } else {
                tool_err(&r.to_string())
            }
        }
        "forja_mass_properties" => {
            if estado.stamp == 0 {
                server::processar(estado);
            }
            let total = estado.relatorio.get("total").cloned().unwrap_or(Value::Null);
            let parts: Vec<Value> = estado
                .relatorio
                .get("parts")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .map(|p| {
                            json!({
                                "name": p["name"],
                                "material": p["material"],
                                "mass_g": p["mass_g"],
                                "volume_cm3": p["volume_cm3"],
                                "cg_mm": p["cg_mm"],
                                "bbox": p["bbox"],
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            tool_ok(&json!({"ok": true, "total": total, "parts": parts}))
        }
        "forja_history" => tool_ok(&server::rpc(estado, json!({"cmd": "historico"}))),
        "forja_revert" => {
            let mut req = json!({"cmd": "reverter"});
            if let Some(id) = args.get("id") {
                req["id"] = id.clone();
            }
            let r = server::rpc(estado, req);
            if r.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) { tool_ok(&r) } else { tool_err(&r.to_string()) }
        }
        "forja_fastener_specs" => tool_ok(&json!({"ok": true, "fasteners": hardware::listar_json()})),
        "forja_render_view" => {
            let vista = args.get("view").and_then(|v| v.as_str()).unwrap_or("iso");
            let focus = args.get("focus_part").and_then(|v| v.as_str());
            let isolate = args.get("isolate").and_then(|v| v.as_bool()).unwrap_or(false);
            let res = match scene::avaliar(&estado.cena) {
                Ok(r) => r,
                Err(e) => return tool_err(&e),
            };
            let rgb = match render::renderizar_unica(&res.solids, vista, focus, isolate, estado.largura, estado.altura) {
                Ok(img) => img,
                Err(e) => return tool_err(&e),
            };
            let _ = std::fs::create_dir_all(&estado.out);
            let p = estado.out.join("vista_custom.png");
            if let Err(e) = render::salvar_png(&p, estado.largura, estado.altura, &rgb) {
                return tool_err(&e);
            }
            let meta = json!({"ok": true, "view": vista, "focus_part": focus, "isolate": isolate, "png": p.display().to_string()});
            tool_ok_com_imagem(&meta, Some(p.as_path()))
        }
        "forja_measure" => {
            let (Some(na), Some(nb)) = (args.get("a").and_then(|v| v.as_str()), args.get("b").and_then(|v| v.as_str())) else {
                return tool_err("forja_measure precisa de 'a' e 'b'");
            };
            let res = match scene::avaliar(&estado.cena) {
                Ok(r) => r,
                Err(e) => return tool_err(&e),
            };
            let Some(sa) = res.solids.iter().find(|s| s.name == na) else {
                return tool_err(&format!("peça '{na}' não encontrada"));
            };
            let Some(sb) = res.solids.iter().find(|s| s.name == nb) else {
                return tool_err(&format!("peça '{nb}' não encontrada"));
            };
            let ta = geom::tris_do_csg(&sa.csg);
            let tb = geom::tris_do_csg(&sb.csg);
            let dmin = critic::dist_min(&ta, &tb);
            let (_, cga) = critic::volume_e_cg(&ta);
            let (_, cgb) = critic::volume_e_cg(&tb);
            let dcg = geom::sub(cgb, cga);
            let dist_cg = geom::norm(dcg);
            let mut angle_deg: Option<f64> = None;
            let pa = estado.cena.parts.iter().find(|p| p.name == na);
            let pb = estado.cena.parts.iter().find(|p| p.name == nb);
            if let (Some(pa), Some(pb)) = (pa, pb) {
                if let (Some(a0), Some(a1), Some(b0), Some(b1)) = (pa.from, pa.to, pb.from, pb.to) {
                    let va = geom::normalize(geom::sub(a1, a0));
                    let vb = geom::normalize(geom::sub(b1, b0));
                    let cos_a = geom::dot(va, vb).clamp(-1.0, 1.0);
                    angle_deg = Some((cos_a.acos().to_degrees() * 100.0).round() / 100.0);
                }
            }
            tool_ok(&json!({
                "ok": true,
                "a": na,
                "b": nb,
                "min_distance_mm": (dmin * 100.0).round() / 100.0,
                "cg_distance_mm": (dist_cg * 100.0).round() / 100.0,
                "cg_delta_mm": [(dcg[0]*100.0).round()/100.0, (dcg[1]*100.0).round()/100.0, (dcg[2]*100.0).round()/100.0],
                "angle_deg": angle_deg
            }))
        }
        "forja_export_parts" => {
            let lay_flat = args.get("lay_flat").and_then(|v| v.as_bool()).unwrap_or(true);
            let dir = args
                .get("dir")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| estado.out.join("pecas"));
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return tool_err(&format!("não consegui criar {}: {e}", dir.display()));
            }
            let res = match scene::avaliar(&estado.cena) {
                Ok(r) => r,
                Err(e) => return tool_err(&e),
            };
            let mut arquivos = Vec::new();
            for s in res.solids.iter().filter(|s| s.visible) {
                let mut tris = geom::triangulos(std::slice::from_ref(s));
                if tris.is_empty() {
                    continue;
                }
                if lay_flat {
                    let z_min = tris
                        .iter()
                        .flat_map(|t| t.p.iter())
                        .map(|p| p[2])
                        .fold(f64::INFINITY, f64::min);
                    if z_min.is_finite() {
                        for t in &mut tris {
                            for p in &mut t.p {
                                p[2] -= z_min;
                            }
                        }
                    }
                }
                let nome_arq = format!("{}.stl", s.name.replace(['/', '\\', ' ', ':'], "_"));
                let p = dir.join(&nome_arq);
                if let Err(e) = geom::exportar_stl(&tris, &p) {
                    return tool_err(&format!("erro ao exportar {}: {e}", p.display()));
                }
                arquivos.push(json!({"part": s.name, "path": p.display().to_string(), "triangles": tris.len()}));
            }
            tool_ok(&json!({"ok": true, "dir": dir.display().to_string(), "lay_flat": lay_flat, "exported": arquivos}))
        }
        "forja_suggest_orientation" => {
            let Some(nome) = args.get("part").and_then(|v| v.as_str()) else {
                return tool_err("forja_suggest_orientation precisa de 'part'");
            };
            let res = match scene::avaliar(&estado.cena) {
                Ok(r) => r,
                Err(e) => return tool_err(&e),
            };
            let Some(s) = res.solids.iter().find(|s| s.name == nome) else {
                return tool_err(&format!("peça '{nome}' não encontrada"));
            };
            let tris = geom::tris_do_csg(&s.csg);
            let mut r = critic::sugerir_orientacao_impressao(&tris);
            r["part"] = json!(nome);
            tool_ok(&r)
        }
        outro => tool_err(&format!("tool desconhecida: '{outro}'")),
    }
}

pub fn servir_stdio(
    cena_inicial: Option<PathBuf>,
    out: PathBuf,
    render: bool,
    largura: u32,
    altura: u32,
) -> Result<(), String> {
    let (cena, arq) = match cena_inicial {
        Some(p) => {
            let txt = std::fs::read_to_string(&p)
                .map_err(|e| format!("não consegui ler {}: {e}", p.display()))?;
            let sc = scene::interpretar_cena(&txt).map_err(|e| format!("{e} ({})", p.display()))?;
            (sc, Some(p))
        }
        None => (Scene { title: "nova_cena".into(), ..Scene::default() }, None),
    };
    let mut estado = Estado::novo(cena, arq, out, render, largura, altura);
    if !estado.cena.parts.is_empty() {
        server::processar(&mut estado);
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out_w = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trim = line.trim();
        if trim.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trim) {
            Ok(v) => v,
            Err(e) => {
                let resp = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {e}")}});
                let _ = writeln!(out_w, "{}", resp);
                let _ = out_w.flush();
                continue;
            }
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(json!({}));

        // Notificações (sem id) não têm resposta JSON-RPC.
        if id.is_none() {
            continue;
        }
        let id = id.unwrap();

        let resp = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "forja", "version": "0.1.0"}
                }
            }),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": tools_list()}),
            "tools/call" => {
                let tname = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let targs = params.get("arguments").cloned().unwrap_or(json!({}));
                let res = chamar_tool(&mut estado, tname, &targs);
                json!({"jsonrpc": "2.0", "id": id, "result": res})
            }
            outro => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("Method not found: {outro}")}
            }),
        };
        if writeln!(out_w, "{}", resp).is_err() || out_w.flush().is_err() {
            break;
        }
    }
    Ok(())
}
