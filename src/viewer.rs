//! Malhas separadas por sólido para o visualizador local.
use serde_json::{json,Value};
pub fn malhas(c:&crate::scene::Scene)->Result<Value,String> {
    let r=crate::scene::avaliar(c)?;let mut partes=Vec::new();
    for s in r.solids.iter().filter(|s|s.visible) {
        let ts=crate::geom::triangulos(std::slice::from_ref(s));
        if ts.is_empty(){continue;}
        let origem=c.parts.iter().find(|p|!p.name.is_empty()&&(s.name==p.name||s.name.strip_prefix(&format!("{}_",p.name)).is_some_and(|x|!x.is_empty()&&x.bytes().all(|b|b.is_ascii_digit()))));
        let pos:Vec<f32>=ts.iter().flat_map(|t|t.p.iter().flat_map(|p|p.iter().map(|v|*v as f32))).collect();
        partes.push(json!({"nome":s.name,"origem":origem.map(|p|p.name.as_str()),"material":origem.and_then(|p|p.material.as_deref()),
            "cor":s.color,"posicoes":pos}));
    }
    Ok(json!({"ok":true,"partes":partes}))
}
