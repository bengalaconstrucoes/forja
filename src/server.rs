// Servidor local (HTTP + JSON) e hot-reload do arquivo de cena.
use crate::critic;
use crate::geom;
use crate::params;
use crate::render;
use crate::report;
use crate::scene::{self, avaliar, Part, Scene};
use crate::tubos;
use serde_json::{json, Value};
use std::collections::HashMap;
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

/// Vista explodida: afasta cada peça do centro do conjunto (fator = fração da distância
/// ao centro; 0.6 = 60% mais longe). Desenha em isométrica e salva explodida.png.
pub fn gerar_explodida(e: &Estado, solids: &[geom::Solid], fator: f64) -> Result<PathBuf, String> {
    // (triângulos, centro, caixa) por peça visível
    let mut por_peca: Vec<(Vec<geom::Tri>, [f64; 3], ([f64; 3], [f64; 3]))> = Vec::new();
    let mut gmin = [f64::INFINITY; 3];
    let mut gmax = [f64::NEG_INFINITY; 3];
    for s in solids.iter().filter(|s| s.visible) {
        let ts = geom::triangulos(std::slice::from_ref(s));
        if ts.is_empty() {
            continue;
        }
        let mut mn = [f64::INFINITY; 3];
        let mut mx = [f64::NEG_INFINITY; 3];
        for t in &ts {
            for p in &t.p {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
        }
        for k in 0..3 {
            gmin[k] = gmin[k].min(mn[k]);
            gmax[k] = gmax[k].max(mx[k]);
        }
        por_peca.push((ts, [0.5 * (mn[0] + mx[0]), 0.5 * (mn[1] + mx[1]), 0.5 * (mn[2] + mx[2])], (mn, mx)));
    }
    if por_peca.is_empty() {
        return Err("nada visível para explodir".into());
    }
    let g = [0.5 * (gmin[0] + gmax[0]), 0.5 * (gmin[1] + gmax[1]), 0.5 * (gmin[2] + gmax[2])];
    let diag_global = geom::norm([gmax[0] - gmin[0], gmax[1] - gmin[1], gmax[2] - gmin[2]]);
    let caixas: Vec<([f64; 3], [f64; 3])> = por_peca.iter().map(|x| x.2).collect();
    let mut todos: Vec<geom::Tri> = Vec::new();
    for (mut ts, c, (mn, mx)) in por_peca {
        // Peça aninhada dentro da caixa de outra (ex.: bateria dentro do casco): sai
        // para cima, senão ficaria escondida dentro da peça externa.
        let aninhada = caixas.iter().any(|(omn, omx)| {
            omn[0] - 1.0 <= mn[0] && mx[0] <= omx[0] + 1.0
                && omn[1] - 1.0 <= mn[1] && mx[1] <= omx[1] + 1.0
                && omn[2] - 1.0 <= mn[2] && mx[2] <= omx[2] + 1.0
                && (omn[0] < mn[0] - 1.0 || omn[1] < mn[1] - 1.0 || omn[2] < mn[2] - 1.0 || omx[0] > mx[0] + 1.0 || omx[1] > mx[1] + 1.0 || omx[2] > mx[2] + 1.0)
        });
        let mut d = [c[0] - g[0], c[1] - g[1], c[2] - g[2]];
        let l = geom::norm(d);
        let desl = if aninhada {
            let u = [d[0] / l.max(1e-6) * 0.25, d[1] / l.max(1e-6) * 0.25, 1.0];
            let lu = geom::norm(u);
            let amp = fator * diag_global * 0.42;
            [u[0] / lu * amp, u[1] / lu * amp, u[2] / lu * amp]
        } else {
            if l < 1e-6 {
                d = [0.0, 0.0, 1.0];
            } else {
                d = [d[0] / l, d[1] / l, d[2] / l];
            }
            [d[0] * fator * l, d[1] * fator * l, d[2] * fator * l + fator * 8.0]
        };
        for t in &mut ts {
            for p in &mut t.p {
                p[0] += desl[0];
                p[1] += desl[1];
                p[2] += desl[2];
            }
        }
        todos.extend(ts);
    }
    let (w, h) = (e.largura.max(640), e.altura.max(480));
    let rgb = render::renderizar_tris(&todos, "iso", w, h)?;
    let _ = std::fs::create_dir_all(&e.out);
    let p = e.out.join("explodida.png");
    render::salvar_png(&p, w, h, &rgb)?;
    Ok(p)
}

/// Lista as imagens prontas (vistas, explodida, cortes) para o agente abrir.
pub fn arquivos_vistas(e: &Estado) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |nome: &str, rotulo: &str| {
        let p = e.out.join(nome);
        if p.exists() {
            out.push(json!({"name": nome, "label": rotulo, "path": caminho_texto(&p)}));
        }
    };
    add("vistas.png", "folha 2x2: frente | lado / topo | isométrica");
    add("vista_frente.png", "frente");
    add("vista_lado.png", "lado");
    add("vista_topo.png", "topo");
    add("vista_iso.png", "isométrica");
    add("explodida.png", "vista explodida");
    for c in e.relatorio["sections"].as_array().into_iter().flatten() {
        if let Some(n) = c["png"].as_str() {
            let rot = format!("corte {}={}", c["axis"].as_str().unwrap_or("?"), c["pos_mm"]);
            add(n, &rot);
        }
    }
    out
}

