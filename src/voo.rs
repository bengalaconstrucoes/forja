// Testes de voo: empuxo/peso (multirotor), tempo de voo, carga de disco, arrasto,
// velocidade de terminal, velocidade máxima e sustentação de asa (planeio/asa fixa).
// Entra com peças do catálogo (motores, hélices, bateria) + massa total do relatório.
use crate::catalogo;
use crate::scene::{Scene, SceneResult};
use serde_json::{json, Value};
use std::collections::HashMap;

const RHO: f64 = 1.225; // kg/m³ ao nível do mar
const G: f64 = 9.81;

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

#[derive(Default)]
struct Contagem {
    itens: HashMap<String, usize>, // id do catálogo -> nº de peças (sólidos visíveis)
}

fn contar_catalogo(cena: &Scene, res: &SceneResult) -> Contagem {
    let mut c = Contagem::default();
    for s in res.solids.iter().filter(|s| s.visible) {
        let parte = cena.parts.iter().find(|p| {
            if p.name.is_empty() {
                return false;
            }
            s.name == p.name
                || s.name
                    .strip_prefix(&format!("{}_", p.name))
                    .map(|r| !r.is_empty() && r.chars().all(|ch| ch.is_ascii_digit()))
                    .unwrap_or(false)
        });
        if let Some(p) = parte {
            if let Some(id) = catalogo::id_catalogo(p) {
                *c.itens.entry(id).or_insert(0) += 1;
            }
        }
    }
    c
}

struct MotorInfo {
    n: usize,
    empuxo_total_g: f64,
    corrente_max_total_a: f64,
    kv: Option<f64>,
    polegadas_ref: Option<f64>,
    passo_ref_in: Option<f64>,
    ids: Vec<(String, usize)>,
}

fn resumir_motores(cnt: &Contagem) -> MotorInfo {
    let mut mi = MotorInfo {
        n: 0,
        empuxo_total_g: 0.0,
        corrente_max_total_a: 0.0,
        kv: None,
        polegadas_ref: None,
        passo_ref_in: None,
        ids: Vec::new(),
    };
    for (id, n) in &cnt.itens {
        let Ok(it) = catalogo::lookup(id) else { continue };
        if it.categoria != "motor" {
            continue;
        }
        let sp: Value = serde_json::from_str(it.specs).unwrap_or(Value::Null);
        if let Some(t) = num(&sp, "empuxo_ref_g") {
            mi.empuxo_total_g += t * (*n as f64);
        }
        if let Some(im) = num(&sp, "corrente_max_a") {
            mi.corrente_max_total_a += im * (*n as f64);
        }
        if mi.kv.is_none() {
            mi.kv = num(&sp, "kv");
            mi.polegadas_ref = num(&sp, "polegadas_ref");
            mi.passo_ref_in = num(&sp, "passo_ref_in");
        }
        mi.n += *n;
        mi.ids.push((id.clone(), *n));
    }
    mi
}

/// Prop/hélice declarada no catálogo (primeiro id encontrado) e bateria principal.
fn info_helice(cnt: &Contagem) -> Option<(&'static str, f64, f64)> {
    for (id, _) in &cnt.itens {
        let Ok(it) = catalogo::lookup(id) else { continue };
        if it.categoria == "helice" {
            let sp: Value = serde_json::from_str(it.specs).unwrap_or(Value::Null);
            if let (Some(pol), Some(pas)) = (num(&sp, "polegadas"), num(&sp, "passo_in")) {
                return Some((it.id, pol, pas));
            }
        }
    }
    None
}

struct BateriaInfo {
    id: String,
    n: usize,
    celulas: Option<f64>,
    tensao_v: Option<f64>,
    mah: Option<f64>,
    descarga_c: Option<f64>,
}

