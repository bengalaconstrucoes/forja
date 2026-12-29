// Lista de compras (BOM) e fiação estimada.
// Entra com o relatório já montado (partes visíveis, centro, massa) e o catálogo:
// - compras: peças de catálogo agrupadas (qtd, peso, specs, links de loja);
// - imprimir: peças próprias (sem catálogo);
// - fios: ligações prováveis entre componentes elétricos (bitola AWG + comprimento);
// - alertas: tensão bateria x motor, corrente do ESC e descarga do pack.
use crate::catalogo;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn centro(p: &Value) -> Option<[f64; 3]> {
    let c = p.get("center")?;
    Some([c[0].as_f64()?, c[1].as_f64()?, c[2].as_f64()?])
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Comprimento de fio: distância entre centros x 1.35 (rota) + 40 mm de folga, arredondado a 10 mm.
fn comprimento_fio(a: [f64; 3], b: [f64; 3]) -> f64 {
    (((dist(a, b) * 1.35 + 40.0) / 10.0).ceil() * 10.0).max(10.0)
}

/// Bitola AWG para corrente contínua de pico em chicote curto (mm² ~ 5 A/mm²).
fn awg(corrente_a: f64) -> &'static str {
    if corrente_a <= 3.0 {
        "24 AWG"
    } else if corrente_a <= 6.0 {
        "22 AWG"
    } else if corrente_a <= 10.0 {
        "20 AWG"
    } else if corrente_a <= 18.0 {
        "18 AWG"
    } else if corrente_a <= 30.0 {
        "16 AWG"
    } else if corrente_a <= 45.0 {
        "14 AWG"
    } else if corrente_a <= 65.0 {
        "12 AWG"
    } else {
        "10 AWG"
    }
}

/// Células aceitas: "6S", "2-4S" ou número (bateria).
fn celulas_spec(sp: &Value) -> Option<(f64, f64)> {
    if let Some(n) = sp.get("celulas").and_then(|v| v.as_f64()) {
        return Some((n, n));
    }
    let s = sp.get("celulas").and_then(|v| v.as_str())?;
    let nums: Vec<f64> = s
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    match (nums.first(), nums.last()) {
        (Some(a), Some(b)) => Some((*a, *b)),
        _ => None,
    }
}

struct Comp {
    parte: String,
    id: String,
    cat: String,
    centro: [f64; 3],
    sp: Value,
}

