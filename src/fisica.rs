//! Estimativas preliminares de transferência de calor e carga de vento.
//! Modelos concentrados, sem CFD ou elementos finitos.
use crate::scene::{CenaAeroSpec, TermicaSpec};
use serde_json::{json, Value};

fn positivo(x: f64) -> bool { x.is_finite() && x > 0.0 }

fn termica(s: &TermicaSpec, massa_g: f64) -> Value {
    let massa = s.massa_g.unwrap_or(massa_g) / 1000.0;
    let area = s.area_mm2 / 1_000_000.0;
    let espessura = s.espessura_mm.unwrap_or(0.0) / 1000.0;
    let k = s.condutividade_w_mk.unwrap_or(0.0);
    if !positivo(area) || !positivo(s.h_w_m2k) || !positivo(massa)
        || !positivo(s.calor_especifico_j_kgk) || !s.potencia_w.is_finite()
        || s.potencia_w < 0.0 || !s.ambiente_c.is_finite() || s.ambiente_c < -273.15
        || !espessura.is_finite() || espessura < 0.0 || (espessura > 0.0 && !positivo(k)) {
        return json!({"ok":false,"alerts":["térmica: parâmetros inválidos; verifique área, massa, h, calor específico e condução"]});
    }
    let r_conv = 1.0 / (s.h_w_m2k * area);
    let r_cond = if espessura > 0.0 { espessura / (k * area) } else { 0.0 };
    let r = r_conv + r_cond;
    let tau = r * massa * s.calor_especifico_j_kgk;
    let equilibrio = s.ambiente_c + s.potencia_w * r;
    let inicial = s.inicial_c.unwrap_or(s.ambiente_c);
    if !inicial.is_finite() || inicial < -273.15 || s.tempo_s.is_some_and(|t| !t.is_finite() || t < 0.0)
        || s.limite_c.is_some_and(|t| !t.is_finite() || t < -273.15)
        || !positivo(tau) || !equilibrio.is_finite() {
        return json!({"ok":false,"alerts":["térmica: temperatura, tempo ou propriedades inválidos"]});
    }
    let transiente = s.tempo_s.map(|t| equilibrio + (inicial - equilibrio) * (-t / tau).exp());
    let mut alertas = Vec::new();
    if let Some(limite) = s.limite_c {
        if equilibrio > limite { alertas.push("térmica: equilíbrio estimado acima do limite informado"); }
    }
    json!({"ok":true,"model":"resistências em série e capacidade concentrada",
        "resistance_conduction_k_w":r_cond,"resistance_convection_k_w":r_conv,
        "resistance_total_k_w":r,"time_constant_s":tau,"steady_c":equilibrio,
        "temperature_at_time_c":transiente,"mass_kg":massa,"alerts":alertas})
}

fn aerodinamica(s: &CenaAeroSpec, tamanho_mm: [f64; 3]) -> Value {
    let rho = s.densidade_kg_m3.unwrap_or(1.225);
    let mu = s.viscosidade_pa_s.unwrap_or(1.81e-5);
    let (i, j, k) = match s.eixo.as_deref().unwrap_or("x") {
        "x" => (0,1,2), "y" => (1,0,2), "z" => (2,0,1),
        _ => return json!({"ok":false,"alerts":["aerodinâmica: eixo deve ser x, y ou z"]}),
    };
    let area = s.area_m2.unwrap_or(tamanho_mm[j] * tamanho_mm[k] / 1e6);
    let comprimento = s.comprimento_mm.unwrap_or(tamanho_mm[i]) / 1000.0;
    if !positivo(rho) || !positivo(mu) || !positivo(area) || !positivo(comprimento)
        || !s.cd.is_finite() || s.cd < 0.0 || s.velocidades_kmh.is_empty()
        || s.velocidades_kmh.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return json!({"ok":false,"alerts":["aerodinâmica: parâmetros inválidos; verifique área, comprimento, Cd e velocidades"]});
    }
    let tabela: Vec<Value> = s.velocidades_kmh.iter().map(|v| {
        let velocidade = v / 3.6;
        let q = 0.5 * rho * velocidade * velocidade;
        json!({"speed_kmh":v,"dynamic_pressure_pa":q,"drag_n":q * s.cd * area,
            "reynolds":rho * velocidade * comprimento / mu})
    }).collect();
    json!({"ok":true,"model":"arrasto por coeficiente informado", "area_m2":area,
        "area_source":if s.area_m2.is_some() {"informada"} else {"retângulo da caixa envolvente"},
        "characteristic_length_m":comprimento,"density_kg_m3":rho,"viscosity_pa_s":mu,
        "table":tabela,"alerts":[]})
}

pub fn analisar(cena: &crate::scene::Scene, massa_g: f64, tamanho_mm: [f64; 3]) -> (Value, Value, String, Vec<String>) {
    let t = cena.termica.as_ref().map(|s| termica(s, massa_g)).unwrap_or(Value::Null);
    let a = cena.aerodinamica.as_ref().map(|s| aerodinamica(s, tamanho_mm)).unwrap_or(Value::Null);
    let mut texto = String::new();
    let mut alertas = Vec::new();
    for v in [&t, &a] {
        if let Some(xs) = v["alerts"].as_array() {
            alertas.extend(xs.iter().filter_map(|x| x.as_str().map(str::to_owned)));
        }
    }
    if t["ok"] == true {
        texto.push_str(&format!("Térmica: equilíbrio {:.2} °C | R {:.3} K/W | constante de tempo {:.1} s\n",
            t["steady_c"].as_f64().unwrap_or(0.0), t["resistance_total_k_w"].as_f64().unwrap_or(0.0),
            t["time_constant_s"].as_f64().unwrap_or(0.0)));
    }
    if a["ok"] == true {
        texto.push_str(&format!("Aerodinâmica: área de referência {:.5} m²\n", a["area_m2"].as_f64().unwrap_or(0.0)));
        for row in a["table"].as_array().into_iter().flatten() {
            texto.push_str(&format!("  {:.1} km/h: arrasto {:.3} N | pressão {:.1} Pa\n",
                row["speed_kmh"].as_f64().unwrap_or(0.0), row["drag_n"].as_f64().unwrap_or(0.0),
                row["dynamic_pressure_pa"].as_f64().unwrap_or(0.0)));
        }
    }
    (t, a, texto, alertas)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equilibrio_e_transiente() {
        let s: TermicaSpec = serde_json::from_value(json!({"potencia_w":10,"ambiente_c":20,
            "area_mm2":10000,"h_w_m2k":100,"calor_especifico_j_kgk":1000,"massa_g":100,
            "tempo_s":100,"limite_c":25})).unwrap();
        let v = termica(&s, 0.0);
        assert_eq!(v["steady_c"], 30.0);
        assert!((v["temperature_at_time_c"].as_f64().unwrap() - 26.3212).abs() < 0.001);
        assert_eq!(v["alerts"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn arrasto_quadratico_e_validacao() {
        let mut s: CenaAeroSpec = serde_json::from_value(json!({"cd":1,"area_m2":1,"velocidades_kmh":[36,72]})).unwrap();
        let v = aerodinamica(&s, [1000.0;3]);
        let a = v["table"][0]["drag_n"].as_f64().unwrap();
        let b = v["table"][1]["drag_n"].as_f64().unwrap();
        assert!((b - 4.0*a).abs() < 1e-9);
        s.cd = -1.0;
        assert_eq!(aerodinamica(&s, [1000.0;3])["ok"], false);
    }
}