fn info_bateria(cnt: &Contagem) -> Option<BateriaInfo> {
    let mut melhor: Option<BateriaInfo> = None;
    for (id, n) in &cnt.itens {
        let Ok(it) = catalogo::lookup(id) else { continue };
        if it.categoria != "bateria" {
            continue;
        }
        let sp: Value = serde_json::from_str(it.specs).unwrap_or(Value::Null);
        let b = BateriaInfo {
            id: it.id.to_string(),
            n: *n,
            celulas: num(&sp, "celulas"),
            tensao_v: num(&sp, "tensao_v"),
            mah: num(&sp, "capacidade_mah"),
            descarga_c: num(&sp, "descarga_c"),
        };
        if melhor.as_ref().map(|m| b.n > m.n).unwrap_or(true) {
            melhor = Some(b);
        }
    }
    melhor
}

/// Resultado de multirotor a partir dos números já extraídos (testável sem cena).
fn multirotor(
    mass_kg: f64,
    empuxo_total_g: f64,
    corrente_max_total_a: f64,
    tensao_v: Option<f64>,
    mah: Option<f64>,
    descarga_c: Option<f64>,
    diam_helice_m: Option<f64>,
    kv: Option<f64>,
    passo_in: Option<f64>,
    n_motores: usize,
) -> Value {
    let w = mass_kg * G;
    let tmax = empuxo_total_g / 1000.0 * G;
    if tmax <= 1e-9 || n_motores == 0 {
        return json!({
            "ok": false,
            "motors": n_motores,
            "thrust_max_g": r2(empuxo_total_g),
            "thrust_max_n": r2(tmax),
            "alerta": "sem motores do catálogo (empuxo desconhecido); use peças com \"catalogo\": \"motor_...\"",
        });
    }
    let tw = tmax / w.max(1e-9);
    let hover_frac = (w / tmax).clamp(0.0, 1.0);
    let hover_throttle_pct = hover_frac.sqrt() * 100.0;
    // Potência: P ∝ empuxo^1.5 (aproximação de hélice); corrente no hover a partir de P_max = V·I_max.
    let mut corrente_hover_a: Option<f64> = None;
    let mut tempo_voo_min: Option<f64> = None;
    if let Some(v) = tensao_v.filter(|v| *v > 1.0) {
        let p_max = v * corrente_max_total_a;
        let p_hover = p_max * hover_frac.powf(1.5);
        let i_h = p_hover / v;
        corrente_hover_a = Some(i_h);
        if let Some(m) = mah.filter(|m| *m > 0.0) {
            if i_h > 1e-6 {
                // usa 80% da capacidade (margem de descarga segura)
                tempo_voo_min = Some(0.8 * (m / 1000.0) / i_h * 60.0);
            }
        }
    }
    let area_disco = diam_helice_m.map(|d| {
        let r = d / 2.0;
        n_motores as f64 * std::f64::consts::PI * r * r
    });
    let carga_disco = area_disco.map(|a| w / a.max(1e-9));
    let pitch_speed_kmh = match (kv, tensao_v, passo_in) {
        (Some(k), Some(v), Some(p)) => Some(p * 0.0254 * k * v * 60.0 / 1000.0),
        _ => None,
    };
    let corrente_bateria_max_a = match (mah, descarga_c) {
        (Some(m), Some(c)) => Some(m / 1000.0 * c),
        _ => None,
    };
    json!({
        "ok": true,
        "motors": n_motores,
        "thrust_max_g": r2(empuxo_total_g),
        "thrust_max_n": r2(tmax),
        "thrust_to_weight": r2(tw),
        "hover_throttle_pct": r2(hover_throttle_pct),
        "hover_current_a": corrente_hover_a.map(r2),
        "battery_peak_current_a": corrente_bateria_max_a.map(r2),
        "flight_time_min": tempo_voo_min.map(r2),
        "disk_area_m2": area_disco.map(r2),
        "disk_loading_n_m2": carga_disco.map(r2),
        "pitch_speed_kmh": pitch_speed_kmh.map(r2),
    })
}

