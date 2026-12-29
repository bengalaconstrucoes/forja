//! Orçamento preliminar por quantitativos da cena e custos declarados.
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(deny_unknown_fields)]
pub struct Orcamento {
    pub regiao:Option<String>, pub incluir_materiais_cena:Option<bool>,
    #[serde(default)] pub precos:Vec<crate::materiais::Preco>,
    #[serde(default)] pub itens:Vec<Item>,
    pub perda_pct:Option<f64>, pub reserva_pct:Option<f64>, pub taxas_pct:Option<f64>,
    #[serde(default)] pub incluir_solar_estimado:bool,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub descricao:String, pub categoria:String, pub unidade:String, pub quantidade:f64,
    pub preco_unitario_brl:Option<f64>, pub fonte:Option<String>,
}
fn pct(v:Option<f64>)->Result<f64,String>{let n=v.unwrap_or(0.0);if !n.is_finite()||n<0.0||n>100.0{Err("Percentuais devem estar entre 0 e 100.".into())}else{Ok(n/100.0)}}
pub fn calcular(c:&Orcamento,partes:&[Value],solar:&Value)->Result<Value,String> {
    let perda=pct(c.perda_pct)?;let reserva=pct(c.reserva_pct)?;let taxas=pct(c.taxas_pct)?;
    let regiao=c.regiao.as_deref().unwrap_or("PE");
    let mut precos=c.precos.clone();
    for p in crate::materiais::precos() {
        if !precos.iter().any(|q|q.material==p.material&&q.regiao==p.regiao) {precos.push(p);}
    }
    let mut linhas=Vec::new();let mut pend=Vec::new();let mut subtotal=0.0;
    if c.incluir_materiais_cena.unwrap_or(true) {
        for p in partes.iter().filter(|p|p["visible"].as_bool().unwrap_or(true)) {
            let original=p["material"].as_str().unwrap_or("");
            let id=crate::critic::material_info(original).map(|m|m.id).unwrap_or(original);
            let nome=p["name"].as_str().unwrap_or("?");
            if nome.starts_with("solar_modulo_") {
                if !c.incluir_solar_estimado {pend.push(format!("Confirmar custo do módulo solar {nome}"));}
                continue;
            }
            let preco=precos.iter().find(|v|v.material==id&&v.regiao==regiao&&v.valor_brl.is_finite()&&v.valor_brl>=0.0&&matches!(v.unidade.as_str(),"kg"|"m3"));
            let Some(preco)=preco else {pend.push(format!("Preço de {nome} ({id})"));continue;};
            let q=if preco.unidade=="kg" {p["mass_g"].as_f64().unwrap_or(0.0)/1000.0} else {p["volume_mm3"].as_f64().unwrap_or(0.0)/1e9};
            let quantidade=q*(1.0+perda);let total=quantidade*preco.valor_brl;subtotal+=total;
            linhas.push(json!({"descricao":nome,"categoria":"material","material":id,"unidade":preco.unidade,"quantidade":quantidade,"preco_unitario_brl":preco.valor_brl,"total_brl":total,"fonte":preco.fonte,"referencia":preco.referencia,"regiao":preco.regiao}));
        }
    }
    for i in &c.itens {
        if !i.quantidade.is_finite()||i.quantidade<0.0||i.preco_unitario_brl.is_some_and(|v|!v.is_finite()||v<0.0){pend.push(format!("Item inválido: {}",i.descricao));continue;}
        if let Some(p)=i.preco_unitario_brl {
            let total=p*i.quantidade;subtotal+=total;linhas.push(json!({"descricao":i.descricao,"categoria":i.categoria,"unidade":i.unidade,"quantidade":i.quantidade,"preco_unitario_brl":p,"total_brl":total,"fonte":i.fonte}));
        } else {pend.push(format!("Preço de {}",i.descricao));}
    }
    for cat in ["mao_de_obra","frete","ferramentas"] {
        if !c.itens.iter().any(|i|i.categoria==cat&&i.preco_unitario_brl.is_some()) {
            pend.push(format!("Confirmar custo de {cat} (pode ser zero)")
            );
        }
    }
    if c.incluir_solar_estimado {
        if let Some(total)=solar["custo_instalado_estimado_brl"].as_f64() {subtotal+=total;
            linhas.push(json!({"descricao":"Sistema solar instalado (estimativa)","categoria":"solar","unidade":"sistema","quantidade":1,"preco_unitario_brl":total,"total_brl":total,"fonte":solar["fonte_preco"]}));
        } else {pend.push("Estimativa solar indisponível".into());}
    }
    let reserva_brl=subtotal*reserva;let taxas_brl=(subtotal+reserva_brl)*taxas;
    Ok(json!({"regiao":regiao,"linhas":linhas,"subtotal_brl":subtotal,"reserva_brl":reserva_brl,"taxas_brl":taxas_brl,
        "total_estimado_brl":subtotal+reserva_brl+taxas_brl,"pendencias":pend,"completo":pend.is_empty(),
        "nota":"Estimativa parcial conforme itens declarados. Confirme mão de obra, frete, impostos e preços locais."}))
}
pub fn csv(v:&Value)->String {
    let esc=|x:&str| {let s=if x.trim_start().starts_with(['=','+','-','@']){format!("'{x}")}else{x.into()};format!("\"{}\"",s.replace('"',"\"\""))};
    let mut s="descricao;categoria;unidade;quantidade;preco_unitario_brl;total_brl;fonte;referencia\n".to_string();
    for l in v["linhas"].as_array().into_iter().flatten() {
        let t=|k:&str|esc(l[k].as_str().unwrap_or(""));
        s.push_str(&format!("{};{};{};{};{};{};{};{}\n",t("descricao"),t("categoria"),t("unidade"),l["quantidade"],l["preco_unitario_brl"],l["total_brl"],t("fonte"),t("referencia")));
    } s
}
#[cfg(test)] mod tests {use super::*;
    #[test] fn nao_omite_preco_ausente(){let c=Orcamento::default();let r=calcular(&c,&[json!({"name":"p","material":"pla","visible":true,"mass_g":10})],&Value::Null).unwrap();assert_eq!(r["completo"],false);}
    #[test] fn preco_por_volume(){let c=Orcamento::default();let r=calcular(&c,&[json!({"name":"p","material":"concreto_c25","visible":true,"volume_mm3":1000000000})],&Value::Null).unwrap();assert!((r["subtotal_brl"].as_f64().unwrap()-612.63).abs()<1e-6);}
}
