// Tabela ISO de fixadores métricos (M2..M12) para furos passantes, rebaixos e cavidades de porca sextavada.
// Valores em mm, com folga padrão para impressão 3D FDM / usinagem leve.
use serde_json::{json, Value};

#[derive(Clone, Copy)]
pub struct FastenerSpec {
    pub id: &'static str,
    pub nominal_d: f64,
    pub clearance_d: f64,     // furo passante (folga média)
    pub tap_d: f64,           // furo para roscar direto ou inserto térmico aproximado
    pub socket_head_d: f64,   // cabeça cilíndrica allen DIN 912 (com folga)
    pub socket_head_h: f64,   // altura da cabeça allen
    pub hex_af: f64,          // chave da porca sextavada DIN 934 (entre faces, com folga)
    pub hex_h: f64,           // altura da porca DIN 934
    pub insert_d: f64,        // alojamento típico para inserto térmico de latão
}

pub const FASTENERS: &[FastenerSpec] = &[
    FastenerSpec { id: "M2",  nominal_d: 2.0,  clearance_d: 2.4,  tap_d: 1.6,  socket_head_d: 4.2,  socket_head_h: 2.2,  hex_af: 4.2,  hex_h: 1.8,  insert_d: 3.2 },
    FastenerSpec { id: "M2.5",nominal_d: 2.5,  clearance_d: 2.9,  tap_d: 2.05, socket_head_d: 5.0,  socket_head_h: 2.7,  hex_af: 5.2,  hex_h: 2.2,  insert_d: 4.0 },
    FastenerSpec { id: "M3",  nominal_d: 3.0,  clearance_d: 3.4,  tap_d: 2.5,  socket_head_d: 6.0,  socket_head_h: 3.2,  hex_af: 5.7,  hex_h: 2.6,  insert_d: 4.2 },
    FastenerSpec { id: "M4",  nominal_d: 4.0,  clearance_d: 4.5,  tap_d: 3.3,  socket_head_d: 7.5,  socket_head_h: 4.2,  hex_af: 7.2,  hex_h: 3.4,  insert_d: 5.6 },
    FastenerSpec { id: "M5",  nominal_d: 5.0,  clearance_d: 5.5,  tap_d: 4.2,  socket_head_d: 9.0,  socket_head_h: 5.2,  hex_af: 8.2,  hex_h: 4.2,  insert_d: 6.4 },
    FastenerSpec { id: "M6",  nominal_d: 6.0,  clearance_d: 6.6,  tap_d: 5.0,  socket_head_d: 10.5, socket_head_h: 6.2,  hex_af: 10.2, hex_h: 5.2,  insert_d: 8.0 },
    FastenerSpec { id: "M8",  nominal_d: 8.0,  clearance_d: 8.8,  tap_d: 6.8,  socket_head_d: 13.8, socket_head_h: 8.2,  hex_af: 13.3, hex_h: 6.8,  insert_d: 10.0 },
    FastenerSpec { id: "M10", nominal_d: 10.0, clearance_d: 11.0, tap_d: 8.5,  socket_head_d: 16.8, socket_head_h: 10.2, hex_af: 17.3, hex_h: 8.4,  insert_d: 12.5 },
    FastenerSpec { id: "M12", nominal_d: 12.0, clearance_d: 13.2, tap_d: 10.2, socket_head_d: 19.0, socket_head_h: 12.2, hex_af: 19.4, hex_h: 10.2, insert_d: 15.0 },
];

pub fn lookup(metric: &str) -> Result<FastenerSpec, String> {
    let k = metric.trim().to_ascii_uppercase().replace(' ', "");
    FASTENERS
        .iter()
        .find(|f| f.id == k)
        .copied()
        .ok_or_else(|| {
            let ids: Vec<&str> = FASTENERS.iter().map(|f| f.id).collect();
            format!("rosca/métrica desconhecida '{metric}' (use: {})", ids.join(", "))
        })
}

pub fn listar_json() -> Value {
    let arr: Vec<Value> = FASTENERS
        .iter()
        .map(|f| {
            json!({
                "id": f.id,
                "nominal_d_mm": f.nominal_d,
                "clearance_d_mm": f.clearance_d,
                "tap_d_mm": f.tap_d,
                "insert_d_mm": f.insert_d,
                "socket_head_d_mm": f.socket_head_d,
                "socket_head_h_mm": f.socket_head_h,
                "hex_nut_af_mm": f.hex_af,
                "hex_nut_h_mm": f.hex_h,
            })
        })
        .collect();
    json!(arr)
}
