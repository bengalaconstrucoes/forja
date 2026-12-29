//! Pré-dimensionamento fotovoltaico sem armazenamento.
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solar {
    pub consumo_kwh_mes:f64, pub fracao_atendida:f64, pub horas_sol_pleno:f64,
    pub rendimento_global:f64, pub modulo_wp:f64, pub area_modulo_m2:f64,
    pub area_disponivel_m2:Option<f64>, pub tarifa_brl_kwh:Option<f64>,
    pub preco_instalado_brl_wp:Option<f64>, pub fonte_irradiacao:Option<String>,
    pub dimensoes_modulo_mm:Option<[f64;3]>, pub massa_modulo_kg:Option<f64>,
}
pub fn paineis(s:&Solar)->Result<Vec<serde_json::Value>,String> {
    let r=calcular(s)?;
    let d=s.dimensoes_modulo_mm.ok_or("Informe largura, comprimento e espessura do módulo em mm.")?;
    if d.iter().any(|v|!pos(*v))||s.massa_modulo_kg.is_some_and(|v|!pos(v)){return Err("Dimensões ou massa inválidas.".into());}
    let n=r["modulos"].as_u64().unwrap_or(0) as usize;
    if n==0||n>100{return Err("A vista conceitual aceita até 100 módulos.".into());}
    let cols=(n as f64).sqrt().ceil() as usize;
    Ok((0..n).map(|i|json!({"name":format!("solar_modulo_{}",i+1),"shape":"box","size":d,
        "at":[(i%cols) as f64*(d[0]+100.0),(i/cols) as f64*(d[1]+100.0),0.0],"color":"#244a83",
        "peso_g":s.massa_modulo_kg.map(|v|v*1000.0),"note":"Representação conceitual de módulo solar; suporte e inclinação pendentes."})).collect())
}
fn pos(x:f64)->bool{x.is_finite()&&x>0.0}
pub fn calcular(s:&Solar)->Result<Value,String> {
    if !pos(s.consumo_kwh_mes)||!pos(s.fracao_atendida)||s.fracao_atendida>1.0||!pos(s.horas_sol_pleno)||s.horas_sol_pleno>24.0
        ||!pos(s.rendimento_global)||s.rendimento_global>1.0||!pos(s.modulo_wp)||!pos(s.area_modulo_m2)
        ||s.area_disponivel_m2.is_some_and(|v|!pos(v))||s.tarifa_brl_kwh.is_some_and(|v|!pos(v))||s.preco_instalado_brl_wp.is_some_and(|v|!pos(v)) {
        return Err("Dados solares inválidos. Confira consumo, HSP, rendimento e módulo.".into());
    }
    let potencia_necessaria=s.consumo_kwh_mes*s.fracao_atendida/(30.0*s.horas_sol_pleno*s.rendimento_global);
    let modulos=(potencia_necessaria*1000.0/s.modulo_wp).ceil();
    if !modulos.is_finite()||modulos>100000.0 {return Err("Sistema excede o limite de pré-dimensionamento.".into());}
    let wp=modulos*s.modulo_wp;
    let geracao=wp/1000.0*s.horas_sol_pleno*30.0*s.rendimento_global;
    let area=modulos*s.area_modulo_m2;
    // Referência nacional de sistema instalado de 4 kWp, junho de 2026.
    let preco=s.preco_instalado_brl_wp.unwrap_or(2.91);
    Ok(json!({"ok":true,"modulos":modulos as u64,"potencia_kwp":wp/1000.0,"area_modulos_m2":area,
        "geracao_estimada_kwh_mes":geracao,"geracao_estimada_kwh_ano":geracao*12.0,
        "cabe_area_modulos":s.area_disponivel_m2.map(|a|area<=a),
        "valor_bruto_energia_brl_mes":s.tarifa_brl_kwh.map(|t|geracao*t),
        "custo_instalado_estimado_brl":wp*preco,"preco_brl_wp":preco,
        "fonte_preco":if s.preco_instalado_brl_wp.is_some(){"informado pelo usuário"}else{"Referência nacional 4 kWp, junho/2026, kit e instalação; não é cotação PE"},
        "url_preco":if s.preco_instalado_brl_wp.is_none(){Some("https://energiaenegocios.rn.sebrae.com.br/projeto-de-energia-solar-preco/")}else{None},
        "fonte_irradiacao":s.fonte_irradiacao,"nota":"Média simplificada de 30 dias. Área sem afastamentos. Valor bruto não equivale à economia na fatura. Sem bateria, tarifa de compensação ou projeto elétrico."}))
}
#[cfg(test)] mod tests {use super::*;
    #[test] fn arredonda_modulos(){let s=Solar{consumo_kwh_mes:300.,fracao_atendida:1.,horas_sol_pleno:5.,rendimento_global:0.8,modulo_wp:550.,area_modulo_m2:2.5,area_disponivel_m2:Some(10.),tarifa_brl_kwh:None,preco_instalado_brl_wp:None,fonte_irradiacao:None,dimensoes_modulo_mm:None,massa_modulo_kg:None};
        let r=calcular(&s).unwrap();assert_eq!(r["modulos"],5);assert_eq!(r["cabe_area_modulos"],false);}
}
