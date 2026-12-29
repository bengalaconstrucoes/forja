//! Verificações dimensionais e modelos físicos preliminares de baixa ordem.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Engenharia {
    #[serde(default)] pub encaixes: Vec<Encaixe>,
    pub vibracao: Option<Vibracao>,
    pub fadiga: Option<Fadiga>,
    pub placa_termica: Option<PlacaTermica>,
    pub cavidade_fluido: Option<CavidadeFluido>,
    pub viga_fem: Option<VigaFem>,
    pub openfoam: Option<OpenFoam>,
    #[serde(default)] pub limites_parametros: std::collections::BTreeMap<String, [f64;2]>,
    #[serde(default)] pub bloquear_falhas: bool,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenFoam {
    pub parte:String, pub dominio_min_mm:[f64;3], pub dominio_max_mm:[f64;3],
    pub celulas:[usize;3], pub velocidade_m_s:f64, pub viscosidade_cinematica_m2_s:f64,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VigaFem {
    pub comprimento_m:f64, pub largura_m:f64, pub altura_m:f64, pub modulo_elasticidade_pa:f64,
    pub limite_escoamento_pa:f64, pub carga_distribuida_n_m:f64, pub carga_pontual_n:f64,
    pub apoio:String, pub elementos:Option<usize>, pub fator_minimo:Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Encaixe {
    pub parte: String,
    pub cavidade_xyz_mm: [f64;3],
    pub tolerancia_parte_mm: [f64;3],
    pub tolerancia_cavidade_mm: [f64;3],
    pub folga_por_lado_mm: [f64;3],
    pub alvo_geometria: Option<String>,
    pub folga_geometrica_min_mm: Option<f64>,
    pub parametros_cavidade: Option<[String;3]>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vibracao {
    pub massa_kg: f64, pub rigidez_n_m: f64, pub amortecimento_razao: f64,
    pub frequencia_hz: f64, pub forca_n: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fadiga {
    pub tensao_alternada_mpa: f64, pub tensao_media_mpa: f64,
    pub resistencia_fadiga_mpa: f64, pub resistencia_ultima_mpa: f64,
    pub fator_minimo: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacaTermica {
    pub largura_m: f64, pub altura_m: f64, pub condutividade_w_mk: f64,
    pub densidade_kg_m3: f64, pub calor_especifico_j_kgk: f64,
    pub fonte_w_m3: f64, pub borda_c: f64, pub inicial_c: f64,
    pub tempo_s: f64, pub grade: Option<usize>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CavidadeFluido {
    pub lado_m: f64, pub velocidade_tampa_m_s: f64, pub viscosidade_cinematica_m2_s: f64,
    pub passos: usize, pub grade: Option<usize>,
}
fn pos(x:f64)->bool { x.is_finite() && x>0.0 }
fn nao_neg(x:f64)->bool { x.is_finite() && x>=0.0 }
fn erro(s:&str)->Value { json!({"ok":false,"erro":s}) }

fn encaixe(e:&Encaixe, partes:&[Value])->Value {
    if !e.cavidade_xyz_mm.iter().copied().all(pos) || !e.tolerancia_parte_mm.iter().copied().all(nao_neg)
        || !e.tolerancia_cavidade_mm.iter().copied().all(nao_neg) || !e.folga_por_lado_mm.iter().copied().all(nao_neg) {
        return erro("Dimensões devem ser positivas e tolerâncias e folgas não negativas.");
    }
    let Some(p)=partes.iter().find(|p| p["name"].as_str()==Some(&e.parte)) else {return erro("Parte não encontrada.")};
    let Some(s)=p["size"].as_array() else {return erro("Dimensões da parte indisponíveis.")};
    if s.len()!=3 {return erro("Dimensões da parte inválidas.")}
    let mut eixos=Vec::new();
    let mut ok=true;
    for i in 0..3 {
        let Some(n)=s[i].as_f64().filter(|v| pos(*v)) else {return erro("Dimensão inválida da parte.")};
        let folga=e.cavidade_xyz_mm[i]-e.tolerancia_cavidade_mm[i]-n-e.tolerancia_parte_mm[i];
        let falta=(2.0*e.folga_por_lado_mm[i]-folga).max(0.0);
        ok &= falta<=1e-9;
        eixos.push(json!({"folga_total_pior_caso_mm":folga,"aumento_cavidade_sugerido_mm":falta}));
    }
    json!({"ok":ok,"parte":e.parte,"eixos_xyz":eixos,"metodo":"caixas alinhadas aos eixos; confirmar cavidade real"})
}
fn vibracao(v:&Vibracao)->Value {
    if !pos(v.massa_kg)||!pos(v.rigidez_n_m)||!nao_neg(v.amortecimento_razao)||!nao_neg(v.frequencia_hz)||!nao_neg(v.forca_n) {
        return erro("Parâmetros inválidos para sistema de um grau de liberdade.");
    }
    let wn=(v.rigidez_n_m/v.massa_kg).sqrt();
    let r=std::f64::consts::TAU*v.frequencia_hz/wn;
    let den=((1.0-r*r).powi(2)+(2.0*v.amortecimento_razao*r).powi(2)).sqrt();
    if den<1e-12 {return json!({"ok":false,"ressonancia":true,"erro":"Ressonância sem amortecimento no modelo ideal."})}
    json!({"ok":true,"frequencia_natural_hz":wn/std::f64::consts::TAU,"razao_frequencias":r,
        "amplificacao":1.0/den,"deslocamento_amplitude_m":v.forca_n/v.rigidez_n_m/den,
        "alerta_ressonancia":(r-1.0).abs()<0.15,"modelo":"massa-mola linear com excitação harmônica"})
}
fn fadiga(f:&Fadiga)->Value {
    let minimo=f.fator_minimo.unwrap_or(2.0);
    if !nao_neg(f.tensao_alternada_mpa)||!nao_neg(f.tensao_media_mpa)||!pos(f.resistencia_fadiga_mpa)||!pos(f.resistencia_ultima_mpa)||!pos(minimo) {
        return erro("Parâmetros inválidos para Goodman.");
    }
    let uso=f.tensao_alternada_mpa/f.resistencia_fadiga_mpa+f.tensao_media_mpa/f.resistencia_ultima_mpa;
    let fator=if uso>0.0 {Some(1.0/uso)} else {None};
    json!({"ok":uso<=1.0/minimo,"utilizacao_goodman":uso,"fator_estimado":fator,
        "fator_minimo":minimo,"modelo":"Goodman linear com tensões fornecidas; sem previsão de vida"})
}

/// Elementos de viga Euler-Bernoulli, seção retangular constante.
fn viga(v:&VigaFem)->Value {
    use nalgebra::{DMatrix,DVector,Matrix4,Vector4};
    let n=v.elementos.unwrap_or(12);
    if !(2..=40).contains(&n)||n%2!=0||!pos(v.comprimento_m)||!pos(v.largura_m)||!pos(v.altura_m)
        ||!pos(v.modulo_elasticidade_pa)||!pos(v.limite_escoamento_pa)||!v.carga_distribuida_n_m.is_finite()||!v.carga_pontual_n.is_finite()
        ||!matches!(v.apoio.as_str(),"engaste"|"biapoiada") {return erro("Parâmetros inválidos para viga FEM.");}
    let l=v.comprimento_m/n as f64; let inertia=v.largura_m*v.altura_m.powi(3)/12.0;
    let k=Matrix4::new(12.0,6.0*l,-12.0,6.0*l,6.0*l,4.0*l*l,-6.0*l,2.0*l*l,
        -12.0,-6.0*l,12.0,-6.0*l,6.0*l,2.0*l*l,-6.0*l,4.0*l*l)*(v.modulo_elasticidade_pa*inertia/l.powi(3));
    let q=v.carga_distribuida_n_m;
    let f=Vector4::new(q*l/2.0,q*l*l/12.0,q*l/2.0,-q*l*l/12.0);
    let nd=2*(n+1);let mut kg=DMatrix::<f64>::zeros(nd,nd);let mut fg=DVector::<f64>::zeros(nd);
    for e in 0..n {for i in 0..4 {fg[2*e+i]+=f[i];for j in 0..4 {kg[(2*e+i,2*e+j)]+=k[(i,j)];}}}
    let ponto=if v.apoio=="engaste" {2*n} else {n};fg[ponto]+=v.carga_pontual_n;
    let fixos=if v.apoio=="engaste" {vec![0,1]} else {vec![0,2*n]};
    let livres:Vec<usize>=(0..nd).filter(|i|!fixos.contains(i)).collect();
    let kr=DMatrix::from_fn(livres.len(),livres.len(),|i,j|kg[(livres[i],livres[j])]);
    let fr=DVector::from_fn(livres.len(),|i,_|fg[livres[i]]);
    let Some(ur)=kr.lu().solve(&fr) else {return erro("Matriz singular.");};
    let mut u=DVector::<f64>::zeros(nd);for (i,d) in livres.iter().enumerate(){u[*d]=ur[i];}
    let mut momento=0.0f64;
    for e in 0..n {
        let ue=Vector4::new(u[2*e],u[2*e+1],u[2*e+2],u[2*e+3]);let re=k*ue-f;
        let m=|x:f64| -re[1]+re[0]*x+q*x*x/2.0;
        momento=momento.max(m(0.0).abs()).max(m(l).abs());
        if q.abs()>1e-15 {let x=-re[0]/q;if x>0.0&&x<l {momento=momento.max(m(x).abs());}}
    }
    let tensao=momento*v.altura_m/2.0/inertia;
    let deslocamento=(0..=n).map(|i|u[2*i].abs()).fold(0.0,f64::max);
    let minimo=v.fator_minimo.unwrap_or(2.0);
    if !tensao.is_finite()||!deslocamento.is_finite()||!pos(minimo){return erro("Solução FEM ou fator mínimo inválido.");}
    json!({"ok":tensao==0.0||v.limite_escoamento_pa/tensao>=minimo,"modelo":"viga Euler-Bernoulli linear 1D; carga pontual na ponta ou centro",
        "deslocamento_max_nodal_m":deslocamento,"momento_max_n_m":momento,"tensao_max_pa":tensao,
        "fator_escoamento":if tensao>0.0 {Some(v.limite_escoamento_pa/tensao)} else {None},
        "nos":(0..=n).map(|i|json!({"x_m":i as f64*l,"deslocamento_m":u[2*i],"rotacao_rad":u[2*i+1]})).collect::<Vec<_>>()})
}

/// Difusão 2D explícita em placa retangular com bordas isotérmicas.
fn placa(s:&PlacaTermica)->Value {
    let n=s.grade.unwrap_or(25);
    if !(5..=48).contains(&n)||!pos(s.largura_m)||!pos(s.altura_m)||!pos(s.condutividade_w_mk)||!pos(s.densidade_kg_m3)
        ||!pos(s.calor_especifico_j_kgk)||!pos(s.tempo_s)||!s.fonte_w_m3.is_finite()||!s.borda_c.is_finite()||!s.inicial_c.is_finite() {
        return erro("Parâmetros inválidos para a placa térmica.");
    }
    let dx=s.largura_m/(n-1) as f64; let dy=s.altura_m/(n-1) as f64;
    let alfa=s.condutividade_w_mk/(s.densidade_kg_m3*s.calor_especifico_j_kgk);
    let dtmax=0.45/(alfa*(1.0/(dx*dx)+1.0/(dy*dy)));
    let passos=(s.tempo_s/dtmax).ceil().max(1.0) as usize;
    if passos>20000 {return erro("Passos térmicos excedem 20000; reduza a grade ou o intervalo.")}
    let dt=s.tempo_s/passos as f64;
    let mut t=vec![s.inicial_c;n*n]; let mut next=t.clone();
    for y in 0..n {for x in 0..n {if x==0||y==0||x==n-1||y==n-1 {t[y*n+x]=s.borda_c;next[y*n+x]=s.borda_c;}}}
    for _ in 0..passos {
        for y in 1..n-1 {for x in 1..n-1 {
            let i=y*n+x;
            next[i]=t[i]+dt*(alfa*((t[i-1]-2.0*t[i]+t[i+1])/(dx*dx)+(t[i-n]-2.0*t[i]+t[i+n])/(dy*dy))
                +s.fonte_w_m3/(s.densidade_kg_m3*s.calor_especifico_j_kgk));
        }}
        std::mem::swap(&mut t,&mut next);
    }
    if t.iter().any(|v| !v.is_finite()) {return erro("Instabilidade numérica térmica.")}
    let max=t.iter().copied().fold(f64::NEG_INFINITY,f64::max);
    json!({"ok":true,"max_c":max,"min_c":t.iter().copied().fold(f64::INFINITY,f64::min),
        "passos":passos,"modelo":"difusão 2D em placa retangular com bordas fixas",
        "campo":{"nx":n,"ny":n,"dx":dx,"dy":dy,"temperature_c":t}})
}

/// Cavidade com tampa móvel, formulação função de corrente/vorticidade.
/// Modelo didático 2D laminar, sem geometria arbitrária.
fn fluido(s:&CavidadeFluido)->Value {
    let n=s.grade.unwrap_or(25);
    if !(9..=49).contains(&n)||!(1..=500).contains(&s.passos)||!pos(s.lado_m)||!pos(s.velocidade_tampa_m_s)||!pos(s.viscosidade_cinematica_m2_s) {
        return erro("Parâmetros inválidos para cavidade 2D.");
    }
    let re=s.velocidade_tampa_m_s*s.lado_m/s.viscosidade_cinematica_m2_s;
    if re>100.0 {return erro("Solucionador de cavidade limitado a Reynolds <= 100.")}
    let h=s.lado_m/(n-1) as f64; let h2=h*h; let nu=s.viscosidade_cinematica_m2_s;
    let dt=(0.18*h2/nu).min(0.15*h/s.velocidade_tampa_m_s);
    let mut psi=vec![0.0;n*n]; let mut omega=psi.clone(); let mut tmp=psi.clone();
    let mut u=psi.clone(); let mut v=psi.clone();
    for _ in 0..s.passos {
        for _ in 0..60 {
            for y in 1..n-1 {for x in 1..n-1 {let i=y*n+x;
                tmp[i]=0.25*(psi[i-1]+psi[i+1]+psi[i-n]+psi[i+n]+h2*omega[i]);
            }}
            std::mem::swap(&mut psi,&mut tmp);
        }
        for x in 1..n-1 {
            omega[x]=-2.0*psi[n+x]/h2;
            let i=(n-1)*n+x; omega[i]=-2.0*psi[i-n]/h2-2.0*s.velocidade_tampa_m_s/h;
        }
        for y in 1..n-1 {let i=y*n;omega[i]=-2.0*psi[i+1]/h2;omega[i+n-1]=-2.0*psi[i+n-2]/h2;}
        for y in 1..n-1 {for x in 1..n-1 {let i=y*n+x;
            u[i]=(psi[i+n]-psi[i-n])/(2.0*h); v[i]=-(psi[i+1]-psi[i-1])/(2.0*h);
            let wx=(omega[i+1]-omega[i-1])/(2.0*h); let wy=(omega[i+n]-omega[i-n])/(2.0*h);
            let lap=(omega[i-1]+omega[i+1]+omega[i-n]+omega[i+n]-4.0*omega[i])/h2;
            tmp[i]=omega[i]+dt*(nu*lap-u[i]*wx-v[i]*wy);
        }}
        for y in 1..n-1 {for x in 1..n-1 {let i=y*n+x;omega[i]=tmp[i];}}
        if omega.iter().any(|x| !x.is_finite()) {return erro("Instabilidade numérica no fluido.")}
    }
    let mut residual=0.0f64;
    for y in 1..n-1 {for x in 1..n-1 {let i=y*n+x;
        residual=residual.max(((psi[i-1]+psi[i+1]+psi[i-n]+psi[i+n]-4.0*psi[i])/h2+omega[i]).abs());
    }}
    json!({"ok":true,"reynolds":re,"tempo_s":dt*s.passos as f64,"residuo_poisson":residual,
        "modelo":"cavidade 2D laminar com tampa móvel; resultado transiente, sem validação de malha",
        "campo":{"nx":n,"ny":n,"dx":h,"dy":h,"u_m_s":u,"v_m_s":v,"vorticidade_s_1":omega}})
}

pub fn analisar(cfg:&Engenharia, partes:&[Value], res:&crate::scene::SceneResult, colisoes:&[Value])->Value {
    let encaixes:Vec<Value>=cfg.encaixes.iter().map(|e| {
        let mut r=encaixe(e,partes);
        if let Some(alvo)=&e.alvo_geometria {
            let min=e.folga_geometrica_min_mm.unwrap_or(0.0);
            let a=res.solids.iter().find(|s|s.visible&&s.name==e.parte);
            let b=res.solids.iter().find(|s|s.visible&&s.name==*alvo);
            match (a,b) {
                (Some(a),Some(b)) if a.name!=b.name && nao_neg(min) => {
                    let tris=|s:&crate::geom::Solid|crate::geom::triangulos(std::slice::from_ref(s)).iter().map(|t|t.p).collect::<Vec<_>>();
                    let d=crate::critic::dist_min(&tris(a),&tris(b));
                    let colide=colisoes.iter().any(|c| (c["a"]==e.parte&&c["b"]==*alvo)||(c["b"]==e.parte&&c["a"]==*alvo));
                    r["geometria"]=json!({"alvo":alvo,"distancia_estimada_mm":if d.is_finite(){Some(d)}else{None},"sobreposicao":colide,"minimo_mm":min});
                    if colide||!d.is_finite()||d+1e-6<min {r["ok"]=json!(false);}
                }
                _ => {r["ok"]=json!(false);r["erro"]=json!("Alvo geométrico inválido.");}
            }
        }
        r
    }).collect();
    let vib=cfg.vibracao.as_ref().map(vibracao);
    let fad=cfg.fadiga.as_ref().map(fadiga);
    let term=cfg.placa_termica.as_ref().map(placa);
    let flu=cfg.cavidade_fluido.as_ref().map(fluido);
    let fem=cfg.viga_fem.as_ref().map(viga);
    let mut alertas=Vec::new();
    for e in &encaixes {if e["ok"]!=true {alertas.push(format!("Encaixe {} requer revisão",e["parte"].as_str().unwrap_or("?")));}}
    for (nome,v) in [("vibração",&vib),("fadiga",&fad),("placa térmica",&term),("fluido",&flu),("viga FEM",&fem)] {
        if let Some(v)=v {if v["ok"]!=true {alertas.push(format!("{nome}: {}",v["erro"].as_str().unwrap_or("critério não atendido")));}}
    }
    if vib.as_ref().is_some_and(|v| v["alerta_ressonancia"]==true) {alertas.push("Frequência próxima da ressonância".into());}
    json!({"encaixes":encaixes,"vibracao":vib,"fadiga":fad,"placa_termica":term,"cavidade_fluido":flu,"viga_fem":fem,
        "alerts":alertas,"ok":alertas.is_empty(),"bloquear":cfg.bloquear_falhas && !alertas.is_empty()})
}

pub fn validar_parametros(cfg:&Engenharia, params:Option<&std::collections::BTreeMap<String,Value>>, r:&mut Value) {
    let mut limites=Vec::new();
    for (nome,[min,max]) in &cfg.limites_parametros {
        let valor=params.and_then(|p|p.get(nome)).and_then(Value::as_f64);
        let ok=min.is_finite()&&max.is_finite()&&min<=max&&valor.is_some_and(|v|v>=*min&&v<=*max);
        limites.push(json!({"parametro":nome,"valor":valor,"min":min,"max":max,"ok":ok}));
        if !ok {
            if let Some(a)=r["alerts"].as_array_mut(){a.push(json!(format!("Parâmetro fora do limite ou ausente: {nome}")));}
            r["ok"]=json!(false);r["bloquear"]=json!(cfg.bloquear_falhas);
        }
    }
    r["limites_parametros"]=json!(limites);
}

/// Exporta campos em VTK legado para visualização em ParaView.
pub fn salvar_campos(dir:&std::path::Path,r:&Value)->Result<Vec<String>,String> {
    let mut arquivos=Vec::new();
    for (modelo,nome) in [("placa_termica","placa_termica.vtk"),("cavidade_fluido","cavidade_fluido.vtk")] {
        let c=&r[modelo]["campo"];
        let (Some(nx),Some(ny),Some(dx),Some(dy))=(c["nx"].as_u64(),c["ny"].as_u64(),c["dx"].as_f64(),c["dy"].as_f64()) else {continue;};
        let n=(nx*ny) as usize;
        let mut s=format!("# vtk DataFile Version 3.0\nForja {modelo}\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS {nx} {ny} 1\nORIGIN 0 0 0\nSPACING {dx} {dy} 1\nPOINT_DATA {n}\n");
        let mut valido=true;
        for campo in ["temperature_c","vorticidade_s_1"] {
            if let Some(a)=c[campo].as_array() {
                if a.len()!=n {valido=false;break;}
                s.push_str(&format!("SCALARS {campo} double 1\nLOOKUP_TABLE default\n"));
                for v in a {s.push_str(&format!("{}\n",v.as_f64().unwrap_or(0.0)));}
            }
        }
        if let (Some(u),Some(v))=(c["u_m_s"].as_array(),c["v_m_s"].as_array()) {
            if u.len()!=n||v.len()!=n {valido=false;} else {
                s.push_str("VECTORS velocidade double\n");
                for (a,b) in u.iter().zip(v) {s.push_str(&format!("{} {} 0\n",a.as_f64().unwrap_or(0.0),b.as_f64().unwrap_or(0.0)));}
            }
        }
        if !valido {return Err("Campo numérico com tamanho inválido.".into());}
        let p=dir.join(nome);std::fs::write(&p,s).map_err(|e|e.to_string())?;arquivos.push(p.to_string_lossy().into_owned());
    }
    Ok(arquivos)
}

/// Corrige apenas parâmetros numéricos explicitamente limitados. A cena original é preservada.
pub fn corrigir(raw:&mut Value)->Result<Vec<Value>,String> {
    let cena_inicial=crate::scene::interpretar_cena(&raw.to_string())?;
    let cfg=cena_inicial.engenharia.ok_or("Declare engenharia na cena.")?;
    let mut mudancas=Vec::new();
    for (nome,[min,max]) in &cfg.limites_parametros {
        if !min.is_finite()||!max.is_finite()||min>max {return Err(format!("Limite inválido: {nome}"));}
        let v=raw.get("params").and_then(|p|p.get(nome)).and_then(Value::as_f64)
            .ok_or_else(||format!("Parâmetro numérico ausente: {nome}"))?;
        let novo=v.clamp(*min,*max);
        if novo!=v {mudancas.push(json!({"parametro":nome,"antes":v,"depois":novo}));raw["params"][nome]=json!(novo);}
    }
    if cfg.encaixes.iter().any(|e|e.parametros_cavidade.is_some()) {
        let cena=crate::scene::interpretar_cena(&raw.to_string())?;
        let res=crate::scene::avaliar(&cena)?;
        let (rel,_)=crate::report::montar(&cena,&res);
        for (i,e) in cfg.encaixes.iter().enumerate() {
            let Some(nomes)=&e.parametros_cavidade else {continue};
            for (eixo,nome) in nomes.iter().enumerate() {
                // Só altera ligações diretas e parâmetros com limites declarados.
                if raw["engenharia"]["encaixes"][i]["cavidade_xyz_mm"][eixo].as_str()!=Some(&format!("${nome}")) {continue;}
                let Some([_,max])=cfg.limites_parametros.get(nome) else {continue};
                let falta=rel["engenharia"]["encaixes"][i]["eixos_xyz"][eixo]["aumento_cavidade_sugerido_mm"].as_f64().unwrap_or(0.0);
                let Some(atual)=raw["params"][nome].as_f64() else {continue};
                let novo=(atual+falta).min(*max);
                if falta>1e-9 && novo>atual {raw["params"][nome]=json!(novo);mudancas.push(json!({"parametro":nome,"antes":atual,"depois":novo,"motivo":"folga dimensional"}));}
            }
        }
    }
    Ok(mudancas)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn tolerancia_pior_caso() {
        let e=Encaixe{parte:"p".into(),cavidade_xyz_mm:[11.0;3],tolerancia_parte_mm:[0.2;3],tolerancia_cavidade_mm:[0.3;3],folga_por_lado_mm:[0.3;3],alvo_geometria:None,folga_geometrica_min_mm:None,parametros_cavidade:None};
        let r=encaixe(&e,&[json!({"name":"p","size":[10,10,10]})]);
        assert_eq!(r["ok"],false);
        assert!((r["eixos_xyz"][0]["aumento_cavidade_sugerido_mm"].as_f64().unwrap()-0.1).abs()<1e-8);
    }
    #[test] fn vibracao_e_goodman() {
        let v=vibracao(&Vibracao{massa_kg:1.0,rigidez_n_m:100.0,amortecimento_razao:0.1,frequencia_hz:0.0,forca_n:10.0});
        assert!((v["deslocamento_amplitude_m"].as_f64().unwrap()-0.1).abs()<1e-8);
        let f=fadiga(&Fadiga{tensao_alternada_mpa:20.0,tensao_media_mpa:20.0,resistencia_fadiga_mpa:100.0,resistencia_ultima_mpa:200.0,fator_minimo:Some(2.0)});
        assert_eq!(f["ok"],true);
    }
    #[test] fn placa_sem_fonte_e_cavidade() {
        let p=placa(&PlacaTermica{largura_m:1.0,altura_m:1.0,condutividade_w_mk:1.0,densidade_kg_m3:1.0,calor_especifico_j_kgk:1.0,fonte_w_m3:0.0,borda_c:20.0,inicial_c:20.0,tempo_s:0.1,grade:Some(9)});
        assert_eq!(p["ok"],true); assert_eq!(p["max_c"],20.0);
        let f=fluido(&CavidadeFluido{lado_m:1.0,velocidade_tampa_m_s:1.0,viscosidade_cinematica_m2_s:0.1,passos:3,grade:Some(9)});
        assert_eq!(f["ok"],true); assert_eq!(f["reynolds"],10.0);
    }
    #[test] fn viga_engastada_carga_ponta() {
        let v=VigaFem{comprimento_m:1.0,largura_m:0.1,altura_m:0.1,modulo_elasticidade_pa:1e9,
            limite_escoamento_pa:1e8,carga_distribuida_n_m:0.0,carga_pontual_n:100.0,
            apoio:"engaste".into(),elementos:Some(4),fator_minimo:None};
        let r=viga(&v); let esperado=100.0/(3.0*1e9*(0.1f64*0.1f64.powi(3)/12.0));
        assert!((r["deslocamento_max_nodal_m"].as_f64().unwrap()-esperado).abs()<1e-9);
    }
    #[test] fn corrige_folga_com_parametro_limitado() {
        let mut cena=json!({"params":{"cx":10.1,"cy":10.1,"cz":10.1},
            "parts":[{"name":"p","shape":"box","size":[10,10,10]}],
            "engenharia":{"limites_parametros":{"cx":[10,12],"cy":[10,12],"cz":[10,12]},
            "encaixes":[{"parte":"p","cavidade_xyz_mm":["$cx","$cy","$cz"],
            "parametros_cavidade":["cx","cy","cz"],"tolerancia_parte_mm":[0.1,0.1,0.1],
            "tolerancia_cavidade_mm":[0.1,0.1,0.1],"folga_por_lado_mm":[0.2,0.2,0.2]}]}});
        let mudancas=corrigir(&mut cena).unwrap();
        assert_eq!(mudancas.len(),3);
        assert!((cena["params"]["cx"].as_f64().unwrap()-10.6).abs()<1e-6);
    }
}
