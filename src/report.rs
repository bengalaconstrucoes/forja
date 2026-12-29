// Relatório: resumo em JSON e em texto para a IA conferir o resultado.
use crate::critic;
use crate::geom::{self, Solid};
use crate::scene::{Scene, SceneResult};
use serde_json::{json, Value};

fn r2(v: f64) -> f64 {
    (v * 1e3).round() / 1e3
}

fn fmt(v: f64, casas: usize) -> String {
    let s = format!("{:.*}", casas, v);
    let s = if casas == 0 {
        s
    } else {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if s == "-0" || s == "-0.0" { "0".to_string() } else { s }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn bbox_json(min: [f64; 3], max: [f64; 3]) -> Value {
    json!({
        "min": [r2(min[0]), r2(min[1]), r2(min[2])],
        "max": [r2(max[0]), r2(max[1]), r2(max[2])],
    })
}

pub fn montar(cena: &Scene, res: &SceneResult) -> (Value, String) {
    let mut partes = Vec::new();
    let mut texto_partes = String::new();
    let mut alertas: Vec<String> = Vec::new();

    let mut total_min = [f64::INFINITY; 3];
    let mut total_max = [f64::NEG_INFINITY; 3];
    let mut total_vol = 0.0;
    let mut total_tris = 0usize;
    let mut total_mass_g = 0.0;
    let mut cg_num = [0.0f64; 3];
    let mut visiveis = 0usize;
    let mat_cena = cena
        .esforco
        .as_ref()
        .and_then(|e| e.material.as_deref())
        .unwrap_or("pla");
    let infill_cena = cena
        .esforco
        .as_ref()
        .and_then(|e| e.infill)
        .unwrap_or(1.0)
        .clamp(0.1, 1.0);
    let dens_fator_infill = if infill_cena >= 0.999 { 1.0 } else { 0.25 + 0.75 * infill_cena };

    let mut info: Vec<(usize, [f64; 3], [f64; 3])> = Vec::new();

    for s in &res.solids {
        let tris = geom::triangulos(std::slice::from_ref(s));
        let met = geom::metricas(&tris);
        let (min, max, vol, area, nt) = match &met {
            Some(m) => (m.min, m.max, m.volume, m.area, m.tris),
            None => ([0.0; 3], [0.0; 3], 0.0, 0.0, 0),
        };
        let tris_raw: Vec<[[f64; 3]; 3]> = tris.iter().map(|t| t.p).collect();
        let (_, cg_p) = critic::volume_e_cg(&tris_raw);
        let parte_def = cena.parts.iter().find(|p| {
            !p.name.is_empty()
                && (s.name == p.name
                    || s.name
                        .strip_prefix(&format!("{}_", p.name))
                        .map(|resto| !resto.is_empty() && resto.chars().all(|c| c.is_ascii_digit()))
                        .unwrap_or(false))
        });
        let mat_peca = parte_def.and_then(|p| p.material.as_deref()).unwrap_or(mat_cena);
        let dens = crate::materiais::densidade_g_cm3(mat_peca).unwrap_or(1.24)
            * dens_fator_infill;
        // Peso real: item de catálogo / peso_g explícito vence a densidade × volume.
        let peso_real = parte_def.and_then(crate::catalogo::peso_real);
        let cat_id = parte_def.and_then(crate::catalogo::id_catalogo);
        let massa_solar_pendente = s.name.starts_with("solar_modulo_") && peso_real.is_none();
        let mass_g = match peso_real {
            Some(w) => w,
            None if massa_solar_pendente => 0.0,
            None => (vol / 1000.0) * dens,
        };
        if massa_solar_pendente {
            alertas.push(format!("Massa de {} não informada; excluída do total.", s.name));
        }
        let tam = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let mut v = json!({
            "name": s.name,
            "shape": s.shape,
            "color": hex(s.color),
            "visible": s.visible,
            "material": mat_peca,
            "size": [r2(tam[0]), r2(tam[1]), r2(tam[2])],
            "bbox": bbox_json(min, max),
            "volume_mm3": r2(vol),
            "volume_cm3": r2(vol / 1000.0),
            "mass_g": r2(mass_g),
            "mass_source": if massa_solar_pendente { "pendente" } else if peso_real.is_some() { "catalogo/peso" } else { "densidade" },
            "catalogo": cat_id,
            "cg_mm": [r2(cg_p[0]), r2(cg_p[1]), r2(cg_p[2])],
            "area_mm2": r2(area),
            "triangles": nt,
        });
        if let Some(m) = &met {
            v["center"] = json!([r2((m.min[0]+m.max[0])/2.0), r2((m.min[1]+m.max[1])/2.0), r2((m.min[2]+m.max[2])/2.0)]);
        }
        partes.push(v);

        if s.visible {
            visiveis += 1;
            if let Some(m) = &met {
                for k in 0..3 {
                    total_min[k] = total_min[k].min(m.min[k]);
                    total_max[k] = total_max[k].max(m.max[k]);
                }
                total_vol += m.volume;
                total_tris += m.tris;
                total_mass_g += mass_g;
                for k in 0..3 {
                    cg_num[k] += mass_g * cg_p[k];
                }
                info.push((partes.len() - 1, m.min, m.max));
            }
            if met.is_none() || vol < 1e-6 {
                alertas.push(format!(
                    "peça '{}' está vazia (volume ~0); confira as booleanas",
                    s.name
                ));
            }
            texto_partes.push_str(&format!(
                "- {:<14} {:<11} x {:<7} y {:<7} z {:<7} mm | vol {} cm³ | {} g ({}) | {} tri{}\n",
                s.name,
                s.shape,
                fmt(tam[0], 2),
                fmt(tam[1], 2),
                fmt(tam[2], 2),
                fmt(vol / 1000.0, 2),
                fmt(mass_g, 1),
                mat_peca,
                nt,
                if s.visible { "" } else { " | oculta" }
            ));
        }
    }

    // Colisões entre peças visíveis (sobreposição real de volume).
    let mut colisoes = Vec::new();
    let mut texto_col = String::from("nenhuma");
    let mut linhas_col = Vec::new();
    for i in 0..info.len() {
        for j in (i + 1)..info.len() {
            let (ia, mina, maxa) = &info[i];
            let (ib, minb, maxb) = &info[j];
            let sobre = (0..3).all(|k| mina[k] <= maxb[k] - 1e-6 && minb[k] <= maxa[k] - 1e-6);
            if !sobre {
                continue;
            }
            let a: &Solid = &res.solids[*ia];
            let b: &Solid = &res.solids[*ib];
            // Malhas densas (subdivide/shell geram milhares de faces) estouram a pilha
            // da BSP do csgrs; nelas a colisão usa teste direto triângulo a triângulo.
            let densa = a.csg.polygons.len() + b.csg.polygons.len() > 400;
            let (colide, vol) = if densa {
                (geom::malhas_colidem(&a.csg, &b.csg), 0.0)
            } else {
                let inter = a.csg.clone().intersection(&b.csg);
                let vol = geom::volume_csg(&inter);
                (vol > 1e-3, vol)
            };
            if colide {
                let vol_json = if vol > 0.0 { json!(r2(vol)) } else { Value::Null };
                colisoes.push(json!({
                    "a": a.name, "b": b.name, "volume_mm3": vol_json,
                }));
                if vol > 0.0 {
                    linhas_col.push(format!("'{}' x '{}' sobrepõem {} mm³", a.name, b.name, fmt(vol, 1)));
                    alertas.push(format!(
                        "colisão: '{}' e '{}' se sobrepõem ({} mm³). Use union ou afaste as peças.",
                        a.name, b.name, fmt(vol, 1)
                    ));
                } else {
                    linhas_col.push(format!("'{}' x '{}' se sobrepõem", a.name, b.name));
                    alertas.push(format!(
                        "colisão: '{}' e '{}' se sobrepõem. Use union ou afaste as peças.",
                        a.name, b.name
                    ));
                }
            }
        }
    }
    if !linhas_col.is_empty() {
        texto_col = linhas_col.join("; ");
    }

    // ---- crítico (manifold, auto-interseção, espessura mínima) ----
    let mut cfg = critic::CriticaCfg::default();
    if let Some(c) = &cena.critico {
        if let Some(a) = c.ativo {
            if !a {
                cfg.manifold = false;
                cfg.auto_intersecao = false;
                cfg.espessura = false;
                cfg.bloquear = false;
            }
        }
        if let Some(m) = c.manifold {
            cfg.manifold = m;
        }
        if let Some(a) = c.auto_intersecao {
            cfg.auto_intersecao = a;
        }
        if let Some(e) = c.espessura_min {
            cfg.espessura_min = e;
        }
        if let Some(b) = c.bloquear {
            cfg.bloquear = b;
        }
    }
    let critica = critic::analisar(&res.solids, &cfg);
    let nome_cena = if cena.title.is_empty() { "cena" } else { &cena.title };
    let mut extra_txt = critic::relatorio_texto(&critica, nome_cena, &cfg);
    if critica.bloqueou {
        extra_txt.push_str("Arquivos de exportação (STL/OBJ/3MF) NÃO foram gerados.\n");
    }
    for e in &critica.erros {
        alertas.push(format!("crítico: {e}"));
    }

    // ---- triângulos por peça visível (para clearances, mates e frames) ----
    let tris_por_peca: Vec<Vec<[[f64; 3]; 3]>> = res
        .solids
        .iter()
        .map(|s| if s.visible { geom::tris_do_csg(&s.csg) } else { Vec::new() })
        .collect();

    // Clearances: distância mínima entre peças com caixas a menos de 12 mm.
    let mut clearances: Vec<serde_json::Value> = Vec::new();
    for i in 0..info.len() {
        for j in (i + 1)..info.len() {
            let (ia, mina, maxa) = &info[i];
            let (ib, minb, maxb) = &info[j];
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
            if gap2 > 144.0 {
                continue;
            }
            let d = critic::dist_min(&tris_por_peca[*ia], &tris_por_peca[*ib]);
            let d = if d.is_finite() { d } else { 0.0 };
            clearances.push(json!({
                "a": res.solids[*ia].name,
                "b": res.solids[*ib].name,
                "min_distance_mm": r2(d),
            }));
        }
    }
    clearances.sort_by(|a, b| {
        let da = a["min_distance_mm"].as_f64().unwrap_or(0.0);
        let db = b["min_distance_mm"].as_f64().unwrap_or(0.0);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    if !clearances.is_empty() {
        extra_txt.push_str("Clearances (< 12 mm):\n");
        for c in clearances.iter().take(24) {
            extra_txt.push_str(&format!(
                "- {} x {}: {} mm\n",
                c["a"].as_str().unwrap_or("?"),
                c["b"].as_str().unwrap_or("?"),
                fmt(c["min_distance_mm"].as_f64().unwrap_or(0.0), 2)
            ));
        }
    }

    // Mates (encaixes declarados): {"ref":"casco","folga":0.2}
    let colide_par = |a: &str, b: &str| -> bool {
        colisoes.iter().any(|c| {
            let ca = c["a"].as_str().unwrap_or("");
            let cb = c["b"].as_str().unwrap_or("");
            (ca == a && cb == b) || (ca == b && cb == a)
        })
    };
    let mut mates: Vec<serde_json::Value> = Vec::new();
    let mut texto_mates = String::new();
    for (pi, p) in cena.parts.iter().enumerate() {
        let Some(m) = &p.mate else { continue };
        let nome = if p.name.trim().is_empty() {
            format!("peca_{}", pi + 1)
        } else {
            p.name.trim().to_string()
        };
        let Some(ia) = res.solids.iter().position(|s| s.visible && s.name == nome) else {
            continue;
        };
        let refs: Vec<usize> = res
            .solids
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                // mesma família: "helice" ou "helice_2", "helice_3"... (não "helice_b"!)
                s.visible
                    && (s.name == m.alvo
                        || s
                            .name
                            .strip_prefix(&format!("{}_", m.alvo))
                            .map(|resto| !resto.is_empty() && resto.chars().all(|c| c.is_ascii_digit()))
                            .unwrap_or(false))
            })
            .map(|(k, _)| k)
            .collect();
        if refs.is_empty() {
            texto_mates.push_str(&format!("- {} -> {}: ref não existe\n", nome, m.alvo));
            mates.push(json!({"part": nome, "ref": m.alvo, "ok": false, "status": "ref inexistente"}));
            continue;
        }
        let mut dmin = f64::INFINITY;
        let mut colide = false;
        for ib in refs {
            let d = critic::dist_min(&tris_por_peca[ia], &tris_por_peca[ib]);
            if d < dmin {
                dmin = d;
            }
            if colide_par(&res.solids[ia].name, &res.solids[ib].name) {
                colide = true;
            }
        }
        let dmin = if dmin.is_finite() { dmin } else { 0.0 };
        let folga = m.folga.unwrap_or(0.2);
        let ok = !colide && dmin + 1e-6 >= folga;
        let status = if colide {
            "colide"
        } else if ok {
            "ok"
        } else {
            "folga insuficiente"
        };
        mates.push(json!({
            "part": nome, "ref": m.alvo, "clearance_requested_mm": folga,
            "min_distance_mm": r2(dmin), "ok": ok, "status": status,
        }));
        texto_mates.push_str(&format!(
            "- {} x {}: folga pedida {} mm, medida {} mm -> {}{}\n",
            nome, m.alvo, fmt(folga, 2), fmt(dmin, 2), status, if ok { "" } else { " (ATENÇÃO)" }
        ));
        if !ok {
            alertas.push(format!("mate: '{}' x '{}' -> {}", nome, m.alvo, status));
        }
    }
    if !texto_mates.is_empty() {
        extra_txt.push_str("Mates (encaixes):\n");
        extra_txt.push_str(&texto_mates);
    }

    // Frames de montagem declarados nas peças
    let mut frames: Vec<serde_json::Value> = Vec::new();
    for p in &cena.parts {
        if let Some(f) = &p.frame {
            frames.push(json!({
                "part": p.name,
                "origin": f.origem,
                "axis": f.eixo,
            }));
        }
    }

    // Plano de cortes de tubos (esquadria/sela/comprimento) + BOM agrupado por perfil/material.
    let plano_tubos = crate::tubos::plano(cena);
    let mut bom_map: std::collections::BTreeMap<String, (usize, f64, String)> = std::collections::BTreeMap::new();
    if let Some(arr) = plano_tubos.json["tubes"].as_array() {
        for t in arr {
            let perfil = t["profile"].as_str().unwrap_or("tubo").to_string();
            let mat_p = t["material"].as_str().unwrap_or(mat_cena).to_string();
            let len_mm = t["length_axis_mm"].as_f64().unwrap_or(0.0);
            let key = format!("{perfil} ({mat_p})");
            let entry = bom_map.entry(key).or_insert((0, 0.0, mat_p));
            entry.0 += 1;
            entry.1 += len_mm;
        }
    }
    let bom_tubes: Vec<serde_json::Value> = bom_map
        .iter()
        .map(|(perfil, (qtd, len_mm, mat))| {
            json!({
                "profile": perfil,
                "material": mat,
                "count": qtd,
                "total_length_mm": r2(*len_mm),
                "total_length_m": r2(*len_mm / 1000.0),
            })
        })
        .collect();
    if !bom_tubes.is_empty() {
        extra_txt.push_str("BOM de tubos (cortes):\n");
        for (perfil, (qtd, len_mm, _)) in &bom_map {
            extra_txt.push_str(&format!(
                "- {perfil}: {qtd} corte(s) | {} m ({} mm)\n",
                fmt(len_mm / 1000.0, 2),
                fmt(*len_mm, 0)
            ));
        }
    }
    let pipe_txt = crate::tubos::texto(&plano_tubos);
    if !pipe_txt.is_empty() {
        extra_txt.push_str(&pipe_txt);
    }

    let (dfm_json, dfm_txt) = critic::dfm_impressao(&res.solids);
    extra_txt.push_str(&dfm_txt);

    // Conectividade: detecta peças soltas/flutuando (> 1.5 mm do conjunto principal).
    let (conn_json, conn_txt, conn_alertas) = critic::conectividade(&res.solids, &tris_por_peca, &info, &colisoes, 1.5);
    extra_txt.push_str(&conn_txt);
    alertas.extend(conn_alertas);

    // Esforço / flexão (estimativa preliminar)
    let mut esforco_rel: Option<serde_json::Value> = None;
    if let Some(es) = &cena.esforco {
        if !es.carga_n.is_finite() || es.carga_n <= 0.0 {
            alertas.push("esforco.carga_n precisa ser > 0".into());
        } else {
            let eixo = match es.eixo.as_deref() {
                None => None,
                Some(t) => match t.trim().to_lowercase().as_str() {
                    "x" => Some(0usize),
                    "y" => Some(1usize),
                    "z" => Some(2usize),
                    outro => {
                        alertas.push(format!("esforco.eixo inválido '{outro}' (use x, y ou z)"));
                        None
                    }
                },
            };
            match critic::esforco(
                &res.solids,
                es.carga_n,
                es.material.as_deref().unwrap_or("pla"),
                eixo,
                es.engaste.unwrap_or(false),
                es.infill,
            ) {
                Ok(e) => {
                    extra_txt.push_str(&critic::esforco_texto(&e));
                    for p in &e.partes {
                        if !p.ok {
                            alertas.push(format!(
                                "esforço: '{}' passa do limite do material ({:.1} MPa)",
                                p.name, p.tensao_mpa
                            ));
                        }
                    }
                    esforco_rel = Some(critic::esforco_json(&e));
                }
                Err(err) => alertas.push(format!("esforço: {err}")),
            }
        }
    }

    let cg_total = if total_mass_g > 1e-9 {
        [cg_num[0] / total_mass_g, cg_num[1] / total_mass_g, cg_num[2] / total_mass_g]
    } else {
        [0.0; 3]
    };
    let stability = if visiveis > 0 {
        let cx = 0.5 * (total_min[0] + total_max[0]);
        let cy = 0.5 * (total_min[1] + total_max[1]);
        let sx = (total_max[0] - total_min[0]).max(1e-6);
        let sy = (total_max[1] - total_min[1]).max(1e-6);
        let dx = cg_total[0] - cx;
        let dy = cg_total[1] - cy;
        let mx_left = cg_total[0] - total_min[0];
        let mx_right = total_max[0] - cg_total[0];
        let my_front = cg_total[1] - total_min[1];
        let my_back = total_max[1] - cg_total[1];
        let ecc_x_pct = (dx.abs() / (0.5 * sx)) * 100.0;
        let ecc_y_pct = (dy.abs() / (0.5 * sy)) * 100.0;
        json!({
            "cg_offset_from_center_mm": [r2(dx), r2(dy)],
            "eccentricity_pct": [r2(ecc_x_pct), r2(ecc_y_pct)],
            "margin_to_bbox_mm": {
                "left": r2(mx_left), "right": r2(mx_right),
                "front": r2(my_front), "back": r2(my_back)
            },
            "balanced": ecc_x_pct < 15.0 && ecc_y_pct < 15.0
        })
    } else {
        Value::Null
    };

    let tamanho_fisica = if visiveis > 0 {
        [total_max[0]-total_min[0], total_max[1]-total_min[1], total_max[2]-total_min[2]]
    } else { [0.0; 3] };
    let (termica_json, aero_json, fisica_txt, fisica_alertas) =
        crate::fisica::analisar(cena, total_mass_g, tamanho_fisica);
    extra_txt.push_str(&fisica_txt);
    alertas.extend(fisica_alertas);

    // Testes de voo / aerodinâmica / sustentação (motores, hélices e bateria do catálogo).
    let (voo_json, voo_txt, voo_alertas) =
        crate::voo::analisar(cena, res, total_mass_g, total_min, total_max);
    extra_txt.push_str(&voo_txt);
    alertas.extend(voo_alertas);

    let total = if visiveis == 0 {
        json!({"visible_parts": 0})
    } else {
        let tam = [
            total_max[0] - total_min[0],
            total_max[1] - total_min[1],
            total_max[2] - total_min[2],
        ];
        json!({
            "visible_parts": visiveis,
            "size": [r2(tam[0]), r2(tam[1]), r2(tam[2])],
            "bbox": bbox_json(total_min, total_max),
            "volume_mm3": r2(total_vol),
            "volume_cm3": r2(total_vol / 1000.0),
            "mass_g": r2(total_mass_g),
            "mass_kg": r2(total_mass_g / 1000.0),
            "cg_mm": [r2(cg_total[0]), r2(cg_total[1]), r2(cg_total[2])],
            "triangles": total_tris,
        })
    };
    if visiveis == 0 {
        alertas.push("nenhuma peça visível".into());
    }

    let engenharia = cena.engenharia.as_ref().map(|cfg| {
        let mut r = crate::engenharia::analisar(cfg, &partes, res, &colisoes);
        crate::engenharia::validar_parametros(cfg, cena.params.as_ref(), &mut r);
        r
    }).unwrap_or(Value::Null);
    if let Some(a) = engenharia["alerts"].as_array() {
        for v in a { if let Some(s) = v.as_str() { alertas.push(s.to_string()); } }
    }
    let fabricacao = crate::fabricacao::resumo(&partes);
    let suprimentos = cena.suprimentos.as_ref().map(|s| {
        let mut r = crate::suprimentos::comparar(s);
        if let Some(p) = &cena.projeto { r["orcamento"] = crate::suprimentos::orcamento(&p.compras, &r); }
        r
    }).unwrap_or(Value::Null);
    let solar = cena.solar.as_ref().map(|s| crate::solar::calcular(s).unwrap_or_else(|e| json!({"ok":false,"erro":e}))).unwrap_or(Value::Null);
    let orcamento = cena.orcamento.as_ref().map(|o| crate::orcamento::calcular(o, &partes, &solar)
        .unwrap_or_else(|e| json!({"ok":false,"erro":e}))).unwrap_or(Value::Null);
    let mut rel = json!({
        "ok": true,
        "title": cena.title,
        "unit": "mm",
        "parts": partes,
        "total": total,
        "collisions": colisoes,
        "alerts": alertas,
        "critic": critic::relatorio_json(&critica, &cfg, nome_cena),
        "blocked": critica.bloqueou || engenharia["bloquear"] == true,
        "clearances": clearances,
        "mates": mates,
        "frames": frames,
        "bom_tubes": bom_tubes,
        "pipe_cuts": plano_tubos.json,
        "stability": stability,
        "dfm_3d": dfm_json,
        "connectivity": conn_json,
        "effort": esforco_rel,
        "voo": voo_json,
        "termica": termica_json,
        "aerodinamica": aero_json,
        "engenharia": engenharia,
        "fabricacao": fabricacao,
        "suprimentos": suprimentos,
        "solar": solar,
        "orcamento": orcamento,
    });
    let bom = crate::bom::montar(&rel);
    rel["bom"] = bom.clone();

    let mut txt = String::new();
    txt.push_str(&format!(
        "Cena: {}\nUnidade: mm (X = largura, Y = profundidade, Z = altura)\n",
        if cena.title.is_empty() { "(sem título)" } else { &cena.title }
    ));
    txt.push_str(&format!("Peças ({}):\n{}", res.solids.len(), texto_partes));
    if visiveis > 0 {
        let t = &total;
        txt.push_str(&format!(
            "Tamanho total: {} x {} x {} mm | volume {} cm³ | massa {} g ({} kg) | CG [{}, {}, {}] mm | {} triângulos\n",
            fmt(t["size"][0].as_f64().unwrap_or(0.0), 2),
            fmt(t["size"][1].as_f64().unwrap_or(0.0), 2),
            fmt(t["size"][2].as_f64().unwrap_or(0.0), 2),
            fmt(total_vol / 1000.0, 2),
            fmt(total_mass_g, 1),
            fmt(total_mass_g / 1000.0, 3),
            fmt(cg_total[0], 1),
            fmt(cg_total[1], 1),
            fmt(cg_total[2], 1),
            total_tris
        ));
    }
    txt.push_str(&extra_txt);
    if !rel["engenharia"].is_null() {
        txt.push_str("Engenharia: ");
        txt.push_str(if rel["engenharia"]["ok"] == true { "critérios declarados atendidos\n" } else { "revisão necessária\n" });
    }
    let bom_txt = crate::bom::texto(&bom);
    if !bom_txt.is_empty() {
        txt.push_str(&bom_txt);
    }
    txt.push_str(&format!("Colisões: {}\n", texto_col));
    if alertas.is_empty() {
        txt.push_str("Alertas: nenhum\n");
    } else {
        txt.push_str("Alertas:\n");
        for a in &alertas {
            txt.push_str(&format!("- {}\n", a));
        }
    }
    if res.ops > 0 {
        txt.push_str(&format!("Operações booleanas aplicadas: {}\n", res.ops));
    }
    (rel, txt)
}
