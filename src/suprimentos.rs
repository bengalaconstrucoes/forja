//! Cotações informadas e pesquisa opcional de fornecedores via Brave Search.
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::io::Write;
use std::process::{Command,Stdio};

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(deny_unknown_fields)]
pub struct Suprimentos {
    pub local: Option<String>,
    #[serde(default)] pub cotacoes:Vec<Cotacao>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cotacao {
    pub item:String, pub fornecedor:String, pub unidade:String, pub moeda:String,
    pub preco_unitario:f64, pub frete_por_unidade:f64, pub data:String,
    pub url:Option<String>, pub disponivel:Option<bool>,
}
fn data_valida(s:&str)->bool {
    let v:Vec<&str>=s.split('-').collect();
    if v.len()!=3||v[0].len()!=4||v[1].len()!=2||v[2].len()!=2{return false;}
    let (Ok(y),Ok(m),Ok(d))=(v[0].parse::<u32>(),v[1].parse::<u32>(),v[2].parse::<u32>()) else{return false};
    let leap=y%4==0&&(y%100!=0||y%400==0);
    let dias=[31,if leap{29}else{28},31,30,31,30,31,31,30,31,30,31];
    y>=1970 && (1..=12).contains(&m) && d>=1 && d<=dias[(m-1) as usize]
}
pub fn comparar(s:&Suprimentos)->Value {
    let mut linhas=Vec::new(); let mut alertas=Vec::new();
    for c in &s.cotacoes {
        let ok=!c.item.trim().is_empty()&&!c.fornecedor.trim().is_empty()&&!c.unidade.trim().is_empty()
            && c.moeda.len()==3&&c.moeda.bytes().all(|b|b.is_ascii_uppercase())&&data_valida(&c.data)
            &&c.preco_unitario.is_finite()&&c.preco_unitario>=0.0&&c.frete_por_unidade.is_finite()&&c.frete_por_unidade>=0.0;
        if !ok {alertas.push(format!("Cotação inválida: {} / {}",c.item,c.fornecedor));continue;}
        let mut v=serde_json::to_value(c).unwrap_or(Value::Null);
        v["custo_unitario_com_frete"]=json!(c.preco_unitario+c.frete_por_unidade);
        linhas.push(v);
    }
    // Compara apenas itens com a mesma unidade e moeda. Disponibilidade desconhecida fica sinalizada.
    for i in 0..linhas.len() {
        let a=&linhas[i];
        let melhor=linhas.iter().filter(|b|b["item"]==a["item"]&&b["unidade"]==a["unidade"]&&b["moeda"]==a["moeda"]&&b["disponivel"]!=false)
            .filter_map(|b|b["custo_unitario_com_frete"].as_f64()).reduce(f64::min);
        let destaque=melhor.zip(a["custo_unitario_com_frete"].as_f64()).is_some_and(|(m,v)|(m-v).abs()<1e-9)&&a["disponivel"]!=false;
        linhas[i]["menor_custo_no_grupo"]=json!(destaque);
    }
    json!({"local":s.local,"cotacoes":linhas,"alerts":alertas,"nota":"Preços e disponibilidade são declarados. Confirme data, estoque e frete com o fornecedor."})
}

/// Estimativa por moeda para compras com item e unidade correspondentes.
pub fn orcamento(compras:&[crate::projeto::Compra], comparacao:&Value)->Value {
    let linhas=comparacao["cotacoes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut itens=Vec::new();let mut totais=std::collections::BTreeMap::<String,f64>::new();let mut pendentes=Vec::new();
    for c in compras {
        let mut grupos=std::collections::BTreeMap::<String,&Value>::new();
        for q in linhas.iter().filter(|q|q["item"].as_str()==Some(&c.item)&&q["unidade"].as_str()==Some(&c.unidade)&&q["disponivel"]!=false) {
            let (Some(m),Some(v))=(q["moeda"].as_str(),q["custo_unitario_com_frete"].as_f64()) else {continue;};
            if grupos.get(m).and_then(|x|x["custo_unitario_com_frete"].as_f64()).map_or(true,|old|v<old) {grupos.insert(m.into(),q);}
        }
        if grupos.len()!=1||!c.quantidade.is_finite()||c.quantidade<=0.0 {pendentes.push(c.item.clone());continue;}
        let (moeda,q)=grupos.into_iter().next().unwrap();
        let total=q["custo_unitario_com_frete"].as_f64().unwrap_or(0.0)*c.quantidade;
        *totais.entry(moeda.clone()).or_default()+=total;
        itens.push(json!({"item":c.item,"quantidade":c.quantidade,"moeda":moeda,"total":total,"cotacao":q}));
    }
    json!({"itens":itens,"totais_por_moeda":totais,"pendentes":pendentes,"nota":"Estimativa com cotações declaradas; confirme estoque, frete e impostos."})
}

/// Pesquisa explícita. A chave é enviada ao curl por stdin e nunca incluída na resposta.
pub fn buscar(consulta:&str,local:&str)->Result<Value,String> {
    if consulta.trim().is_empty()||consulta.len()>300||local.len()>150{return Err("Consulta inválida.".into());}
    let chave=std::env::var("BRAVE_SEARCH_API_KEY").map_err(|_|"Configure BRAVE_SEARCH_API_KEY para pesquisar fornecedores.")?;
    if chave.is_empty()||!chave.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){return Err("Chave de pesquisa inválida.".into());}
    let q=format!("{} {} fornecedor",consulta.trim(),local.trim());
    let mut p=Command::new("curl").args(["--silent","--show-error","--fail","--max-time","20","--max-filesize","2000000","--config","-","--get","--data-urlencode",&format!("q={q}"),"--data-urlencode","count=10","https://api.search.brave.com/res/v1/web/search"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_|"Não foi possível iniciar curl.")?;
    if let Some(mut stdin)=p.stdin.take(){stdin.write_all(format!("header = \"Accept: application/json\"\nheader = \"X-Subscription-Token: {chave}\"\n").as_bytes()).map_err(|_|"Falha ao enviar credencial.")?;}
    let r=p.wait_with_output().map_err(|_|"Falha na pesquisa.")?;
    if !r.status.success(){return Err("Pesquisa indisponível. Confira conexão e credencial.".into());}
    let v:Value=serde_json::from_slice(&r.stdout).map_err(|_|"Resposta de pesquisa inválida.")?;
    let fontes:Vec<Value>=v["web"]["results"].as_array().into_iter().flatten().filter(|r|r["url"].as_str().is_some_and(|u|u.starts_with("https://")))
        .map(|r|json!({"titulo":r["title"],"url":r["url"],"trecho":r["description"]})).collect();
    Ok(json!({"consulta":q,"fontes":fontes,"nota":"Resultados de busca. Preço e estoque precisam ser confirmados na fonte."}))
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn datas() {assert!(data_valida("2024-02-29"));assert!(!data_valida("2025-02-29"));assert!(!data_valida("2026-13-01"));}
    #[test] fn compara_unidades() {
        let s:Suprimentos=serde_json::from_value(json!({"cotacoes":[
            {"item":"a","fornecedor":"x","unidade":"m","moeda":"BRL","preco_unitario":3,"frete_por_unidade":1,"data":"2026-01-01"},
            {"item":"a","fornecedor":"y","unidade":"m","moeda":"BRL","preco_unitario":2,"frete_por_unidade":1,"data":"2026-01-02"}]})).unwrap();
        let r=comparar(&s); assert_eq!(r["cotacoes"][0]["menor_custo_no_grupo"],false);assert_eq!(r["cotacoes"][1]["menor_custo_no_grupo"],true);
    }
}
