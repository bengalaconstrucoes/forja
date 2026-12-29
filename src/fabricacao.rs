//! Desenhos ortográficos de arestas e lista de envelopes para fabricação.
use crate::geom::{self, Solid};
use serde_json::{json,Value};
use std::collections::BTreeMap;
use std::path::Path;

fn xml(s:&str)->String {s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;")}
fn csv(s:&str)->String {
    // Evita interpretação de fórmulas ao abrir em planilhas.
    let limpo=if s.trim_start().starts_with(['=','+','-','@','\t','\r']) {format!("'{s}")} else {s.into()};
    format!("\"{}\"",limpo.replace('"',"\"\""))
}
pub fn resumo(partes:&[Value])->Value {
    let rows:Vec<Value>=partes.iter().filter(|p|p["visible"].as_bool().unwrap_or(true)).map(|p|json!({
        "nome":p["name"],"forma":p["shape"],"envelope_xyz_mm":p["size"],"material":p["material"],
        "observacao":"Envelope global; conferir orientação, tolerâncias e sobremetal antes do corte"})).collect();
    json!({"pecas":rows,"tipo":"envelopes, sem compensação de ferramenta"})
}
pub fn tabela_csv(v:&Value)->String {
    let mut s="peca;forma;X_mm;Y_mm;Z_mm;material;observacao\n".to_string();
    for p in v["pecas"].as_array().into_iter().flatten() {
        let n=|i:usize|p["envelope_xyz_mm"][i].as_f64().map(|x|format!("{x:.3}")).unwrap_or_default();
        s.push_str(&format!("{};{};{};{};{};{};{}\n",csv(p["nome"].as_str().unwrap_or("")),csv(p["forma"].as_str().unwrap_or("")),n(0),n(1),n(2),csv(p["material"].as_str().unwrap_or("")),csv(p["observacao"].as_str().unwrap_or(""))));
    } s
}
type P=[i64;3];
fn chave(p:[f64;3])->P {p.map(|x|(x*100000.0).round() as i64)}
pub fn desenho(solidos:&[Solid],titulo:&str)->Result<String,String> {
    let tris=geom::triangulos(solidos);
    if tris.is_empty() {return Err("Sem geometria visível.".into());}
    let met=geom::metricas(&tris).ok_or("Sem limites geométricos.")?;
    let mut edges:BTreeMap<(P,P),Vec<[f64;3]>>=BTreeMap::new();
    for t in &tris {
        let n=geom::normalize(geom::cross(geom::sub(t.p[1],t.p[0]),geom::sub(t.p[2],t.p[0])));
        for i in 0..3 {
            let a=chave(t.p[i]);let b=chave(t.p[(i+1)%3]);
            let k=if a<b {(a,b)} else {(b,a)};
            edges.entry(k).or_default().push(n);
        }
    }
    let mut s=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1200\" height=\"460\" viewBox=\"0 0 1200 460\"><rect width=\"1200\" height=\"460\" fill=\"white\"/><g font-family=\"sans-serif\" fill=\"#17283d\"><text x=\"24\" y=\"30\" font-size=\"20\">{} — vistas ortográficas (mm)</text>",xml(titulo));
    for (panel,(a,b,nome)) in [(0,1,"Topo XY"),(0,2,"Frente XZ"),(1,2,"Lado YZ")].into_iter().enumerate() {
        let ox=panel as f64*400.0; let wa=met.max[a]-met.min[a];let hb=met.max[b]-met.min[b];
        let escala=(320.0/wa.max(1e-9)).min(250.0/hb.max(1e-9));
        let x0=ox+40.0+(320.0-wa*escala)/2.0; let y0=85.0+(250.0-hb*escala)/2.0;
        let proj=|p:P| (x0+(p[a] as f64/100000.0-met.min[a])*escala,y0+(met.max[b]-p[b] as f64/100000.0)*escala);
        s.push_str(&format!("<text x=\"{}\" y=\"65\" font-size=\"16\">{nome}</text>",ox+24.0));
        for ((p,q),ns) in &edges {
            let sharp=ns.len()!=2 || geom::dot(ns[0],ns[1])<0.999;
            if !sharp {continue;}
            let (x,y)=proj(*p);let (xx,yy)=proj(*q);
            s.push_str(&format!("<line x1=\"{x:.2}\" y1=\"{y:.2}\" x2=\"{xx:.2}\" y2=\"{yy:.2}\" stroke=\"#244e78\" stroke-width=\"0.8\"/>"));
        }
        let y=y0+hb*escala+15.0;let x1=x0+wa*escala;
        s.push_str(&format!("<path d=\"M{x0:.2},{y:.2} H{x1:.2} M{x0:.2},{} V{} M{x1:.2},{} V{}\" stroke=\"#b14e24\" fill=\"none\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"14\">{wa:.2} mm</text><text x=\"{}\" y=\"{}\" font-size=\"14\">Altura da vista {hb:.2} mm</text>",y-5.0,y+5.0,y-5.0,y+5.0,(x0+x1)/2.0,y+18.0,ox+24.0,420));
    }
    s.push_str("<text x=\"24\" y=\"446\" font-size=\"12\">Arestas projetadas, incluindo linhas ocultas. Conferir cotas de fabricação e tolerâncias.</text></g></svg>");
    Ok(s)
}
pub fn salvar(dir:&Path,solidos:&[Solid],titulo:&str,res:&Value)->Result<(),String> {
    std::fs::write(dir.join("envelopes_pecas.csv"),tabela_csv(res)).map_err(|e|e.to_string())?;
    std::fs::write(dir.join("vistas_cotadas.svg"),desenho(solidos,titulo)?).map_err(|e|e.to_string())?;
    let pasta=dir.join("desenhos_pecas");
    std::fs::create_dir_all(&pasta).map_err(|e|e.to_string())?;
    let mut indice="peca;arquivo\n".to_string();
    for (i,s) in solidos.iter().filter(|s|s.visible).enumerate() {
        let nome=format!("peca_{:04}.svg",i+1);
        let svg=desenho(std::slice::from_ref(s),&s.name)?;
        std::fs::write(pasta.join(&nome),svg).map_err(|e|e.to_string())?;
        indice.push_str(&format!("{};{}\n",csv(&s.name),csv(&nome)));
    }
    std::fs::write(pasta.join("indice.csv"),indice).map_err(|e|e.to_string())?;
    Ok(())
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn csv_protege_formula() {assert_eq!(csv("=1+1"),"\"'=1+1\"");}
    #[test] fn resumo_filtra_ocultas() {assert_eq!(resumo(&[json!({"name":"p","visible":false})])["pecas"].as_array().unwrap().len(),0);}
}
