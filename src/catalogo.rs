// Catálogo de peças prontas (baterias, motores, hélices, ESCs, câmeras, servos...).
// Dimensões e pesos são valores típicos de referência (mm, g); confira o anúncio.
// Cada item gera links de busca em lojas (Mercado Livre, AliExpress e loja FPV).
use crate::scene::Part;
use serde_json::{json, Value};

pub struct Item {
    pub id: &'static str,
    pub nome: &'static str,
    pub categoria: &'static str,
    pub forma: &'static str, // "box" | "cylinder"
    pub dims: [f64; 3],      // box: [x, y, z]; cylinder: [diâmetro, diâmetro, altura]
    pub peso_g: f64,
    pub cor: &'static str,
    pub specs: &'static str, // JSON
    pub busca: &'static str, // termo de busca nas lojas
}

pub const ITENS: &[Item] = &[
    // ---------- baterias ----------
    Item { id: "lipo_1s_300", nome: "LiPo 1S 300mAh (whoop)", categoria: "bateria", forma: "box", dims: [52.0, 17.0, 8.0], peso_g: 10.0, cor: "#e0563c", busca: "lipo 1s 300mah ph2.0", specs: r#"{"quimica":"LiPo","celulas":1,"tensao_v":3.7,"capacidade_mah":300,"descarga_c":25}"# },
    Item { id: "lipo_3s_850", nome: "LiPo 3S 850mAh", categoria: "bateria", forma: "box", dims: [60.0, 30.0, 22.0], peso_g: 72.0, cor: "#e0563c", busca: "lipo 3s 850mah xt30", specs: r#"{"quimica":"LiPo","celulas":3,"tensao_v":11.1,"capacidade_mah":850,"descarga_c":75}"# },
    Item { id: "lipo_4s_1300", nome: "LiPo 4S 1300mAh 95C", categoria: "bateria", forma: "box", dims: [75.0, 35.0, 30.0], peso_g: 175.0, cor: "#e0563c", busca: "lipo 4s 1300mah xt60", specs: r#"{"quimica":"LiPo","celulas":4,"tensao_v":14.8,"capacidade_mah":1300,"descarga_c":95}"# },
    Item { id: "lipo_4s_1500", nome: "LiPo 4S 1500mAh 100C", categoria: "bateria", forma: "box", dims: [80.0, 35.0, 33.0], peso_g: 200.0, cor: "#e0563c", busca: "lipo 4s 1500mah xt60", specs: r#"{"quimica":"LiPo","celulas":4,"tensao_v":14.8,"capacidade_mah":1500,"descarga_c":100}"# },
    Item { id: "lipo_6s_1300", nome: "LiPo 6S 1300mAh 95C", categoria: "bateria", forma: "box", dims: [78.0, 44.0, 35.0], peso_g: 235.0, cor: "#e0563c", busca: "lipo 6s 1300mah xt60", specs: r#"{"quimica":"LiPo","celulas":6,"tensao_v":22.2,"capacidade_mah":1300,"descarga_c":95}"# },
    Item { id: "lipo_6s_5000", nome: "LiPo 6S 5000mAh 30C", categoria: "bateria", forma: "box", dims: [155.0, 48.0, 52.0], peso_g: 780.0, cor: "#e0563c", busca: "lipo 6s 5000mah xt90", specs: r#"{"quimica":"LiPo","celulas":6,"tensao_v":22.2,"capacidade_mah":5000,"descarga_c":30}"# },
    Item { id: "liion_3s_18650", nome: "Pack Li-ion 3S 18650 3000mAh", categoria: "bateria", forma: "box", dims: [57.0, 19.0, 66.0], peso_g: 141.0, cor: "#c04a3a", busca: "pack 3s 18650 3000mah", specs: r#"{"quimica":"Li-ion 18650","celulas":3,"tensao_v":11.1,"capacidade_mah":3000,"descarga_c":10}"# },
    // ---------- motores ----------
    Item { id: "motor_0802", nome: "Motor 0802 19000KV (whoop)", categoria: "motor", forma: "cylinder", dims: [11.5, 11.5, 10.0], peso_g: 3.2, cor: "#f0963c", busca: "motor 0802 19000kv", specs: r#"{"kv":19000,"celulas":"1S","polegadas_ref":2.0,"passo_ref_in":2.0,"empuxo_ref_g":90,"corrente_max_a":7}"# },
    Item { id: "motor_1404_4600kv", nome: "Motor 1404 4600KV (3\")", categoria: "motor", forma: "cylinder", dims: [19.0, 19.0, 13.0], peso_g: 9.0, cor: "#f0963c", busca: "motor 1404 4600kv", specs: r#"{"kv":4600,"celulas":"2-4S","celulas_voo":4,"polegadas_ref":3.0,"passo_ref_in":3.0,"empuxo_ref_g":350,"corrente_max_a":12}"# },
    Item { id: "motor_2207_1750kv", nome: "Motor 2207 1750KV (5\" 6S)", categoria: "motor", forma: "cylinder", dims: [27.5, 27.5, 18.5], peso_g: 32.0, cor: "#f0963c", busca: "motor 2207 1750kv 6s", specs: r#"{"kv":1750,"celulas":"6S","celulas_voo":6,"polegadas_ref":5.0,"passo_ref_in":4.3,"empuxo_ref_g":1300,"corrente_max_a":28}"# },
    Item { id: "motor_2306_1700kv", nome: "Motor 2306 1700KV (5\" 6S)", categoria: "motor", forma: "cylinder", dims: [28.5, 28.5, 19.0], peso_g: 34.0, cor: "#f0963c", busca: "motor 2306 1700kv 6s", specs: r#"{"kv":1700,"celulas":"6S","celulas_voo":6,"polegadas_ref":5.0,"passo_ref_in":4.3,"empuxo_ref_g":1450,"corrente_max_a":32}"# },
    Item { id: "motor_2216_880kv", nome: "Motor 2216 880KV (asa 10\")", categoria: "motor", forma: "cylinder", dims: [28.0, 28.0, 24.0], peso_g: 62.0, cor: "#f0963c", busca: "motor 2216 880kv", specs: r#"{"kv":880,"celulas":"3-4S","celulas_voo":4,"polegadas_ref":10.0,"passo_ref_in":5.0,"empuxo_ref_g":1600,"corrente_max_a":20}"# },
    // ---------- hélices ----------
    Item { id: "helice_2x2x3", nome: "Hélice 2x2x3 (whoop)", categoria: "helice", forma: "box", dims: [51.0, 51.0, 5.0], peso_g: 2.0, cor: "#232833", busca: "helice 2x2x3 40mm whoop", specs: r#"{"polegadas":2.0,"passo_in":2.0,"pas":3}"# },
    Item { id: "helice_3x3x3", nome: "Hélice 3x3x3", categoria: "helice", forma: "box", dims: [76.0, 76.0, 6.0], peso_g: 3.5, cor: "#232833", busca: "helice 3x3x3 3 polegadas", specs: r#"{"polegadas":3.0,"passo_in":3.0,"pas":3}"# },
    Item { id: "helice_5x43x3", nome: "Hélice 5x4.3x3 (5\")", categoria: "helice", forma: "box", dims: [127.0, 127.0, 7.0], peso_g: 4.2, cor: "#232833", busca: "helice 5x4.3x3", specs: r#"{"polegadas":5.0,"passo_in":4.3,"pas":3}"# },
    Item { id: "helice_10x5x2", nome: "Hélice 10x5 (asa)", categoria: "helice", forma: "box", dims: [254.0, 254.0, 12.0], peso_g: 22.0, cor: "#232833", busca: "helice 10x5 2 pas", specs: r#"{"polegadas":10.0,"passo_in":5.0,"pas":2}"# },
    // ---------- eletrônica ----------
    Item { id: "esc_4in1_45a", nome: "ESC 4-em-1 45A", categoria: "esc", forma: "box", dims: [45.0, 35.0, 8.0], peso_g: 22.0, cor: "#3a8f6a", busca: "esc 4 em 1 45a 6s", specs: r#"{"corrente_a":45,"celulas":"2-6S"}"# },
    Item { id: "esc_40a", nome: "ESC 40A com BEC", categoria: "esc", forma: "box", dims: [60.0, 30.0, 12.0], peso_g: 42.0, cor: "#3a8f6a", busca: "esc 40a bec 5v", specs: r#"{"corrente_a":40,"celulas":"2-4S","bec":"5V/3A"}"# },
    Item { id: "fc_f7_30x30", nome: "Controladora F7 30x30", categoria: "controladora", forma: "box", dims: [37.0, 37.0, 8.0], peso_g: 9.0, cor: "#5ac88c", busca: "flight controller f7 30x30", specs: r#"{"furacao_mm":"30.5x30.5","celulas":"3-6S"}"# },
    Item { id: "aio_whoop", nome: "Placa AIO whoop 26x26", categoria: "controladora", forma: "box", dims: [26.0, 26.0, 7.0], peso_g: 4.5, cor: "#5ac88c", busca: "aio whoop 26x26", specs: r#"{"furacao_mm":"25.5x25.5","celulas":"1-2S"}"# },
    Item { id: "camera_fpv_19mm", nome: "Câmera FPV micro 19x19", categoria: "camera", forma: "box", dims: [19.0, 19.0, 20.0], peso_g: 6.0, cor: "#20242e", busca: "camera fpv micro 19mm", specs: r#"{"sensor":"1/3\"","formato":"micro 19x19"}"# },
    Item { id: "vtx_5g8_800mw", nome: "VTX 5.8GHz 800mW", categoria: "vtx", forma: "box", dims: [30.0, 20.0, 10.0], peso_g: 12.0, cor: "#3a4150", busca: "vtx 5.8ghz 800mw", specs: r#"{"frequencia":"5.8 GHz","potencia_mw":800}"# },
    Item { id: "antena_lollipop", nome: "Antena lollipop 5.8GHz", categoria: "antena", forma: "cylinder", dims: [16.0, 16.0, 55.0], peso_g: 6.0, cor: "#232833", busca: "antena lollipop 5.8ghz", specs: r#"{"frequencia":"5.8 GHz","ganho_dbi":2.5}"# },
    Item { id: "rx_elrs_24", nome: "Receptor ELRS 2.4GHz", categoria: "receptor", forma: "box", dims: [20.0, 12.0, 4.0], peso_g: 2.0, cor: "#8a5ac8", busca: "receptor elrs 2.4ghz", specs: r#"{"protocolo":"ELRS 2.4GHz"}"# },
    Item { id: "gps_m8n", nome: "Módulo GPS M8N", categoria: "gps", forma: "box", dims: [25.0, 25.0, 8.0], peso_g: 12.0, cor: "#3a4150", busca: "gps m8n modulo", specs: r#"{"sistema":"GPS+GLONASS"}"# },
    // ---------- servos ----------
    Item { id: "servo_sg90", nome: "Servo SG90 (9g)", categoria: "servo", forma: "box", dims: [32.5, 12.5, 22.5], peso_g: 9.0, cor: "#3a6ea8", busca: "servo sg90 9g", specs: r#"{"torque_kgcm":1.8,"tensao":"4.8-6V"}"# },
    Item { id: "servo_mg996r", nome: "Servo MG996R (10 kg·cm)", categoria: "servo", forma: "box", dims: [40.0, 20.0, 40.5], peso_g: 55.0, cor: "#3a6ea8", busca: "servo mg996r", specs: r#"{"torque_kgcm":10.0,"tensao":"4.8-7.2V"}"# },
];

pub fn lookup(id: &str) -> Result<&'static Item, String> {
    let k = id.trim().to_lowercase();
    ITENS.iter().find(|i| i.id == k).ok_or_else(|| {
        let ids: Vec<&str> = ITENS.iter().map(|i| i.id).collect();
        format!("catálogo: peça '{id}' não existe (ids: {}; use o comando 'catalogo' para listar)", ids.join(", "))
    })
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == ' ' || c == '-' || c == '"' || c == '/' {
            if !out.ends_with('-') && !out.is_empty() {
                out.push('-');
            }
        }
    }
    out.trim_matches('-').to_string()
}

pub fn item_json(i: &Item) -> Value {
    let s = slug(i.busca);
    let specs: Value = serde_json::from_str(i.specs).unwrap_or(Value::Null);
    let fpv = matches!(i.categoria, "motor" | "helice" | "esc" | "controladora" | "camera" | "vtx" | "antena" | "receptor");
    let mut lojas = vec![
        json!({"loja": "Mercado Livre", "url": format!("https://lista.mercadolivre.com.br/{s}")}),
        json!({"loja": "AliExpress", "url": format!("https://www.aliexpress.com/w/wholesale-{s}.html")}),
    ];
    if fpv {
        lojas.push(json!({"loja": "GetFPV", "url": format!("https://www.getfpv.com/catalogsearch/result/?q={s}")}));
    }
    json!({
        "id": i.id,
        "nome": i.nome,
        "categoria": i.categoria,
        "forma": i.forma,
        "dims_mm": i.dims,
        "peso_g": i.peso_g,
        "cor": i.cor,
        "specs": specs,
        "lojas": lojas,
        "nota": "dimensões/peso típicos de referência; os links são buscas nas lojas — confira o anúncio",
    })
}

pub fn buscar_json(q: &str, categoria: Option<&str>) -> Value {
    let qn = q.trim().to_lowercase();
    let cat = categoria.map(|c| c.trim().to_lowercase());
    let itens: Vec<Value> = ITENS
        .iter()
        .filter(|i| cat.as_deref().map(|c| c.is_empty() || c == "todas" || i.categoria == c).unwrap_or(true))
        .filter(|i| {
            qn.is_empty()
                || i.id.contains(&qn)
                || i.nome.to_lowercase().contains(&qn)
                || i.categoria.contains(&qn)
                || i.specs.to_lowercase().contains(&qn)
        })
        .map(item_json)
        .collect();
    let cats: Vec<&str> = {
        let mut v: Vec<&str> = Vec::new();
        for i in ITENS {
            if !v.contains(&i.categoria) {
                v.push(i.categoria);
            }
        }
        v
    };
    json!({"ok": true, "q": q, "categoria": categoria, "total": itens.len(), "categorias": cats, "itens": itens})
}

pub fn texto(v: &Value) -> String {
    let mut t = String::new();
    t.push_str(&format!("Catálogo ({} item(ns)):\n", v["total"].as_u64().unwrap_or(0)));
    for i in v["itens"].as_array().into_iter().flatten() {
        let d = &i["dims_mm"];
        t.push_str(&format!(
            "- {:<18} {:<14} {}x{}x{} mm | {} g | use \"catalogo\": \"{}\"\n",
            i["id"].as_str().unwrap_or("?"),
            i["categoria"].as_str().unwrap_or("?"),
            d[0], d[1], d[2],
            i["peso_g"],
            i["id"].as_str().unwrap_or("?")
        ));
        for l in i["lojas"].as_array().into_iter().flatten() {
            t.push_str(&format!("    {}: {}\n", l["loja"].as_str().unwrap_or("?"), l["url"].as_str().unwrap_or("?")));
        }
    }
    t
}

/// Completa a peça com os dados do item de catálogo: forma, tamanho e cor padrão
/// (o que a cena declarar explicitamente prevalece).
pub fn aplicar(p: &Part, id: &str) -> Result<Part, String> {
    let it = lookup(id)?;
    let mut out = p.clone();
    if out.shape.trim().is_empty() {
        out.shape = it.forma.to_string();
    }
    let forma = forma_base(&out.shape);
    if it.forma == "cylinder" && (forma == "cylinder" || forma == "cilindro") {
        if out.radius.is_none() {
            out.radius = Some(it.dims[0] / 2.0);
        }
        if out.height.is_none() {
            out.height = Some(it.dims[2]);
        }
    } else if out.size.is_none() {
        out.size = Some(it.dims.to_vec());
    }
    if out.color.is_none() {
        out.color = Some(it.cor.to_string());
    }
    out.name = if out.name.trim().is_empty() {
        it.id.to_string()
    } else {
        out.name.clone()
    };
    Ok(out)
}

fn forma_base(s: &str) -> String {
    s.trim().to_lowercase()
}

/// A peça é o próprio item de catálogo? (forma vazia ou nativa box/cylinder).
/// Formas que usam o catálogo só como referência (battery_tray, etc.) não contam.
fn e_item_catalogo(p: &Part, it: &Item) -> bool {
    let f = p.shape.trim().to_lowercase();
    if f.is_empty() {
        return true;
    }
    match it.forma {
        "box" => matches!(f.as_str(), "box" | "caixa" | "cube" | "cubo"),
        "cylinder" => matches!(f.as_str(), "cylinder" | "cilindro"),
        _ => false,
    }
}

/// Peso real da peça (g) quando ela representa um item de catálogo ou tem `peso_g`.
pub fn peso_real(p: &Part) -> Option<f64> {
    if let Some(w) = p.peso_g {
        if w.is_finite() && w > 0.0 {
            return Some(w);
        }
    }
    let id = p.catalogo.as_deref()?;
    let it = lookup(id).ok()?;
    if e_item_catalogo(p, it) {
        Some(it.peso_g)
    } else {
        None
    }
}

pub fn id_catalogo(p: &Part) -> Option<String> {
    let id = p.catalogo.as_deref()?;
    let it = lookup(id).ok()?;
    if e_item_catalogo(p, it) {
        Some(it.id.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogo_basico() {
        let lipo = lookup("LIPO_6S_1300").unwrap();
        assert_eq!(lipo.categoria, "bateria");
        assert!(lipo.peso_g > 200.0);
        assert!(lookup("nao_existe").is_err());
        let r = buscar_json("2207", None);
        assert_eq!(r["total"], 1);
        assert!(r["itens"][0]["lojas"][0]["url"].as_str().unwrap().contains("mercadolivre"));
        let r2 = buscar_json("", Some("servo"));
        assert!(r2["total"].as_u64().unwrap() >= 2);
    }
}