/// "Diálogo" com a cena: o que encaixa, o que sobrepõe (e quanto mover), pontos fracos,
/// paredes finas, peças soltas, bloqueios e próximos passos sugeridos.
pub fn situacao_de(e: &Estado) -> Value {
    let rel = &e.relatorio;
    if !rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return json!({"ok": false, "erro": rel.get("erro").cloned().unwrap_or(json!("cena ainda não avaliada"))});
    }
    let mut bbox: HashMap<String, ([f64; 3], [f64; 3])> = HashMap::new();
    for p in rel["parts"].as_array().into_iter().flatten() {
        if let (Some(n), Some(b)) = (p["name"].as_str(), p.get("bbox")) {
            if let (Some(mn), Some(mx)) = (b["min"].as_array(), b["max"].as_array()) {
                if mn.len() == 3 && mx.len() == 3 {
                    let v3 = |a: &Vec<Value>| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)];
                    bbox.insert(n.to_string(), (v3(mn), v3(mx)));
                }
            }
        }
    }
    // Encaixes
    let mates = rel["mates"].as_array().cloned().unwrap_or_default();
    let (m_ok, m_bad): (Vec<Value>, Vec<Value>) = mates.into_iter().partition(|m| m["ok"].as_bool().unwrap_or(false));

    // Sobreposições + ajuste sugerido (menor translação por eixo)
    let mut overlaps = Vec::new();
    let mut acoes: Vec<String> = Vec::new();
    for c in rel["collisions"].as_array().into_iter().flatten() {
        let a = c["a"].as_str().unwrap_or("?");
        let b = c["b"].as_str().unwrap_or("?");
        let mut ajuste = Value::Null;
        if let (Some((mina, maxa)), Some((minb, maxb))) = (bbox.get(a), bbox.get(b)) {
            let ca = [(mina[0] + maxa[0]) / 2.0, (mina[1] + maxa[1]) / 2.0, (mina[2] + maxa[2]) / 2.0];
            let cb = [(minb[0] + maxb[0]) / 2.0, (minb[1] + maxb[1]) / 2.0, (minb[2] + maxb[2]) / 2.0];
            let mut melhor: Option<(usize, f64, f64)> = None;
            for k in 0..3 {
                let ov = maxa[k].min(maxb[k]) - mina[k].max(minb[k]);
                if ov > 0.0 && melhor.map(|m| ov < m.1).unwrap_or(true) {
                    let sinal = if cb[k] >= ca[k] { 1.0 } else { -1.0 };
                    melhor = Some((k, ov, sinal));
                }
            }
            if let Some((k, ov, sinal)) = melhor {
                let eixo = ["x", "y", "z"][k];
                let delta = (((ov + 0.5) * 10.0).round()) / 10.0 * sinal;
                let txt = format!("mova '{}' em {} {:+.1} mm (ou use \"op\": \"union\"/\"subtract\" com target '{}')", b, eixo, delta, a);
                acoes.push(format!("Sobreposição {} x {}: {}", a, b, txt));
                ajuste = json!({"axis": eixo, "move_part": b, "delta_mm": delta, "text": txt});
            }
        }
        if ajuste.is_null() {
            acoes.push(format!("Sobreposição {} x {}: afaste as peças ou use union/subtract", a, b));
        }
        overlaps.push(json!({"a": a, "b": b, "volume_mm3": c["volume_mm3"], "adjustment": ajuste}));
    }

    // Encaixes com problema
    for m in &m_bad {
        let parte = m["part"].as_str().unwrap_or("?");
        let alvo = m["ref"].as_str().unwrap_or("?");
        let medida = m["min_distance_mm"].as_f64().unwrap_or(0.0);
        let pedida = m["clearance_requested_mm"].as_f64().unwrap_or(0.0);
        let status = m["status"].as_str().unwrap_or("?");
        let falta = (pedida - medida).max(0.1);
        let txt = if status == "colide" || medida <= 1e-6 {
            format!("Encaixe {} x {} {}: afaste '{}' ~{:.1} mm de '{}' ou reduza a folga pedida", parte, alvo, status, parte, falta, alvo)
        } else {
            format!("Encaixe {} x {}: folga medida {:.2} mm < pedida {:.2} mm; afaste {:.1} mm ou reduza a folga", parte, alvo, medida, pedida, falta)
        };
        acoes.push(txt);
    }

    // Pontos fracos (esforço)
    let mut weak: Vec<Value> = Vec::new();
    if let Some(ep) = rel["effort"]["parts"].as_array() {
        for p in ep {
            let sf = p["safety_factor"].as_f64().unwrap_or(9999.0);
            let ok = p["ok"].as_bool().unwrap_or(true);
            if !ok || sf < 3.0 {
                weak.push(json!({
                    "part": p["name"], "safety_factor": sf, "stress_mpa": p["stress_mpa"],
                    "deflection_mm": p["deflection_mm"], "ok": ok,
                }));
            }
        }
    }
    weak.sort_by(|a, b| {
        a["safety_factor"].as_f64().unwrap_or(9999.0).partial_cmp(&b["safety_factor"].as_f64().unwrap_or(9999.0)).unwrap_or(std::cmp::Ordering::Equal)
    });
    // Agrupa pontos fracos iguais (ex.: as 8 pás: "helice (x4), helice_b (x4)").
    {
        let mut grupos: Vec<(String, Vec<String>, f64, Value, Value)> = Vec::new();
        for w in &weak {
            let nome = w["part"].as_str().unwrap_or("?").to_string();
            let base = nome.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_').to_string();
            let sf = w["safety_factor"].as_f64().unwrap_or(0.0);
            if let Some(g) = grupos.iter_mut().find(|g| g.0 == base && (g.2 - sf).abs() < 0.01) {
                g.1.push(nome);
            } else {
                grupos.push((base, vec![nome], sf, w["stress_mpa"].clone(), w["deflection_mm"].clone()));
            }
        }
        for (base, nomes, sf, tensao, flecha) in grupos {
            let rot = if nomes.len() == 1 {
                format!("'{}'", nomes[0])
            } else {
                format!("'{}' (x{})", base, nomes.len())
            };
            acoes.push(format!(
                "Reforce {} (FS {:.2}, tensão {} MPa, flecha {} mm): aumente a seção, reduza o vão ou troque o material",
                rot, sf, tensao, flecha
            ));
        }
    }

    // Paredes finas (perto do mínimo)
    let lim = rel["critic"]["limits"]["min_thickness_mm"].as_f64().unwrap_or(0.8);
    let mut thin: Vec<Value> = Vec::new();
    for p in rel["critic"]["parts"].as_array().into_iter().flatten() {
        if let Some(t) = p["min_thickness_mm"].as_f64() {
            if t.is_finite() && t < 1.5 * lim {
                thin.push(json!({"part": p["name"], "min_thickness_mm": t, "limit_mm": lim}));
            }
        }
    }
    thin.sort_by(|a, b| a["min_thickness_mm"].as_f64().unwrap_or(0.0).partial_cmp(&b["min_thickness_mm"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
    for t in thin.iter().take(4) {
        acoes.push(format!(
            "Parede fina em '{}': {} mm (mínimo {} mm); engrosse ou reduza a profundidade do vazado",
            t["part"].as_str().unwrap_or("?"),
            t["min_thickness_mm"],
            lim
        ));
    }

    // Peças soltas: usa a distância mínima real (clearances) até a peça mais próxima.
    // Ignora quem já tem encaixe (mate) declarado e ok.
    let floating = rel["connectivity"]["floating"].clone();
    let mut com_mate: Vec<String> = Vec::new();
    for m in &m_ok {
        if let Some(p) = m["part"].as_str() {
            com_mate.push(p.to_string());
        }
        if let Some(r) = m["ref"].as_str() {
            com_mate.push(r.to_string());
        }
    }
    let base_nome = |n: &str| n.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_').to_string();
    let bases_com_mate: Vec<String> = com_mate.iter().map(|n| base_nome(n)).collect();
    let mut prox: HashMap<String, (f64, String)> = HashMap::new();
    for c in rel["clearances"].as_array().into_iter().flatten() {
        let (Some(a), Some(b)) = (c["a"].as_str(), c["b"].as_str()) else { continue };
        let d = c["min_distance_mm"].as_f64().unwrap_or(f64::INFINITY);
        for (x, y) in [(a, b), (b, a)] {
            let e = prox.entry(x.to_string()).or_insert((f64::INFINITY, y.to_string()));
            if d < e.0 {
                *e = (d, y.to_string());
            }
        }
    }
    let mut soltas: Vec<(String, f64, String)> = Vec::new();
    for p in rel["parts"].as_array().into_iter().flatten() {
        if !p["visible"].as_bool().unwrap_or(true) {
            continue;
        }
        let Some(nome) = p["name"].as_str() else { continue };
        if bases_com_mate.contains(&base_nome(nome)) {
            continue;
        }
        match prox.get(nome) {
            Some((d, outro)) if *d > 2.0 => soltas.push((nome.to_string(), *d, outro.clone())),
            None => soltas.push((nome.to_string(), f64::INFINITY, "?".to_string())),
            _ => {}
        }
    }
    soltas.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (nome, gap, perto) in soltas.iter().take(6) {
        if gap.is_finite() {
            acoes.push(format!(
                "Peça solta '{}': {} mm até '{}'; aproxime ou declare \"mate\": {{\"ref\":\"{}\"}}",
                nome,
                (gap * 10.0).round() / 10.0,
                perto,
                perto
            ));
        } else {
            acoes.push(format!("Peça solta '{}': sem contato a menos de 12 mm de outra peça; aproxime ou declare \"mate\"", nome));
        }
    }
    // "floating" do relatório só interessa quando há peças soltas de verdade.
    let floating_rel = if soltas.is_empty() { json!([]) } else { floating };

    // Crítico / bloqueio
    let blocked = rel["blocked"].as_bool().unwrap_or(false);
    let critic_ok = rel["critic"]["ok"].as_bool().unwrap_or(true);
    if blocked {
        acoes.push("Corrija os erros do crítico (ou use \"critico\": {\"bloquear\": false} para forçar a exportação)".into());
    }
    // Alertas de voo/aero/sustentação
    let voo_alertas: Vec<Value> = rel["voo"]["alerts"].as_array().cloned().unwrap_or_default();
    for a in &voo_alertas {
        if let Some(s) = a.as_str() {
            acoes.push(format!("Ajuste de voo: {}", s.trim_start_matches("voo: ")));
        }
    }
    let fisica_alertas: Vec<String> = ["termica", "aerodinamica"].iter()
        .flat_map(|k| rel[*k]["alerts"].as_array().into_iter().flatten())
        .filter_map(|v| v.as_str().map(str::to_owned)).collect();
    acoes.extend(fisica_alertas.iter().cloned());
    if acoes.is_empty() {
        acoes.push("Nada bloqueando: geometria, encaixes e esforço ok. Pode exportar ou seguir iterando".into());
    }

    let views = arquivos_vistas(e);
    let resumo = if blocked {
        "EXPORTACAO BLOQUEADA"
    } else if !m_bad.is_empty()
        || !overlaps.is_empty()
        || !weak.is_empty()
        || !voo_alertas.is_empty()
        || !fisica_alertas.is_empty()
    {
        "ATENCAO"
    } else {
        "OK"
    };
    json!({
        "ok": true,
        "summary": resumo,
        "blocked": blocked,
        "critic_ok": critic_ok,
        "critic_errors": rel["critic"]["errors"],
        "fits_ok": m_ok,
        "fits_failed": m_bad,
        "overlaps": overlaps,
        "weak_points": weak,
        "thin_walls": thin,
        "floating": floating_rel,
        "stability": rel["stability"],
        "voo": rel["voo"],
        "engenharia": rel["engenharia"],
        "fabricacao": rel["fabricacao"],
        "suprimentos": rel["suprimentos"],
        "termica": rel["termica"],
        "aerodinamica": rel["aerodinamica"],
        "clearances": rel["clearances"].as_array().map(|a| a.iter().take(16).cloned().collect::<Vec<_>>()).unwrap_or_default(),
        "sections": rel["sections"],
        "views": views,
        "alerts": rel["alerts"],
        "next_actions": acoes,
    })
}

/// Versão em texto da situação (para o agente ler e para o CLI).
pub fn situacao_texto(sit: &Value) -> String {
    if !sit.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return format!("SITUAÇÃO: erro: {}\n", sit["erro"].as_str().unwrap_or("?"));
    }
    let mut t = String::new();
    t.push_str(&format!(
        "SITUAÇÃO: {} | crítico {} | {} sobreposições | {} encaixes ok, {} com problema | {} pontos fracos | {} peças soltas\n",
        sit["summary"].as_str().unwrap_or("?"),
        if sit["critic_ok"].as_bool().unwrap_or(true) { "ok" } else { "com erro" },
        sit["overlaps"].as_array().map(|a| a.len()).unwrap_or(0),
        sit["fits_ok"].as_array().map(|a| a.len()).unwrap_or(0),
        sit["fits_failed"].as_array().map(|a| a.len()).unwrap_or(0),
        sit["weak_points"].as_array().map(|a| a.len()).unwrap_or(0),
        sit["floating"].as_array().map(|a| a.len()).unwrap_or(0),
    ));
    for e in sit["critic_errors"].as_array().into_iter().flatten() {
        t.push_str(&format!("- crítico: {}\n", e.as_str().unwrap_or("")));
    }
    if let Some(a) = sit["fits_ok"].as_array().filter(|a| !a.is_empty()) {
        t.push_str("Encaixes ok: ");
        let lin: Vec<String> = a
            .iter()
            .map(|m| format!("{} x {} {} mm (pedido {} mm)", m["part"].as_str().unwrap_or("?"), m["ref"].as_str().unwrap_or("?"), m["min_distance_mm"], m["clearance_requested_mm"]))
            .collect();
        t.push_str(&lin.join("; "));
        t.push('\n');
    }
    for m in sit["fits_failed"].as_array().into_iter().flatten() {
        t.push_str(&format!(
            "- encaixe com problema: {} x {} -> {} (medido {} mm, pedido {} mm)\n",
            m["part"].as_str().unwrap_or("?"), m["ref"].as_str().unwrap_or("?"), m["status"].as_str().unwrap_or("?"), m["min_distance_mm"], m["clearance_requested_mm"]
        ));
    }
    if let Some(v) = sit["voo"].as_object() {
        if v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
            let m = &v["multirotor"];
            let mut linha = format!("Voo: {}", v["verdict"].as_str().unwrap_or("?"));
            if m["ok"].as_bool().unwrap_or(false) {
                linha.push_str(&format!(
                    " | empuxo/peso {} | hover {}%",
                    m["thrust_to_weight"], m["hover_throttle_pct"]
                ));
                if let Some(tt) = m["flight_time_min"].as_f64() {
                    linha.push_str(&format!(" | autonomia {:.1} min", tt));
                }
                if let Some(vm) = v["aerodynamics"]["v_max_level_kmh"].as_f64() {
                    linha.push_str(&format!(" | vel. max {:.0} km/h", vm));
                }
            }
            if let Some(st) = v["lift"]["stall_speed_kmh"].as_f64() {
                linha.push_str(&format!(" | perda (asa) {:.0} km/h", st));
            }
            t.push_str(&linha);
            t.push('\n');
        }
    }
    let acoes: Vec<&str> = sit["next_actions"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
    if !acoes.is_empty() {
        t.push_str("Próximos passos:\n");
        for a in &acoes {
            t.push_str(&format!("- {}\n", a));
        }
    }
    if let Some(v) = sit["views"].as_array() {
        if !v.is_empty() {
            t.push_str("Imagens: ");
            let lin: Vec<String> = v.iter().map(|i| format!("{} ({})", i["path"].as_str().unwrap_or("?"), i["label"].as_str().unwrap_or("?"))).collect();
            t.push_str(&lin.join("; "));
            t.push('\n');
        }
    }
    t
}

/// Resumo curto da situação para incluir em toda resposta de RPC/alteração.
fn situacao_resumo(rel: &Value) -> Value {
    if !rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return json!({"ok": false});
    }
    let falhos: Vec<Value> = rel["mates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| !m["ok"].as_bool().unwrap_or(true))
        .map(|m| json!({"part": m["part"], "ref": m["ref"], "status": m["status"], "min_distance_mm": m["min_distance_mm"]}))
        .collect();
    let fracos: Vec<Value> = rel["effort"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["safety_factor"].as_f64().map(|s| s < 3.0).unwrap_or(false) || !p["ok"].as_bool().unwrap_or(true))
        .map(|p| json!({"part": p["name"], "safety_factor": p["safety_factor"]}))
        .collect();
    json!({
        "ok": true,
        "resumo": if rel["blocked"].as_bool().unwrap_or(false) { "EXPORTACAO BLOQUEADA" }
            else if !falhos.is_empty() || !rel["collisions"].as_array().map(|a| a.is_empty()).unwrap_or(true) || !fracos.is_empty() { "ATENCAO" } else { "OK" },
        "bloqueado": rel["blocked"].as_bool().unwrap_or(false),
        "critico_ok": rel["critic"]["ok"].as_bool().unwrap_or(true),
        "erros_critico": rel["critic"]["errors"],
        "sobreposicoes": rel["collisions"],
        "encaixes_falhos": falhos,
        "pontos_fracos": fracos,
        "alertas": rel["alerts"],
    })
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
        if vistas_ok {
            if let Err(err) = gerar_explodida(e, &res.solids, 0.6) {
                alertas.push(format!("explodida: {err}"));
            }
        }
    }

    if !rel["engenharia"].is_null() {
        match crate::engenharia::salvar_campos(&e.out, &rel["engenharia"]) {
            Ok(p) => rel["campos_vtk"] = json!(p),
            Err(err) => alertas.push(format!("VTK: {err}")),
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
        "exploded": if e.out.join("explodida.png").exists() { Some(caminho_texto(&e.out.join("explodida.png"))) } else { None },
        "view_order": ["frente (esquerda cima)", "lado (direita cima)", "topo (esquerda baixo)", "isometrica (direita baixo)"],
    });
    if let Some(bom) = rel.get("bom") {
        if bom["compras"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            let p = e.out.join("bom.csv");
            let _ = std::fs::write(&p, crate::bom::csv(bom));
            rel["files"]["bom_csv"] = json!(caminho_texto(&p));
        }
    }
    if !rel["orcamento"].is_null() && rel["orcamento"].get("linhas").is_some() {
        let p=e.out.join("orcamento.csv");
        if std::fs::write(&p,crate::orcamento::csv(&rel["orcamento"])).is_ok() {rel["files"]["orcamento_csv"]=json!(caminho_texto(&p));}
    }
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
    if let Some(p) = rel["files"]["bom_csv"].as_str() {
        txt.push_str(&format!("Lista de compras (BOM, CSV): {p}\n"));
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
        "situacao": situacao_resumo(&e.relatorio),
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
            "reverter": "{\"cmd\":\"reverter\",\"id\":3} → volta a cena ao snapshot 3 (sem id: desfaz a última alteração)",
            "situacao": "{} → diálogo com a cena: encaixes ok/falhos, sobreposições com quanto mover, pontos fracos, paredes finas, peças soltas, bloqueios, próximos passos e caminhos das imagens",
            "vistas": "{} → (re)gera e lista as imagens: vistas.png, vista_*.png, explodida.png, cortes (name, label, path)",
            "explodida": "{\"cmd\":\"explodida\",\"fator\":0.6} → vista explodida em isométrica (explodida.png)",
            "catalogo": "{\"cmd\":\"catalogo\",\"q\":\"lipo\",\"categoria\":\"bateria\"} → peças prontas (baterias, motores, hélices, ESCs, câmeras, servos...) com dims, peso, specs e links de loja",
            "pacote": "{\"cmd\":\"pacote\",\"video\":true} → dossiê, arquivos de fabricação e vídeo da cena com projeto declarado",
            "bom": "{} → lista de compras (peças de catálogo com qtd, peso e links; peças a imprimir), fiação estimada (bitola AWG + comprimento) e alertas de tensão/corrente; grava bom.csv"
        },
        "notas": [
            "Toda alteração já reavalia, renderiza as vistas e devolve o relatório em report/text.",
            "Unidade: mm. X = largura, Y = profundidade, Z = altura.",
            "Catálogo: \"catalogo\": \"lipo_6s_1300\" (ou motor_..., helice_..., fc_..., servo_...) completa forma/tamanho/cor e usa o peso real do item; \"peso_g\": N sobrepõe o peso.",
            "BOM/fiação: report.bom (e RPC bom) agrupa peças de catálogo com links de loja, lista peças a imprimir e estima fios entre bateria/ESC/FC/motores/servos/VTX/antena (bitola AWG pela corrente, comprimento = distância x 1,35 + 40 mm); alerta tensão da bateria x células do motor, corrente do ESC x motores e descarga do pack; bom.csv na pasta de saída.",
            "Formas de encaixe: battery_tray {catalogo|size da bateria, folga, parede, thickness=piso, height}; dovetail {size:[larg,alt,comp], tipo:macho|femea, angle, folga, parede}; snap_clip {radius, parede, height, abertura, folga}.",
            "Cena \"voo\": {cd, area_m2, velocidades_kmh, asa:{envergadura_mm, corda_mm, cl_max}} → empuxo/peso, hover, autonomia, carga de disco, arrasto, velocidade terminal/máxima e sustentação; sai em report.voo e no diálogo situacao.",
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
            "Saída: modelo.stl, modelo.obj, modelo_blender.obj (m, Y-up), modelo.3mf (multi-corpo com metadados), vistas.png, explodida.png, corte_*.png, moldes_tubos.png; RPC: secao, cortes_tubos, historico, reverter, situacao, vistas, explodida.",
            "Fluxo de diálogo: chame situacao depois de cada alteração (ou leia resposta.situacao) para saber o que encaixa, o que sobrepõe e quanto mover, pontos fracos de esforço, paredes finas e peças soltas; use vistas/explodida para ver o resultado."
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
        "buscar_compras" => {
            match crate::suprimentos::buscar(req["consulta"].as_str().unwrap_or(""), req["local"].as_str().unwrap_or("")) {
                Ok(v) => json!({"ok":true,"resultado":v}), Err(err) => json!({"ok":false,"erro":err}),
            }
        }
        "corrigir" => {
            let mut raw = req["scene"].clone();
            match crate::engenharia::corrigir(&mut raw) {
                Ok(mudancas) => match scene::interpretar_cena(&raw.to_string()) {
                    Ok(cena) => match scene::avaliar(&cena) {
                        Ok(res) => {
                            let (rel,_) = report::montar(&cena,&res);
                            json!({"ok":true,"scene":raw,"mudancas":mudancas,"blocked":rel["blocked"],"engenharia":rel["engenharia"]["alerts"]})
                        }
                        Err(err) => json!({"ok":false,"erro":err}),
                    },
                    Err(err) => json!({"ok":false,"erro":err}),
                },
                Err(err) => json!({"ok":false,"erro":err}),
            }
        }
        "materiais" | "materiais_pe" => json!({"ok":true,"biblioteca":crate::materiais::biblioteca()}),
        "solar_calcular" => {
            match serde_json::from_value::<crate::solar::Solar>(req["dados"].clone()).map_err(|e|e.to_string()).and_then(|s|crate::solar::calcular(&s)) {
                Ok(v)=>v,Err(e)=>json!({"ok":false,"erro":e}),
            }
        }
        "orcamento_calcular" => {
            if e.stamp == 0 { processar(e); }
            let cfg=if req["dados"].is_null() {e.cena.orcamento.clone().map(Ok).unwrap_or_else(||Ok(crate::orcamento::Orcamento::default()))}
                else {serde_json::from_value::<crate::orcamento::Orcamento>(req["dados"].clone()).map_err(|x|x.to_string())};
            match cfg.and_then(|c|crate::orcamento::calcular(&c,e.relatorio["parts"].as_array().map(Vec::as_slice).unwrap_or(&[]),&e.relatorio["solar"])) {
                Ok(v)=>json!({"ok":true,"orcamento":v}),Err(x)=>json!({"ok":false,"erro":x}),
            }
        }
        "solar_modelo" => {
            let s=match serde_json::from_value::<crate::solar::Solar>(req["dados"].clone()) {Ok(s)=>s,Err(e)=>return json!({"ok":false,"erro":e.to_string()})};
            let partes=match crate::solar::paineis(&s) {Ok(p)=>p,Err(e)=>return json!({"ok":false,"erro":e})};
            let mut novas=Vec::new();
            for mut p in partes {
                let base=p["name"].as_str().unwrap_or("solar_modulo").to_string();let mut nome=base.clone();let mut n=2;
                while e.cena.parts.iter().any(|x|x.name==nome)||novas.iter().any(|x:&Part|x.name==nome) {nome=format!("{base}_{n}");n+=1;}
                p["name"]=json!(nome);
                match serde_json::from_value::<Part>(p) {Ok(x)=>novas.push(x),Err(x)=>return json!({"ok":false,"erro":x.to_string()})}
            }
            snapshot(e,"módulos solares");e.cena.solar=Some(s);e.cena.parts.extend(novas);processar(e);resposta(e)
        }
        "set_estudos" => {
            let d=&req["dados"];
            if !d.is_object() || d.as_object().unwrap().keys().any(|k|k!="solar"&&k!="orcamento") {return json!({"ok":false,"erro":"Estudo inválido."});}
            let mut solar=e.cena.solar.clone();let mut orcamento=e.cena.orcamento.clone();
            if let Some(v)=d.get("solar") {
                let s=match serde_json::from_value::<crate::solar::Solar>(v.clone()) {Ok(s)=>s,Err(x)=>return json!({"ok":false,"erro":x.to_string()})};
                if let Err(x)=crate::solar::calcular(&s){return json!({"ok":false,"erro":x});} solar=Some(s);
            }
            if let Some(v)=d.get("orcamento") {
                let o=match serde_json::from_value::<crate::orcamento::Orcamento>(v.clone()) {Ok(o)=>o,Err(x)=>return json!({"ok":false,"erro":x.to_string()})};
                if let Err(x)=crate::orcamento::calcular(&o,&[],&Value::Null){return json!({"ok":false,"erro":x});} orcamento=Some(o);
            }
            snapshot(e,"estudos");e.cena.solar=solar;e.cena.orcamento=orcamento;processar(e);resposta(e)
        }
        "pacote" => {
            if e.cena.projeto.is_none() { return json!({"ok":false,"erro":"Declare projeto na cena."}); }
            if let Err(err) = std::fs::create_dir_all(&e.out) { return json!({"ok":false,"erro":err.to_string()}); }
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
            let pasta = e.out.join(format!("pacote_{id}"));
            match crate::projeto::gerar(&e.cena, &pasta, req["video"].as_bool().unwrap_or(true)) {
                Ok(v) => v,
                Err(err) => json!({"ok":false,"erro":err}),
            }
        }
        "bom" | "lista_compras" | "bom_csv" | "fiacao" => {
            if e.stamp == 0 {
                processar(e);
            }
            let bom = e.relatorio.get("bom").cloned().unwrap_or(Value::Null);
            let txt = crate::bom::texto(&bom);
            json!({
                "ok": true,
                "text": txt,
                "bom": bom,
                "csv": e.relatorio["files"]["bom_csv"].clone(),
            })
        }
        "catalogo" | "catalog" | "pecas" => {
            let q = req.get("q").and_then(|v| v.as_str()).unwrap_or("");
            let cat = req.get("categoria").and_then(|v| v.as_str());
            let v = crate::catalogo::buscar_json(q, cat);
            let txt = crate::catalogo::texto(&v);
            json!({"ok": true, "text": txt, "catalogo": v})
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
        "situacao" | "status" | "dialogo" | "diagnostico" => {
            let sit = situacao_de(e);
            let txt = situacao_texto(&sit);
            json!({"ok": true, "stamp": e.stamp, "situacao": sit, "text": txt})
        }
        "vistas" | "views" => {
            let res = match avaliar(&e.cena) {
                Ok(r) => r,
                Err(msg) => return json!({"ok": false, "erro": msg}),
            };
            let _ = std::fs::create_dir_all(&e.out);
            if let Err(err) = render::renderizar(&res.solids, &e.out, e.largura, e.altura) {
                return json!({"ok": false, "erro": format!("render: {err}")});
            }
            let _ = gerar_explodida(e, &res.solids, 0.6);
            let imgs = arquivos_vistas(e);
            json!({
                "ok": true,
                "dir": caminho_texto(&e.out),
                "view_order": ["frente (esquerda cima)", "lado (direita cima)", "topo (esquerda baixo)", "isometrica (direita baixo)"],
                "images": imgs,
            })
        }
        "explodida" | "exploded" => {
            let res = match avaliar(&e.cena) {
                Ok(r) => r,
                Err(msg) => return json!({"ok": false, "erro": msg}),
            };
            let fator = req.get("fator").or_else(|| req.get("factor")).and_then(|v| v.as_f64()).unwrap_or(0.6);
            match gerar_explodida(e, &res.solids, fator) {
                Ok(p) => json!({"ok": true, "fator": fator, "png": caminho_texto(&p)}),
                Err(err) => json!({"ok": false, "erro": err}),
            }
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
        "/api/materiais" => {
            let resp=crate::materiais::biblioteca();
            responder(&mut stream,"200 OK","application/json; charset=utf-8",resp.to_string().as_bytes());
        }
        "/api/malhas" => {
            let resp=match estado.lock() {Ok(e)=>crate::viewer::malhas(&e.cena).unwrap_or_else(|x|json!({"ok":false,"erro":x})),Err(_)=>json!({"ok":false,"erro":"estado travado"})};
            responder(&mut stream,"200 OK","application/json; charset=utf-8",resp.to_string().as_bytes());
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
        "/vistas.png" | "/vista_frente.png" | "/vista_lado.png" | "/vista_topo.png" | "/vista_iso.png" | "/explodida.png" => {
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
