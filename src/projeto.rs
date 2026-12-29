//! Dossiê de fabricação a partir de requisitos e instruções fornecidos na cena.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ProjetoSpec {
    pub objetivo: String,
    #[serde(default)] pub narracao: bool,
    pub contexto: Option<String>,
    #[serde(default)] pub entradas: Vec<Entrada>,
    #[serde(default)] pub requisitos: Vec<Requisito>,
    #[serde(default)] pub compras: Vec<Compra>,
    #[serde(default)] pub etapas: Vec<Etapa>,
    #[serde(default)] pub revisoes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entrada {
    pub nome: String,
    pub valor: Option<String>,
    pub fonte: Option<String>,
    #[serde(default)] pub confirmado: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requisito {
    pub descricao: String,
    /// Limite externo da caixa da cena, em X/Y/Z. Não verifica cavidades.
    pub limite_xyz_mm: Option<[f64; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compra {
    pub item: String,
    pub quantidade: f64,
    pub unidade: String,
    pub especificacao: String,
    pub fonte: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Etapa {
    pub titulo: String,
    pub instrucao: String,
    pub verificacao: Option<String>,
    #[serde(default)] pub partes: Vec<String>,
}

fn medida_valida(v: &[f64; 3]) -> bool { v.iter().all(|x| x.is_finite() && *x > 0.0) }

pub fn avaliar(p: &ProjetoSpec, rel: &Value) -> Value {
    let tamanho: Option<[f64; 3]> = (|| {
        let a = rel["total"]["size"].as_array()?;
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
    })();
    let mut pendencias = Vec::<String>::new();
    let mut requisitos = Vec::new();
    if p.objetivo.trim().is_empty() { pendencias.push("Definir o objetivo do projeto".into()); }
    for entrada in &p.entradas {
        if !entrada.confirmado || entrada.valor.as_deref().unwrap_or("").trim().is_empty() {
            pendencias.push(format!("Confirmar dado de entrada: {}", entrada.nome));
        }
    }
    if p.requisitos.is_empty() { pendencias.push("Definir requisitos e critérios de aceitação".into()); }
    for r in &p.requisitos {
        let status = match (r.limite_xyz_mm, tamanho) {
            (Some(l), Some(t)) if medida_valida(&l) && medida_valida(&t) => {
                if (0..3).all(|i| t[i] <= l[i]) { "dentro_do_limite" } else { "fora_do_limite" }
            }
            _ => "revisao_manual",
        };
        if status != "dentro_do_limite" { pendencias.push(format!("Verificar: {}", r.descricao)); }
        requisitos.push(json!({"descricao":r.descricao,"limite_xyz_mm":r.limite_xyz_mm,"status":status}));
    }
    for c in &p.compras {
        if !c.quantidade.is_finite() || c.quantidade <= 0.0 || c.item.trim().is_empty() || c.especificacao.trim().is_empty() {
            pendencias.push(format!("Completar dados de compra: {}", c.item));
        }
    }
    if p.compras.is_empty() { pendencias.push("Confirmar materiais e itens de compra".into()); }
    if p.etapas.is_empty() { pendencias.push("Escrever etapas de montagem".into()); }
    for e in &p.etapas {
        if e.titulo.trim().is_empty() || e.instrucao.trim().is_empty() || e.verificacao.as_deref().unwrap_or("").trim().is_empty() {
            pendencias.push(format!("Completar instrução e verificação: {}", e.titulo));
        }
        for nome in &e.partes {
            if !rel["parts"].as_array().into_iter().flatten().any(|v| v["name"].as_str() == Some(nome)) {
                pendencias.push(format!("Peça não encontrada na etapa {}: {nome}", e.titulo));
            }
        }
    }
    pendencias.extend(p.revisoes.iter().cloned());
    if rel["blocked"].as_bool().unwrap_or(false) { pendencias.push("Corrigir bloqueio do crítico geométrico".into()); }
    json!({"objetivo":p.objetivo,"contexto":p.contexto,"entradas":p.entradas,"requisitos":requisitos,"compras":p.compras,"etapas":p.etapas,
        "pendencias":pendencias,"aprovacao_fisica":"não verificada","tamanho_xyz_mm":tamanho})
}

pub fn markdown(d: &Value) -> String {
    let mut s = format!("# Projeto\n\n{}\n\n## Requisitos\n\n", d["objetivo"].as_str().unwrap_or(""));
    if let Some(c) = d["contexto"].as_str() { s.push_str(&format!("Contexto: {c}\n\n")); }
    for e in d["entradas"].as_array().into_iter().flatten() {
        s.push_str(&format!("- Dado {}: {} ({})\n", e["nome"].as_str().unwrap_or(""),
            e["valor"].as_str().unwrap_or("pendente"), if e["confirmado"] == true { "confirmado" } else { "a confirmar" }));
    }
    for r in d["requisitos"].as_array().into_iter().flatten() {
        s.push_str(&format!("- {} — {}\n", r["descricao"].as_str().unwrap_or(""), r["status"].as_str().unwrap_or("")));
    }
    s.push_str("\n## Compras\n\n");
    for c in d["compras"].as_array().into_iter().flatten() {
        s.push_str(&format!("- {} {} — {}: {}", c["quantidade"], c["unidade"].as_str().unwrap_or(""), c["item"].as_str().unwrap_or(""), c["especificacao"].as_str().unwrap_or("")));
        if let Some(f) = c["fonte"].as_str() { s.push_str(&format!(" ({f})")); }
        s.push('\n');
    }
    s.push_str("\n## Montagem\n\n");
    for (i,e) in d["etapas"].as_array().into_iter().flatten().enumerate() {
        s.push_str(&format!("### {}. {}\n\n{}\n\nVerificação: {}\n\n", i+1, e["titulo"].as_str().unwrap_or(""), e["instrucao"].as_str().unwrap_or(""), e["verificacao"].as_str().unwrap_or("pendente")));
    }
    s.push_str("## Pendências e revisão física\n\nA aprovação física requer inspeção e testes adequados ao uso.\n\n");
    for p in d["pendencias"].as_array().into_iter().flatten() { s.push_str(&format!("- {}\n", p.as_str().unwrap_or(""))); }
    s
}

fn executar_ffmpeg(dir: &Path, args: &[&str]) -> Result<(), String> {
    let r = Command::new("ffmpeg").current_dir(dir).args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args).output().map_err(|e| format!("ffmpeg indisponível: {e}"))?;
    if r.status.success() { Ok(()) } else { Err(format!("ffmpeg: {}", String::from_utf8_lossy(&r.stderr))) }
}

fn fonte() -> Option<PathBuf> {
    let mut caminhos: Vec<PathBuf> = std::env::var_os("FORJA_FONT").map(PathBuf::from).into_iter().collect();
    caminhos.extend([r"C:\Windows\Fonts\arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"].map(PathBuf::from));
    caminhos.into_iter().find(|p| p.is_file())
}

fn quebrar(texto: &str, largura: usize) -> String {
    let mut linhas = Vec::new();
    for par in texto.lines() {
        let mut linha = String::new();
        for palavra in par.split_whitespace() {
            if !linha.is_empty() && linha.chars().count() + palavra.chars().count() > largura {
                linhas.push(std::mem::take(&mut linha));
            }
            if !linha.is_empty() { linha.push(' '); }
            linha.push_str(palavra);
        }
        linhas.push(linha);
    }
    linhas.join("\n")
}

/// Gera slides narrativos em MP4. Texto longo é paginado para permanecer legível.
fn video(d: &Value, dir: &Path, previa: Option<&Path>, cena: &crate::scene::Scene) -> Result<(), String> {
    let tmp = dir.join("video_tmp");
    std::fs::create_dir(&tmp).map_err(|e| e.to_string())?;
    let resultado = (|| {
        let font = fonte().ok_or("Fonte não encontrada. Configure FORJA_FONT com uma fonte TTF.")?;
        std::fs::copy(font, tmp.join("font.ttf")).map_err(|e| e.to_string())?;
        let mut paginas: Vec<(String, Option<String>)> = vec![(format!("FORJA | Projeto\n\n{}", d["objetivo"].as_str().unwrap_or("")), None)];
        let compras: Vec<String> = d["compras"].as_array().into_iter().flatten().map(|c| format!("{} {} de {} — {}", c["quantidade"], c["unidade"].as_str().unwrap_or(""), c["item"].as_str().unwrap_or(""), c["especificacao"].as_str().unwrap_or(""))).collect();
        if !compras.is_empty() { paginas.push((format!("O que comprar\n\n{}", compras.join("\n")), None)); }
        let res = if cena.projeto.as_ref().is_some_and(|p| p.etapas.iter().any(|e| !e.partes.is_empty())) {
            Some(crate::scene::avaliar(cena)?)
        } else { None };
        for (i,e) in d["etapas"].as_array().into_iter().flatten().enumerate() {
            let nomes: Vec<&str> = e["partes"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
            let mut img = None;
            if let Some(r) = res.as_ref().filter(|_| !nomes.is_empty()) {
                let solidos: Vec<_> = r.solids.iter().filter(|s| nomes.contains(&s.name.as_str())).cloned().collect();
                let tris = crate::geom::triangulos(&solidos);
                if !tris.is_empty() {
                    let rgb = crate::render::renderizar_tris(&tris, "iso", 400, 400)?;
                    let nome = format!("pecas{i}.png");
                    crate::render::salvar_png(&tmp.join(&nome), 400, 400, &rgb)?;
                    img = Some(nome);
                }
            }
            paginas.push((format!("Etapa {} — {}\n\n{}\nVerifique: {}", i+1, e["titulo"].as_str().unwrap_or(""), e["instrucao"].as_str().unwrap_or(""), e["verificacao"].as_str().unwrap_or("pendente")), img));
        }
        let pend: Vec<String> = d["pendencias"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        paginas.push((format!("Revisão antes do uso\n\n{}", if pend.is_empty() { "Faça inspeção e testes físicos adequados ao uso.".into() } else { pend.join("\n") }), None));
        let mut slides = Vec::new();
        for (pagina, imagem) in paginas {
            let texto = quebrar(&pagina, if imagem.is_some() { 32 } else { 58 });
            let linhas: Vec<&str> = texto.lines().collect();
            for grupo in linhas.chunks(10) { slides.push((grupo.join("\n"), imagem.clone())); }
        }
        if slides.len() > 200 { return Err("Vídeo excede 200 páginas".into()); }
        let mut nomes = Vec::new();
        for (i, (slide, imagem)) in slides.iter().enumerate() {
            let txt = format!("slide{i}.txt");
            let png = format!("slide{i}.png");
            std::fs::write(tmp.join(&txt), slide).map_err(|e| e.to_string())?;
            if let Some(img) = imagem {
                let filtro = format!("pad=960:540:10:70:color=0x142333,drawtext=fontfile=font.ttf:textfile={txt}:expansion=none:fontcolor=white:fontsize=22:line_spacing=8:x=435:y=50");
                executar_ffmpeg(&tmp, &["-i", img, "-vf", &filtro, "-frames:v", "1", "-threads", "1", &png])?;
            } else {
                let filtro = format!("drawtext=fontfile=font.ttf:textfile={txt}:expansion=none:fontcolor=white:fontsize=25:line_spacing=10:x=50:y=50");
                executar_ffmpeg(&tmp, &["-f", "lavfi", "-i", "color=c=0x142333:s=960x540", "-vf", &filtro, "-frames:v", "1", "-threads", "1", &png])?;
            }
            nomes.push(png);
        }
        if let Some(p) = previa.filter(|p| p.is_file()) {
            std::fs::copy(p, tmp.join("previa.png")).map_err(|e| e.to_string())?;
            executar_ffmpeg(&tmp, &["-i", "previa.png", "-vf", "scale=940:520:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2:color=0x142333", "-frames:v", "1", "-threads", "1", "visao.png"])?;
            nomes.insert(1.min(nomes.len()), "visao.png".into());
        }
        let mut lista = String::new();
        for n in &nomes { lista.push_str(&format!("file '{n}'\nduration 7\n")); }
        if let Some(n) = nomes.last() { lista.push_str(&format!("file '{n}'\n")); }
        std::fs::write(tmp.join("lista.txt"), lista).map_err(|e| e.to_string())?;
        executar_ffmpeg(&tmp, &["-f", "concat", "-safe", "0", "-i", "lista.txt", "-vf", "fps=25,format=yuv420p", "-c:v", "libx264", "-preset", "fast", "-movflags", "+faststart", "video.mp4"])?;
        std::fs::copy(tmp.join("video.mp4"), dir.join("montagem.mp4")).map_err(|e| e.to_string())?;
        Ok(())
    })();
    // A pasta é criada exclusivamente por esta função dentro do pacote novo.
    let _ = std::fs::remove_dir_all(&tmp);
    resultado
}

pub fn gerar(cena: &crate::scene::Scene, pasta: &Path, com_video: bool) -> Result<Value, String> {
    let spec = cena.projeto.as_ref().ok_or("Inclua o campo projeto na cena antes de gerar o pacote.")?;
    // Nunca sobrescreve um pacote anterior.
    std::fs::create_dir(pasta).map_err(|e| format!("Não consegui criar {} (use uma pasta nova): {e}", pasta.display()))?;
    let mut estado = crate::server::Estado::novo(cena.clone(), None, pasta.join("arquivos"), true, 640, 480);
    let rel = crate::server::processar(&mut estado);
    if !rel["ok"].as_bool().unwrap_or(false) {
        return Err(format!("Falha ao avaliar a cena: {}", rel["erro"]));
    }
    let d = avaliar(spec, &rel);
    let gravar = |nome: &str, dados: String| std::fs::write(pasta.join(nome), dados).map_err(|e| e.to_string());
    gravar("dossie.md", markdown(&d))?;
    gravar("dossie.json", serde_json::to_string_pretty(&d).map_err(|e| e.to_string())?)?;
    let mut erro_fabricacao = None;
    match crate::scene::avaliar(cena) {
        Ok(res) => {
            if let Err(e) = crate::fabricacao::salvar(&pasta.join("arquivos"), &res.solids, &cena.title, &rel["fabricacao"]) { erro_fabricacao = Some(e); }
            if let Some(foam) = cena.engenharia.as_ref().and_then(|e| e.openfoam.as_ref()) {
                if let Err(e) = crate::openfoam::gerar(foam, &res, &pasta.join("openfoam")) { erro_fabricacao = Some(format!("OpenFOAM: {e}")); }
            }
        }
        Err(e) => erro_fabricacao = Some(e),
    }
    let mut erro_video = None;
    let mut erro_animacao = None;
    let mut animacao_gerada = false;
    if com_video {
        let previa = rel["files"]["views"].as_str().map(Path::new);
        if let Err(e) = video(&d, pasta, previa, cena) { erro_video = Some(e); }
        if spec.etapas.iter().any(|e| !e.partes.is_empty()) {
            match crate::animacao::gerar(cena, pasta, spec.narracao) {
                Ok(()) => animacao_gerada = true,
                Err(e) => erro_animacao = Some(e),
            }
        }
    }
    Ok(json!({"ok":true,"pasta":pasta,"video_gerado":com_video && erro_video.is_none(),"erro_video":erro_video,
        "animacao_gerada":animacao_gerada,"erro_animacao":erro_animacao,"erro_fabricacao":erro_fabricacao,"dossie":d}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limites_e_revisao() {
        let p: ProjetoSpec = serde_json::from_value(json!({"objetivo":"Banco", "requisitos":[
            {"descricao":"Envelope","limite_xyz_mm":[100,100,100]},
            {"descricao":"Revisão de carga"}],"etapas":[],"compras":[]})).unwrap();
        let d = avaliar(&p, &json!({"total":{"size":[80,100,101]}}));
        assert_eq!(d["requisitos"][0]["status"], "fora_do_limite");
        assert_eq!(d["requisitos"][1]["status"], "revisao_manual");
        assert!(markdown(&d).contains("Pendências"));
    }
}