/// Arrasto/terminal e velocidade máxima nivelada (T = arrasto).
fn aerodinamica(mass_kg: f64, cd: f64, area_m2: f64, empuxo_max_n: Option<f64>, pitch_speed_kmh: Option<f64>, vel_kmh: &[f64]) -> Value {
    let w = mass_kg * G;
    let k = 0.5 * RHO * cd * area_m2; // F = k·v²
    let v_term = if k > 1e-12 { (w / k).sqrt() } else { 0.0 };
    let arrasto: Vec<Value> = vel_kmh
        .iter()
        .map(|vk| {
            let v = vk / 3.6;
            let f = k * v * v;
            json!({"v_kmh": vk, "drag_n": r2(f), "power_w": r2(f * v)})
        })
        .collect();
    let mut v_max_kmh: Option<f64> = None;
    let mut limitado_por_pitch = false;
    if let Some(t) = empuxo_max_n.filter(|t| *t > 0.0 && k > 1e-12) {
        let mut vm = (t / k).sqrt() * 3.6;
        if let Some(ps) = pitch_speed_kmh.filter(|p| *p > 0.0) {
            if vm > ps {
                vm = ps;
                limitado_por_pitch = true;
            }
        }
        v_max_kmh = Some(vm);
    }
    json!({
        "cd": r2(cd),
        "area_m2": r2(area_m2),
        "v_terminal_kmh": r2(v_term * 3.6),
        "drag_table": arrasto,
        "v_max_level_kmh": v_max_kmh.map(r2),
        "v_max_capped_by_pitch": limitado_por_pitch,
    })
}

/// Sustentação de asa: área S, CL máx; a cada velocidade dá CL necessário e se sustenta.
fn sustentacao(mass_kg: f64, envergadura_m: f64, corda_m: f64, cl_max: f64, vel_kmh: &[f64]) -> Value {
    let w = mass_kg * G;
    let s = (envergadura_m * corda_m).max(1e-9);
    let ar = envergadura_m / corda_m.max(1e-9);
    let v_stall = (2.0 * w / (RHO * s * cl_max)).sqrt(); // m/s
    let pontos: Vec<Value> = vel_kmh
        .iter()
        .map(|vk| {
            let v = vk / 3.6;
            let q = 0.5 * RHO * v * v * s;
            let lift_max = q * cl_max;
            let cl_req = w / q.max(1e-9);
            json!({
                "v_kmh": vk,
                "lift_max_n": r2(lift_max),
                "g_max": r2(lift_max / w.max(1e-9)),
                "cl_necessary": r2(cl_req),
                "supports_weight": cl_req <= cl_max,
            })
        })
        .collect();
    json!({
        "wing_area_m2": r2(s),
        "aspect_ratio": r2(ar),
        "cl_max": r2(cl_max),
        "stall_speed_kmh": r2(v_stall * 3.6),
        "speeds": pontos,
    })
}