pub fn montar(rel: &Value) -> Value {
    let mut compras: BTreeMap<String, usize> = BTreeMap::new();
    let mut imprimir: Vec<Value> = Vec::new();
    let mut comps: Vec<Comp> = Vec::new();

    for p in rel["parts"].as_array().into_iter().flatten() {
        if !p["visible"].as_bool().unwrap_or(true) {
            continue;
        }
        let nome = p["name"].as_str().unwrap_or("?").to_string();
        let mass = p["mass_g"].as_f64().unwrap_or(0.0);
        match p["catalogo"].as_str() {
            Some(id) if !id.is_empty() => {
                *compras.entry(id.to_string()).or_insert(0) += 1;
                if let Ok(it) = catalogo::lookup(id) {
                    let sp: Value = serde_json::from_str(it.specs).unwrap_or(Value::Null);
                    if let Some(c) = centro(p) {
                        comps.push(Comp {
                            parte: nome.clone(),
                            id: it.id.to_string(),
                            cat: it.categoria.to_string(),
                            centro: c,
                            sp,
                        });
                    }
                }
            }
            _ => {
                if mass > 0.0 || p["volume_cm3"].as_f64().unwrap_or(0.0) > 0.0 {
                    imprimir.push(json!({
                        "parte": nome,
                        "material": p["material"],
                        "volume_cm3": p["volume_cm3"],
                        "mass_g": r1(mass),
                    }));
                }
            }
        }
    }

    let mut compras_json: Vec<Value> = Vec::new();
    let mut total_comprar_g = 0.0;
    for (id, qtd) in &compras {
        let Ok(it) = catalogo::lookup(id) else { continue };
        let ij = catalogo::item_json(it);
        let peso_t = it.peso_g * *qtd as f64;
        total_comprar_g += peso_t;
        compras_json.push(json!({
            "id": it.id,
            "nome": it.nome,
            "categoria": it.categoria,
            "qtd": qtd,
            "peso_unit_g": it.peso_g,
            "peso_total_g": r1(peso_t),
            "specs": ij["specs"],
            "lojas": ij["lojas"],
        }));
    }
    let total_imprimir_g: f64 = imprimir
        .iter()
        .filter_map(|p| p["mass_g"].as_f64())
        .sum();

    // ---------- fiação estimada ----------
    let mut alertas: Vec<String> = Vec::new();
    let mut fios: Vec<Value> = Vec::new();
    let por_cat = |c: &str| -> Vec<&Comp> { comps.iter().filter(|x| x.cat == c).collect() };
    let bats = por_cat("bateria");
    let escs = por_cat("esc");
    let fcs = por_cat("controladora");
    let motors = por_cat("motor");
    let servos = por_cat("servo");
    let rxs = por_cat("receptor");
    let vtxs = por_cat("vtx");
    let cams = por_cat("camera");
    let ants = por_cat("antena");
    let gpss = por_cat("gps");

    let mut ligar = |de: &Comp, para: &Comp, bitola: &str, motivo: &str, corrente: Option<f64>| {
        fios.push(json!({
            "de": de.parte,
            "para": para.parte,
            "bitola": bitola,
            "comprimento_mm": comprimento_fio(de.centro, para.centro),
            "corrente_a": corrente.map(r1),
            "motivo": motivo,
        }));
    };

    let soma_motores: f64 = motors
        .iter()
        .filter_map(|m| m.sp["corrente_max_a"].as_f64())
        .sum();
    let max_motor: f64 = motors
        .iter()
        .filter_map(|m| m.sp["corrente_max_a"].as_f64())
        .fold(0.0, f64::max);

    for m in &motors {
        let i = m.sp["corrente_max_a"].as_f64().unwrap_or(20.0);
        if let Some(e) = escs.first() {
            ligar(m, e, awg(i), "motor -> ESC (3 fases)", Some(i));
        } else if let Some(f) = fcs.first() {
            let placa = if f.id == "aio_whoop" { "placa AIO" } else { "controladora" };
            ligar(m, f, awg(i), &format!("motor -> {placa} (3 fases)"), Some(i));
        } else {
            alertas.push(format!(
                "motor '{}' sem ESC nem controladora no BOM",
                m.parte
            ));
        }
    }

    let corr_bat = if soma_motores > 0.0 {
        soma_motores
    } else {
        escs.iter()
            .filter_map(|e| e.sp["corrente_a"].as_f64())
            .sum()
    };
    for b in &bats {
        if !escs.is_empty() {
            for esc in &escs {
                let i = esc.sp["corrente_a"].as_f64().unwrap_or(corr_bat);
                let cap = if esc.id == "esc_4in1_45a" { i * 4.0 } else { i };
                ligar(b, esc, awg(corr_bat.min(cap).max(i)), "bateria -> ESC (VBAT)", Some(corr_bat.min(cap).max(i)));
            }
        } else if let Some(f) = fcs.first() {
            let placa = if f.id == "aio_whoop" { "placa AIO" } else { "controladora" };
            ligar(b, f, awg(corr_bat), &format!("bateria -> {placa} (VBAT)"), Some(corr_bat));
        } else if !motors.is_empty() {
            alertas.push(format!("bateria '{}' sem ESC nem controladora no BOM", b.parte));
        }
    }
    if bats.is_empty() && (!motors.is_empty() || !escs.is_empty()) {
        alertas.push("sem bateria no BOM: adicione uma peça com \"catalogo\": \"lipo_...\"".into());
    }

    if let Some(f) = fcs.first() {
        for e in &escs {
            ligar(f, e, "26 AWG", "sinal ESC -> FC (PWM/DShot)", None);
        }
        for r in &rxs {
            ligar(f, r, "26 AWG", "sinal receptor -> FC (UART)", None);
        }
        for g in &gpss {
            ligar(f, g, "26 AWG", "sinal GPS -> FC (UART)", None);
        }
        for v in &vtxs {
            ligar(f, v, "26 AWG", "VTX -> FC (vídeo/controle)", None);
        }
    }
    for s in &servos {
        if let Some(r) = rxs.first() {
            ligar(s, r, "22 AWG", "servo -> receptor (sinal/5V/GND)", Some(1.0));
        } else if let Some(f) = fcs.first() {
            ligar(s, f, "22 AWG", "servo -> FC (sinal/5V/GND)", Some(1.0));
        }
    }
    for c in &cams {
        if let Some(v) = vtxs.first() {
            ligar(c, v, "26 AWG", "câmera -> VTX (vídeo/5V/GND)", None);
        } else if let Some(f) = fcs.first() {
            ligar(c, f, "26 AWG", "câmera -> FC (vídeo/5V/GND)", None);
        }
    }
    for v in &vtxs {
        if let Some(a) = ants.first() {
            ligar(v, a, "coaxial", "VTX -> antena (pigtail u.FL/SMA)", None);
        }
    }

    // ---------- alertas de compatibilidade elétrica ----------
    let mut cel_bat: Option<f64> = None;
    for b in &bats {
        if let Some(c) = b.sp["celulas"].as_f64() {
            cel_bat = Some(c);
            break;
        }
    }
    for m in &motors {
        if let (Some(cb), Some((mn, mx))) = (cel_bat, celulas_spec(&m.sp)) {
            if cb > mx + 0.01 {
                alertas.push(format!(
                    "bateria {}S acima do limite do motor '{}' (máx {}S)",
                    cb, m.parte, mx
                ));
            } else if cb < mn - 0.01 {
                alertas.push(format!(
                    "bateria {}S abaixo do mínimo do motor '{}' (mín {}S)",
                    cb, m.parte, mn
                ));
            }
        }
    }
    for b in &bats {
        if let (Some(mah), Some(c)) = (
            b.sp["capacidade_mah"].as_f64(),
            b.sp["descarga_c"].as_f64(),
        ) {
            let max = mah / 1000.0 * c;
            if corr_bat > max {
                alertas.push(format!(
                    "bateria '{}': corrente máxima dos motores ({:.1} A) passa da descarga do pack ({:.0} A)",
                    b.parte, corr_bat, max
                ));
            }
        }
    }
    if !escs.is_empty() {
        let esc4 = escs.len() == 1 && escs[0].id == "esc_4in1_45a";
        let cap_motor: f64 = escs
            .iter()
            .filter_map(|e| e.sp["corrente_a"].as_f64())
            .fold(f64::INFINITY, f64::min);
        let cap_total: f64 = escs
            .iter()
            .map(|e| {
                let i = e.sp["corrente_a"].as_f64().unwrap_or(0.0);
                if e.id == "esc_4in1_45a" {
                    i * 4.0
                } else {
                    i
                }
            })
            .sum();
        if !esc4 && escs.len() < motors.len() {
            alertas.push(format!(
                "{} motor(es) e {} ESC(s): use um ESC por motor ou o esc_4in1_45a",
                motors.len(),
                escs.len()
            ));
        }
        if max_motor > cap_motor {
            alertas.push(format!(
                "ESC com {} A por motor abaixo do motor ({:.0} A)",
                cap_motor, max_motor
            ));
        } else if soma_motores > cap_total {
            alertas.push(format!(
                "ESC com {} A no total abaixo da soma dos motores ({:.0} A)",
                cap_total, soma_motores
            ));
        }
    }
    alertas.sort();
    alertas.dedup();

    let total_fio_mm: f64 = fios
        .iter()
        .filter_map(|f| f["comprimento_mm"].as_f64())
        .sum();

    json!({
        "ok": true,
        "compras": compras_json,
        "imprimir": imprimir,
        "fios": fios,
        "total_fio_mm": r1(total_fio_mm),
        "total_comprar_g": r1(total_comprar_g),
        "total_imprimir_g": r1(total_imprimir_g),
        "massa_total_g": rel["total"]["mass_g"],
        "cg_mm": rel["total"]["cg_mm"],
        "alertas": alertas,
    })
}

