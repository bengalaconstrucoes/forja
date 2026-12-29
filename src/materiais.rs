//! Propriedades nominais para estudos preliminares e preços de referência PE.
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};

#[derive(Clone,Copy)]
struct Extra {id:&'static str, cp:f64, k:f64, nu:f64, alpha:f64, cor:&'static str}
const EXTRAS:&[Extra]=&[
    Extra{id:"pla",cp:1800.,k:0.13,nu:0.35,alpha:68.,cor:"#66a8ed"},
    Extra{id:"petg",cp:1200.,k:0.20,nu:0.38,alpha:65.,cor:"#53bca3"},
    Extra{id:"petg-cf",cp:1100.,k:0.30,nu:0.35,alpha:40.,cor:"#566471"},
    Extra{id:"abs",cp:1300.,k:0.18,nu:0.35,alpha:85.,cor:"#c4a478"},
    Extra{id:"asa",cp:1300.,k:0.18,nu:0.35,alpha:85.,cor:"#b7b9c4"},
    Extra{id:"pc",cp:1200.,k:0.20,nu:0.37,alpha:65.,cor:"#a6d5df"},
    Extra{id:"nylon",cp:1700.,k:0.25,nu:0.39,alpha:90.,cor:"#e2d6b7"},
    Extra{id:"tpu",cp:1500.,k:0.20,nu:0.49,alpha:150.,cor:"#554780"},
    Extra{id:"aluminio",cp:896.,k:167.,nu:0.33,alpha:23.6,cor:"#b8c6d2"},
    Extra{id:"aco",cp:486.,k:51.,nu:0.29,alpha:12.,cor:"#78899c"},
    Extra{id:"aco4130",cp:477.,k:42.,nu:0.29,alpha:12.3,cor:"#687b92"},
    Extra{id:"inox304",cp:500.,k:16.,nu:0.29,alpha:17.2,cor:"#c8d1d9"},
    Extra{id:"fibra_vidro",cp:900.,k:0.30,nu:0.25,alpha:12.,cor:"#719c80"},
    Extra{id:"madeira",cp:1600.,k:0.13,nu:0.30,alpha:5.,cor:"#b88754"},
    Extra{id:"aco_ca50",cp:486.,k:50.,nu:0.29,alpha:12.,cor:"#667589"},
];
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preco {
    pub material:String, pub unidade:String, pub valor_brl:f64, pub regiao:String,
    pub referencia:String, pub fonte:String,
}
pub fn precos()->Vec<Preco> {
    let p=|m:&str,u:&str,v:f64,ref_:&str,url:&str|Preco{material:m.into(),unidade:u.into(),valor_brl:v,regiao:"PE".into(),referencia:ref_.into(),fonte:url.into()};
    vec![
        p("aco_ca50","kg",7.71,"2026-10","https://opic.exxata.com.br/sinapi/pe"),
        p("concreto_c25","m3",612.63,"2026-10","https://opic.exxata.com.br/sinapi/pe"),
        p("cimento_cp_ii","kg",0.98,"2026-11","https://buscadorsinapi.com.br/pe/insumo/1379-cimento-portland-composto-cp-ii-32"),
        p("brita_1","m3",108.35,"2026-11","https://orcacerto.app.br/preco/estado/pe/"),
    ]
}
pub fn biblioteca()->Value {
    let mut itens=Vec::new();
    for m in critic::materiais_base() {
        let x=EXTRAS.iter().find(|x|x.id==m.id);
        itens.push(json!({"id":m.id,"nome":m.nome,"name":m.nome,"e_mpa":m.e_mod_mpa,"yield_mpa":m.fy_mpa,"density_g_cm3":m.densidade_g_cm3,"densidade_kg_m3":m.densidade_g_cm3*1000.,
            "modulo_mpa":m.e_mod_mpa,"escoamento_mpa":m.fy_mpa,
            "calor_especifico_j_kgk":x.map(|v|v.cp),"condutividade_w_mk":x.map(|v|v.k),
            "poisson":x.map(|v|v.nu),"expansao_um_mk":x.map(|v|v.alpha),"cor":x.map(|v|v.cor),
            "precos":precos().into_iter().filter(|p|p.material==m.id).collect::<Vec<_>>(),
            "nota":"Propriedades nominais aproximadas; confirmar ficha técnica, temperatura e orientação."}));
    }
    itens.push(json!({"id":"concreto_c25","nome":"Concreto C25","densidade_kg_m3":2400,
        "modulo_mpa":null,"escoamento_mpa":null,"resistencia_compressao_mpa":25,
        "calor_especifico_j_kgk":880,"condutividade_w_mk":1.7,"poisson":null,"expansao_um_mk":null,
        "cor":"#a4a6a8","precos":precos().into_iter().filter(|p|p.material=="concreto_c25").collect::<Vec<_>>(),
        "nota":"Densidade e propriedades térmicas estimadas. Não habilita análise de concreto armado."}));
    for (id,nome,dens) in [("cimento_cp_ii","Cimento CP II (granel)",1440),("brita_1","Brita 1 (solta)",1500)] {
        itens.push(json!({"id":id,"nome":nome,"densidade_kg_m3":dens,"modulo_mpa":null,
            "escoamento_mpa":null,"calor_especifico_j_kgk":null,"condutividade_w_mk":null,
            "cor":"#a49b88","precos":precos().into_iter().filter(|p|p.material==id).collect::<Vec<_>>(),
            "nota":"Densidade aparente nominal para estimativa de quantidade. Confirmar com fornecedor."}));
    }
    json!({"materiais":itens,"precos_referencia":precos(),"fonte_precos":"Referências secundárias de tabelas SINAPI para PE; não incluem frete local.",
        "sinapi_oficial":"https://www.caixa.gov.br/poder-publico/modernizacao-gestao/sinapi/Paginas/default.aspx"})
}
pub fn obter(id:&str)->Option<Value> {
    let lib=biblioteca();lib["materiais"].as_array()?.iter().find(|m|m["id"].as_str()==Some(id)).cloned()
}
pub fn densidade_g_cm3(id:&str)->Option<f64> {
    match id.to_lowercase().as_str() {
        "concreto_c25"=>Some(2.4),"cimento_cp_ii"=>Some(1.44),"brita_1"=>Some(1.5),
        _=>crate::critic::material_info(id).ok().map(|m|m.densidade_g_cm3)
    }
}

// Acesso à tabela mecânica existente, sem duplicar propriedades.
mod critic {pub use crate::critic::MATERIAIS as LISTA; pub fn materiais_base()->&'static [crate::critic::MaterialInfo]{LISTA}}

#[cfg(test)] mod tests {use super::*;
    #[test] fn precos_nao_misturam_ligas(){assert!(obter("aco").unwrap()["precos"].as_array().unwrap().is_empty());assert_eq!(obter("aco_ca50").unwrap()["precos"][0]["unidade"],"kg");}
}