pub fn analisar(
    cena: &Scene,
    res: &SceneResult,
    mass_g: f64,
    bbox_min: [f64; 3],
    bbox_max: [f64; 3],
) -> (Value, String, Vec<String>) {
    if mass_g <= 1e-9 {
        return (Value::Null, String::new(), Vec::new());
    }
    let mass_kg = mass_g / 1000.0;
    let w = mass_kg * G;
    let cfg = cena.voo.clone().unwrap_or_default();
    let mut alertas: Vec<String> = Vec::new();
    let mut txt = String::new();

    let cnt = contar_catalogo(cena, res);
    let mot = resumir_motores(&cnt);
    let hel = info_helice(&cnt);
    let bat = info_bateria(&cnt);
    if cena.voo.is_none() && mot.n == 0 {
        return (Value::Null, String::new(), Vec::new());
    }

    let tensao_motor = mot.ids.iter().find_map(|(id, _)| {
        let it = catalogo::lookup(id).ok()?;
        let sp: Value = serde_json::from_str(it.specs).unwrap_or(Value::Null);
        num(&sp, "celulas_voo").map(|c| c * 3.7)
    });
    let tensao_v = bat.as_ref().and_then(|b| b.tensao_v).or(tensao_motor);

    // Prop/hélice: usa a do catálogo se houver; senão a de referência do motor.
    let (pol_in, passo_in) = match &hel {
        Some((_, pol, pas)) => (Some(*pol), Some(*pas)),
        None => (mot.polegadas_ref, mot.passo_ref_in),
    };
    let diam_m = pol_in.map(|p| p * 0.0254);

    let multi = multirotor(
        mass_kg,
        mot.empuxo_total_g,
        mot.corrente_max_total_a,
        tensao_v,
        bat.as_ref().and_then(|b| b.mah),
        bat.as_ref().and_then(|b| b.descarga_c),
        diam_m,
        mot.kv,
        passo_in,
        mot.n,
    );
    let tmax_n = multi.get("thrust_max_n").and_then(|v| v.as_f64());
    let pitch_speed = multi.get("pitch_speed_kmh").and_then(|v| v.as_f64());

    let vel_kmh: Vec<f64> = cfg
        .velocidades_kmh
        .clone()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![20.0, 30.0, 40.0, 50.0, 60.0, 80.0]);

    // Área frontal: informada ou estimativa grosseira 30% da face X·Z da caixa envolvente.
    let dx = (bbox_max[0] - bbox_min[0]).max(0.0);
    let _dy = (bbox_max[1] - bbox_min[1]).max(0.0);
    let dz = (bbox_max[2] - bbox_min[2]).max(0.0);
    let (area_m2, origem_area) = match cfg.area_m2.filter(|a| *a > 0.0) {
        Some(a) => (a, "voo.area_m2"),
        None => (0.30 * (dx * dz) / 1e6, "estimada (0.30 × X × Z da caixa envolvente)"),
    };
    let cd = cfg.cd.filter(|c| *c > 0.0).unwrap_or(1.0);
    let aero = aerodinamica(mass_kg, cd, area_m2, tmax_n, pitch_speed, &vel_kmh);
    let vmax = aero.get("v_max_level_kmh").and_then(|v| v.as_f64());

    // Asa: usa voo.asa (envergadura/corda) ou, se não houver, nada.
    let asa_json = cfg.asa.as_ref().map(|a| {
        let env = a.envergadura_mm / 1000.0;
        let cor = a.corda_mm / 1000.0;
        let cl_max = a.cl_max.filter(|c| *c > 0.0).unwrap_or(1.2);
        sustentacao(mass_kg, env, cor, cl_max, &vel_kmh)
    });

    // ---- alertas ----
    if multi.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let tw = multi["thrust_to_weight"].as_f64().unwrap_or(0.0);
        if tw < 1.1 {
            alertas.push(format!("voo: empuxo/peso {tw:.2} — o conjunto NÃO levanta (precisa > 1, ideal > 2)"));
        } else if tw < 2.0 {
            alertas.push(format!("voo: empuxo/peso baixo ({tw:.2}); pouco controle/manobra (ideal > 2)"));
        }
        if let Some(th) = multi["hover_throttle_pct"].as_f64() {
            if th > 70.0 {
                alertas.push(format!("voo: hover em {th:.0}% do acelerador (mercado: 30–55%); sobra pouca potência"));
            }
        }
        if let Some(t) = multi["flight_time_min"].as_f64() {
            if t < 4.0 {
                alertas.push(format!("voo: autonomia estimada baixa ({t:.1} min; use bateria maior/menos peso)"));
            }
        }
        if let Some(dl) = multi["disk_loading_n_m2"].as_f64() {
            if dl > 350.0 {
                alertas.push(format!("voo: carga de disco alta ({dl:.0} N/m²; quad típico 100–300)"));
            }
        }
        if let (Some(req), Some(cap)) = (
            multi["hover_current_a"].as_f64(),
            multi["battery_peak_current_a"].as_f64(),
        ) {
            if req > cap {
                alertas.push(format!("voo: bateria não entrega a corrente (hover {req:.1} A > limite {cap:.0} A)"));
            }
        }
        if mot.n > 0 && !mot.ids.is_empty() && bat.is_none() {
            alertas.push("voo: motores no catálogo sem bateria do catálogo; tempo de voo não calculado".into());
        }
    } else if mot.n == 0 && bat.is_none() {
        // sem partes elétricas: não é erro, só não há análise de multirotor
    }

    if let Some(asa) = &asa_json {
        let stall = asa["stall_speed_kmh"].as_f64().unwrap_or(0.0);
        if let Some(vm) = vmax {
            if vm < stall + 5.0 {
                alertas.push(format!(
                    "voo: velocidade máxima estimada ({vm:.0} km/h) perto/abaixo da perda ({stall:.0} km/h)"
                ));
            }
        }
        let p = &asa["speeds"];
        let maior_vel = vel_kmh.last().copied().unwrap_or(0.0);
        let sustenta_na_maior = p
            .as_array()
            .and_then(|a| a.last())
            .and_then(|x| x["supports_weight"].as_bool())
            .unwrap_or(false);
        if !sustenta_na_maior {
            alertas.push(format!(
                "voo: a asa não sustenta o peso em {maior_vel:.0} km/h (verifique área/velocidade)"
            ));
        }
    }

    // ---- texto e json ----
    let verdict = if !alertas.is_empty() {
        "ATENCAO"
    } else if multi.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) || asa_json.is_some() {
        "OK"
    } else {
        "SEM DADOS DE VOO"
    };
    txt.push_str(&format!(
        "Voo / aerodinâmica (massa {:.1} g, peso {:.2} N) [{}]:\n",
        mass_g, w, verdict
    ));
    if multi.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        txt.push_str(&format!(
            "- Multirotor: {} motor(es) | empuxo máx {} g ({} N) | empuxo/peso {:.2} | hover ~{}% | corrente hover {} A\n",
            multi["motors"],
            multi["thrust_max_g"],
            multi["thrust_max_n"],
            multi["thrust_to_weight"].as_f64().unwrap_or(0.0),
            multi["hover_throttle_pct"].as_f64().unwrap_or(0.0),
            multi["hover_current_a"],
        ));
        if let Some(t) = multi["flight_time_min"].as_f64() {
            let b = bat.as_ref().unwrap();
            txt.push_str(&format!(
                "- Autonomia estimada: {:.1} min (bateria {} — {} mAh {}S, 80% da carga)\n",
                t, b.id, b.mah.unwrap_or(0.0), b.celulas.unwrap_or(0.0)
            ));
        }
        if let Some(dl) = multi["disk_loading_n_m2"].as_f64() {
            txt.push_str(&format!(
                "- Carga de disco: {:.0} N/m² (área {:.3} m²) | velocidade de passo {} km/h\n",
                dl,
                multi["disk_area_m2"].as_f64().unwrap_or(0.0),
                multi["pitch_speed_kmh"],
            ));
        }
    } else if multi.get("alerta").is_some() {
        txt.push_str(&format!("- Multirotor: {}\n", multi["alerta"].as_str().unwrap_or("")));
    }
    txt.push_str(&format!(
        "- Aerodinâmica: Cd {:.2}, área frontal {} m² ({}) | velocidade terminal {} km/h | velocidade máx nivelada {} km/h{}\n",
        cd,
        aero["area_m2"],
        origem_area,
        aero["v_terminal_kmh"],
        aero["v_max_level_kmh"],
        if aero["v_max_capped_by_pitch"].as_bool().unwrap_or(false) { " (limitada pelo passo da hélice)" } else { "" },
    ));
    for d in aero["drag_table"].as_array().into_iter().flatten() {
        txt.push_str(&format!(
            "    {:>4} km/h: arrasto {} N | potência {} W\n",
            d["v_kmh"], d["drag_n"], d["power_w"]
        ));
    }
    if let Some(asa) = &asa_json {
        txt.push_str(&format!(
            "- Asa: área {:.3} m² | alongamento {} | CL máx {:.2} | perda (stall) {:.0} km/h\n",
            asa["wing_area_m2"].as_f64().unwrap_or(0.0),
            asa["aspect_ratio"].as_f64().unwrap_or(0.0),
            asa["cl_max"].as_f64().unwrap_or(0.0),
            asa["stall_speed_kmh"].as_f64().unwrap_or(0.0),
        ));
        for p in asa["speeds"].as_array().into_iter().flatten() {
            txt.push_str(&format!(
                "    {:>4} km/h: sustentação máx {} N ({:.2} g) | CL necessário {} | {}\n",
                p["v_kmh"],
                p["lift_max_n"],
                p["g_max"].as_f64().unwrap_or(0.0),
                p["cl_necessary"],
                if p["supports_weight"].as_bool().unwrap_or(false) { "sustenta" } else { "NÃO sustenta" }
            ));
        }
    }
    for a in &alertas {
        txt.push_str(&format!("- ALERTA: {}\n", a));
    }

    let json_out = json!({
        "ok": true,
        "mass_kg": r2(mass_kg),
        "weight_n": r2(w),
        "verdict": verdict,
        "multirotor": multi,
        "aerodynamics": aero,
        "lift": asa_json,
        "props": {
            "prop_in": pol_in,
            "pitch_in": passo_in,
            "prop_id": hel.as_ref().map(|h| h.0),
            "motor_ids": mot.ids.iter().map(|(id, n)| json!({"id": id, "qty": n})).collect::<Vec<_>>(),
            "battery_id": bat.as_ref().map(|b| b.id.clone()),
        },
        "alerts": alertas,
    });
    (json_out, txt, alertas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multirotor_basico() {
        // 0.6 kg, 4 motores de 1300 g -> 5.2 kg de empuxo -> T/W 8.67
        let m = multirotor(0.6, 5200.0, 112.0, Some(22.2), Some(1300.0), Some(95.0), Some(0.127), Some(1750.0), Some(4.3), 4);
        assert!(m["ok"].as_bool().unwrap());
        let tw = m["thrust_to_weight"].as_f64().unwrap();
        assert!((tw - 8.67).abs() < 0.05, "tw={tw}");
        let hover = m["hover_throttle_pct"].as_f64().unwrap();
        assert!((hover - (0.6 / 5.2f64).sqrt() * 100.0).abs() < 0.1);
        assert!(m["flight_time_min"].as_f64().unwrap() > 5.0);
        assert!(m["pitch_speed_kmh"].as_f64().unwrap() > 200.0);
    }

    #[test]
    fn alerta_nao_levanta() {
        let m = multirotor(2.0, 1000.0, 40.0, Some(14.8), Some(1300.0), Some(95.0), Some(0.127), Some(1750.0), Some(4.3), 4);
        let tw = m["thrust_to_weight"].as_f64().unwrap();
        assert!((tw - 0.5).abs() < 0.02);
    }

    #[test]
    fn arrasto_e_terminal() {
        // 0.5 kg, Cd 1, área 0.01 m²: k = 0.5*1.225*1*0.01 = 0.006125; v_term = sqrt(4.905/0.006125)=28.3 m/s=101.9 km/h
        let a = aerodinamica(0.5, 1.0, 0.01, None, None, &[36.0]);
        assert!((a["v_terminal_kmh"].as_f64().unwrap() - 101.87).abs() < 0.3, "{a}");
        assert!((a["drag_table"][0]["drag_n"].as_f64().unwrap() - 0.006125 * 100.0).abs() < 0.01);
    }

    #[test]
    fn sustentacao_asa() {
        // 1 kg, S = 0.2 m², CLmax 1.2: v_stall = sqrt(2*9.81/(1.225*0.2*1.2)) = 8.17 m/s = 29.4 km/h
        let s = sustentacao(1.0, 1.0, 0.2, 1.2, &[20.0, 40.0, 60.0]);
        let stall = s["stall_speed_kmh"].as_f64().unwrap();
        assert!((stall - 29.4).abs() < 0.5, "stall={stall}");
        assert!(!s["speeds"][0]["supports_weight"].as_bool().unwrap());
        assert!(s["speeds"][1]["supports_weight"].as_bool().unwrap());
        assert!(s["speeds"][2]["g_max"].as_f64().unwrap() > 1.0);
    }
}