fn specs_txt(sp: &Value) -> String {
    let Some(o) = sp.as_object() else {
        return String::new();
    };
    o.iter()
        .map(|(k, v)| match v {
            Value::String(s) => format!("{k} {s}"),
            _ => format!("{k} {v}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn texto(bom: &Value) -> String {
    let compras = bom["compras"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    let imprimir = bom["imprimir"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    let fios = bom["fios"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    if compras.is_empty() && imprimir.is_empty() && fios.is_empty() {
        return String::new();
    }
    let mut t = String::new();
    let n_itens: usize = compras
        .iter()
        .filter_map(|c| c["qtd"].as_u64())
        .map(|q| q as usize)
        .sum();
    t.push_str(&format!(
        "Lista de compras (BOM) — comprar: {} peça(s) em {} item(ns), {} g:\n",
        n_itens,
        compras.len(),
        bom["total_comprar_g"]
    ));
    for c in compras {
        t.push_str(&format!(
            "- {}x {:<18} {} | {} g cada / {} g\n",
            c["qtd"],
            c["id"].as_str().unwrap_or("?"),
            c["nome"].as_str().unwrap_or("?"),
            c["peso_unit_g"],
            c["peso_total_g"]
        ));
        let s = specs_txt(&c["specs"]);
        if !s.is_empty() {
            t.push_str(&format!("    {s}\n"));
        }
        for l in c["lojas"].as_array().into_iter().flatten() {
            t.push_str(&format!(
                "    {}: {}\n",
                l["loja"].as_str().unwrap_or("?"),
                l["url"].as_str().unwrap_or("?")
            ));
        }
    }
    if !imprimir.is_empty() {
        t.push_str(&format!(
            "Peças a imprimir/fabricar: {} peça(s), {} g:\n",
            imprimir.len(),
            bom["total_imprimir_g"]
        ));
        for p in imprimir {
            t.push_str(&format!(
                "- {} | {} | {} cm³ | {} g\n",
                p["parte"].as_str().unwrap_or("?"),
                p["material"].as_str().unwrap_or("?"),
                p["volume_cm3"],
                p["mass_g"]
            ));
        }
    }
    if !fios.is_empty() {
        t.push_str(&format!(
            "Fiação estimada: {} ligação(ões), {} mm de fio no total:\n",
            fios.len(),
            bom["total_fio_mm"]
        ));
        for f in fios {
            let corr = match f["corrente_a"].as_f64() {
                Some(c) => format!(", ~{} A", c),
                None => String::new(),
            };
            t.push_str(&format!(
                "- {} -> {}: {} | {} mm{} ({})\n",
                f["de"].as_str().unwrap_or("?"),
                f["para"].as_str().unwrap_or("?"),
                f["bitola"].as_str().unwrap_or("?"),
                f["comprimento_mm"],
                corr,
                f["motivo"].as_str().unwrap_or("")
            ));
        }
        t.push_str("  (bitola = corrente de pico em chicote curto; comprimento = rota 1,35x + 40 mm)\n");
    }
    let al = bom["alertas"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    if !al.is_empty() {
        t.push_str("Alertas de montagem (BOM):\n");
        for a in al {
            t.push_str(&format!("- {}\n", a.as_str().unwrap_or("?")));
        }
    }
    if !compras.is_empty() || !imprimir.is_empty() {
        t.push_str(&format!(
            "Massa total: {} g | CG [{}, {}, {}] mm | comprar {} g + imprimir {} g\n",
            bom["massa_total_g"],
            bom["cg_mm"][0],
            bom["cg_mm"][1],
            bom["cg_mm"][2],
            bom["total_comprar_g"],
            bom["total_imprimir_g"]
        ));
    }
    t
}

fn csv_campo(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// CSV (separado por vírgula, BOM UTF-8) com compras e peças a imprimir.
pub fn csv(bom: &Value) -> String {
    let mut out = String::from("\u{feff}tipo,qtd,id,nome,massa_total_g,loja_mercado_livre,loja_aliexpress\n");
    for c in bom["compras"].as_array().into_iter().flatten() {
        let mut ml = String::new();
        let mut ae = String::new();
        for l in c["lojas"].as_array().into_iter().flatten() {
            let u = l["url"].as_str().unwrap_or("").to_string();
            match l["loja"].as_str().unwrap_or("") {
                "Mercado Livre" => ml = u,
                "AliExpress" => ae = u,
                _ => {}
            }
        }
        out.push_str(&format!(
            "comprar,{},{},{},{},{},{}\n",
            c["qtd"],
            csv_campo(c["id"].as_str().unwrap_or("")),
            csv_campo(c["nome"].as_str().unwrap_or("")),
            c["peso_total_g"],
            csv_campo(&ml),
            csv_campo(&ae)
        ));
    }
    for p in bom["imprimir"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "imprimir,1,,{},{},,\n",
            csv_campo(p["parte"].as_str().unwrap_or("")),
            p["mass_g"]
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parte(nome: &str, id: &str, centro: [f64; 3]) -> Value {
        let it = catalogo::lookup(id).unwrap();
        json!({
            "name": nome, "visible": true, "catalogo": it.id,
            "mass_g": it.peso_g, "mass_source": "catalogo/peso",
            "center": centro, "volume_cm3": 1.0, "material": "pla",
        })
    }

    #[test]
    fn bom_drone_basico() {
        let rel = json!({
            "total": {"mass_g": 400.0, "cg_mm": [1.0, 2.0, 3.0]},
            "parts": [
                parte("bateria", "lipo_6s_1300", [0.0, 0.0, 20.0]),
                parte("esc", "esc_4in1_45a", [0.0, 0.0, 5.0]),
                parte("fc", "fc_f7_30x30", [0.0, 20.0, 5.0]),
                parte("rx", "rx_elrs_24", [0.0, 40.0, 5.0]),
                parte("motor_1", "motor_2207_1750kv", [30.0, 30.0, 10.0]),
                parte("motor_2", "motor_2207_1750kv", [-30.0, 30.0, 10.0]),
                parte("motor_3", "motor_2207_1750kv", [30.0, -30.0, 10.0]),
                parte("motor_4", "motor_2207_1750kv", [-30.0, -30.0, 10.0]),
                parte("vtx", "vtx_5g8_800mw", [0.0, 50.0, 15.0]),
                parte("antena", "antena_lollipop", [0.0, 60.0, 40.0]),
                json!({"name": "casco", "visible": true, "catalogo": null, "mass_g": 120.0,
                       "volume_cm3": 40.0, "material": "petg", "center": [0.0, 0.0, 30.0]}),
            ]
        });
        let b = montar(&rel);
        let compras = b["compras"].as_array().unwrap();
        assert!(compras.iter().any(|c| c["id"] == "motor_2207_1750kv" && c["qtd"] == 4));
        assert_eq!(b["imprimir"].as_array().unwrap().len(), 1);
        let fios = b["fios"].as_array().unwrap();
        // 4 motores -> esc, bateria -> esc, fc -> esc, fc -> rx, fc -> vtx, vtx -> antena
        assert!(fios.len() >= 9, "fios={fios:?}");
        assert!(fios.iter().any(|f| f["de"] == "motor_1" && f["para"] == "esc" && f["bitola"] == "16 AWG"));
        assert!(fios.iter().any(|f| f["de"] == "bateria" && f["corrente_a"].as_f64().unwrap() > 100.0));
        assert!(fios.iter().any(|f| f["de"] == "vtx" && f["bitola"] == "coaxial"));
        // 6S com motor 2207 (6S) e bateria 1300 95C (> 112 A): sem alertas
        assert!(b["alertas"].as_array().unwrap().is_empty(), "alertas={}", b["alertas"]);
        let csv = csv(&b);
        assert!(csv.contains("comprar,4,motor_2207_1750kv"));
        assert!(csv.contains("mercadolivre"));
    }

    #[test]
    fn alertas_tensao_e_corrente() {
        let rel = json!({
            "total": {"mass_g": 300.0, "cg_mm": [0.0, 0.0, 0.0]},
            "parts": [
                parte("bateria", "lipo_6s_1300", [0.0, 0.0, 0.0]),
                parte("motor", "motor_2216_880kv", [50.0, 0.0, 0.0]),
                parte("motor_2", "motor_2216_880kv", [-50.0, 0.0, 0.0]),
                parte("esc", "esc_40a", [0.0, 50.0, 0.0]),
            ]
        });
        let b = montar(&rel);
        let al = b["alertas"].as_array().unwrap();
        let txt = al.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | ");
        assert!(txt.contains("acima do limite do motor"), "{txt}");
        assert!(txt.contains("um ESC por motor"), "{txt}");
        let t = texto(&b);
        assert!(t.contains("Lista de compras (BOM)"));
        assert!(t.contains("Alertas de montagem (BOM)"));
    }
}
