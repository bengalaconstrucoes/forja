mod bom;
mod catalogo;
mod critic;
mod geom;
mod fisica;
mod hardware;
mod mcp;
mod params;
mod projeto;
mod engenharia;
mod openfoam;
mod fabricacao;
mod suprimentos;
mod animacao;
mod materiais;
mod solar;
mod orcamento;
mod viewer;
mod render;
mod report;
mod scene;
mod server;
mod tubos;
mod voo;

use scene::Scene;
use std::path::PathBuf;
use std::process::ExitCode;

const EXEMPLO_SIMPLES: &str = include_str!("../exemplos/simples.json");
const EXEMPLO_SUPORTE: &str = include_str!("../exemplos/suporte.json");
const EXEMPLO_FLANGE: &str = include_str!("../exemplos/flange.json");
const EXEMPLO_DRONE: &str = include_str!("../exemplos/drone.json");
const EXEMPLO_DRONE_FPV: &str = include_str!("../exemplos/drone_fpv.json");
const EXEMPLO_TRICICLO: &str = include_str!("../exemplos/triciclo_eletrico.json");

fn ajuda() -> String {
    r##"Forja 0.1.0 — modelador 3D headless feito para IA controlar (CLI, HTTP/JSON e arquivo de cena)

USO
  forja corrigir <cena.json> <nova_cena.json>  ajusta parâmetros declarados
  forja buscar_compras <consulta> [local]     pesquisa fornecedores com Brave
  forja pacote <cena.json> [--out PASTA_NOVA] [--sem-video]
      Gera dossiê, modelos e vídeo a partir de projeto declarado na cena.

  forja run <cena.json> [--out PASTA] [--sem-render] [--largura N] [--altura N]
      Avalia a cena uma vez: gera vistas PNG, relatório (texto + JSON) e STL/OBJ.
      É o comando de "olhar o resultado": imprime o relatório e o caminho das vistas.

  forja serve <cena.json> [--porta 4777] [--out PASTA] [--sem-render] [--largura N] [--altura N]
      Sobe o servidor local (127.0.0.1) com viewer em http://127.0.0.1:4777/
      e RPC em POST /rpc. Se o arquivo da cena mudar no disco, recarrega sozinho (hot-reload).

  forja novo <cena.json> [--exemplo simples|suporte|flange|drone|drone_fpv|triciclo] [--forcar]
      Cria um arquivo de cena de exemplo para começar.

  forja secao <cena.json> [--eixo x|y|z] [--pos N] [--out PASTA]
      Corte (section plane): comprimento e bbox por peça + PNG secao_<eixo><pos>.png.

  forja situacao <cena.json> [--out PASTA] [--sem-render]
      "Diálogo" com a cena: encaixes ok/falhos, sobreposições com ajuste sugerido
      (eixo + mm), pontos fracos de esforço, paredes finas, peças soltas, bloqueios
      do crítico, próximos passos e caminhos das imagens (vistas, explodida, cortes).

  forja bom <cena.json> [--out PASTA] [--sem-render]
      Lista de compras (BOM): peças do catálogo agrupadas com links de loja, peso e
      specs; peças a imprimir; fiação estimada (bitola + comprimento) e alertas de
      tensão bateria x motor, corrente do ESC e descarga do pack. Grava saida/bom.csv.

  forja cortes <cena.json> [--out PASTA]
      Plano de cortes de tubos (metalon/tubo redondo): comprimento de cada corte,
      junta em L (esquadria em graus), junta em T (sela/cope com recuo) e moldes
      desenvolvidos em moldes_tubos.png (numerados como no relatório).

  forja mcp [cena.json] [--out PASTA] [--sem-render] [--largura N] [--altura N]
      Sobe o servidor MCP (Model Context Protocol) via stdio (JSON-RPC 2.0) para IAs.

  forja ajuda | versao

CENA (JSON, unidade mm; X largura, Y profundidade, Z altura)
  {
    "title": "suporte",
    "parts": [
      {"name":"base", "shape":"box", "size":[70,40,8]},
      {"name":"parede", "shape":"box", "size":[70,8,42], "at":[0,16,8], "color":"#f0963c"},
      {"name":"furo", "shape":"cylinder", "radius":6, "height":30, "at":[0,0,-5],
       "op":"subtract", "target":"base"}
    ]
  }

  Formas:
    box         size [x,y,z]                     (centrada em X/Y, base em z=0)
    rounded_box size [x,y,z], fillet             (caixa com cantos XY arredondados)
    cylinder    radius, height                   (eixo Z, base em z=0)
    cone        radius, radius2, height          (radius2 = raio do topo; 0 = ponta)
    sphere      radius                           (centro na origem)
    torus       radius, radius2/tube             (anel/O-ring/pneu)
    tube        from/to [x,y,z] (ou height)      (redondo: radius + inner_radius|thickness; metalon: size [w,h] + thickness)
    extrude     profile, height                  (polígono 2D em XY, extrudado em +Z)
    revolve     profile [[r,z],...], angle?      (sólido de revolução no eixo Z, 1..360°)
    slot        size [comp,larg,alt]             (furo/chapa oblonga com pontas semicirculares)
    gusset      size [base,altura,espessura]     (nervura/mão-francesa triangular em XZ)
    hole        radius, height, counterbore_radius?, counterbore_depth?  (furo com rebaixo)
    bolt_hole   metric (M2..M12), height, fit? (clearance|tap|insert), head? (none|socket|hex)
    hex_nut     metric (M2..M12), height?, radius?  (porca sextavada real/cavidade)
    bolt        metric (M2..M12), height? (haste, padrão 25), head? (hex|socket)
    pulley      radius, height, groove_radius?, bore_radius?  (polia/roldana)
    gear        teeth (6..200), module? (padrão 2), height?, bore_radius?  (engrenagem reta)
    loft        sections [{"profile":[...] | "size":[x,y] | "radius":r, "at":[x,y,z], "rotate":graus}]
              (loft polimórfico: cada seção pode ter um perfil Bézier/arcos diferente;
               reamostra todos para o mesmo nº de vértices e preserva cantos)
              cap: "flat" | "dome" | {"start":"dome","end":"dome","height":h}
              (dome = nariz arredondado com anéis + ponta)
    sweep     profile, path, closed?           (seção 2D ao longo de caminho 2D/3D)
              path aceita [x,y], [x,y,z], {"arc":...} e {"curve":...} (2D ou 3D)
              taper: s | [[t,escala],...] | [[t,esc_u,esc_v],...]  (t = fração do comprimento)
              twist: graus totais ao longo do caminho 3D
  Casca e suavização (qualquer forma):
    shell: 2.5 | {"thickness":2.5, "open":["bottom"]}   (vira casca oca; open = bottom|top|front|back|left|right)
    subdivide: 1 | {"levels":1..3, "crease_angle":35}   (Catmull-Clark: suaviza; arestas com ângulo > crease_angle viram vinco)
    Ordem: transformações -> subdivide -> shell -> mirror/array.
  Perfil 2D (em extrude, sweep.profile e sweep.path):
    pontos [x,y]; arcos {"arc":[cx,cy,raio],"start":0,"end":90,"segments":16};
    curvas de Bézier {"curve":[[c1x,c1y],[c2x,c2y],[ex,ey]],"segments":16} (do último ponto)
    'fillet': raio  -> arredonda os cantos do perfil 2D
    'chamfer': c    -> chanfra os cantos do perfil 2D
  Padrões (repetem a peça, inclusive ferramentas subtract/union; viram nome_2, nome_3...):
    "mirror": "x" | ["x","y"] | {"axis":"x","plane":0}    (espelho em plano global)
    "array": {"count":4,"step":[20,0,0]}                     (linear)
    "array": {"count":6,"axis":"z","center":[0,0,0],"angle":360,"start":0}  (circular)
  Tubos (tube/redondo/metalon/barra com from/to, sem rotate/at/scale/array/anchor):
    pontas que se encontram (até 3 mm) ganham esquadria automática (45° em canto de 90°)
    e pontas que encostam no meio de outro tubo ganham sela (recuo). O relatório traz o
    plano de cortes por tubo e moldes_tubos.png; `forja cortes cena.json` mostra só isso.
  Parâmetros (opcional, no topo da cena):
    "params": {"cel_l": 75.5, "parede": 3}  ->  use "$cel_l + 2*$parede" ou "=sqrt($a^2+$b^2)"
  Encaixe relativo (dispensa calcular coordenadas na mão):
    "anchor": "base.top"  ou  {"ref":"base","face":"top","offset":[0,0,0],"own":"bottom"}
    own = bottom|top|center da peça nova; face = top|bottom|front|back|left|right|center da ref.
  Campos comuns (todos opcionais menos shape):
    name, op (add | union | subtract | intersect), target, at [x,y,z],
    rotate [rx,ry,rz] em graus, scale [sx,sy,sz], color "#rrggbb",
    segments, stacks, visible, note
  Semântica: cada peça nasce centrada em X/Y e apoiada em z=0; depois recebe
  scale, rotate, at, anchor (nessa ordem) e por fim mirror/array. op=union/
  subtract/intersect usa a peça como ferramenta sobre 'target' (já criada).
  A ordem das peças importa. No viewer 3D, marque "corte" para fatiar na horizontal e ver a casca oca.

SAÍDA (padrão: pasta ./saida)
  vistas.png          folha 2x2: frente | lado (cima) e topo | isométrica (baixo)
  vista_*.png         cada vista separada
  relatorio.txt/.json dimensões, volume, área, colisões, alertas, triângulos
  modelo.stl          malha binária (mm) para impressão/outros CAD
  modelo.obj          malha OBJ (um grupo por peça)
  modelo.3mf         3MF multi-corpo (um objeto por peça, metadados Forja: tolerância/material)
  modelo_blender.obj  OBJ em metros, Y-up (para importar no Blender)
  explodida.png       vista explodida (isométrica; peças afastadas do centro)
  corte_*.png         cortes declarados em scene.cortes
  moldes_tubos.png    moldes desenvolvidos dos cortes de tubos (esquadria/sela)

  CRÍTICO (scene.critico, padrão ativo e bloqueando):
    "critico": {"ativo":true, "manifold":true, "auto_intersecao":true,
                "espessura_min":0.8, "bloquear":true}
    Bloqueia a exportação (STL/OBJ/3MF não são gerados; forja run sai com código 1;
    relatorio.json traz "blocked":true) se houver aresta não-manifold, auto-interseção
    na malha ou parede abaixo de espessura_min (mm). As vistas PNG continuam sendo geradas.
  DIAGNÓSTICO por peça/cena:
    "mate": {"ref":"base","folga":0.2}    encaixe: distância mínima à peça ref + folga ok/colide/insuficiente
    "frame": {"origem":[0,0,0],"eixo":[0,0,1]}   nó de montagem (origem/eixo)
    cena "cortes": [{"eixo":"z","pos":8}]         gera corte_*.png e comprimentos
    cena "esforco": {"carga_n":10,"material":"pla","eixo":"y","engaste":false,"infill":1.0}   tensão/flecha/massa (seção real)
    O relatório traz massa/CG, critic, blocked, clearances (pares < 12 mm), mates, frames, effort, sections e voo.

  CATÁLOGO e ENCAIXES:
    "catalogo": "lipo_4s_1300"   (ou motor_2207_1750kv, helice_5x43x3, fc_f7_30x30, servo_sg90...)
                                  completa forma/tamanho/cor e usa o peso real do item; "peso_g": N sobrepõe
    battery_tray: {"catalogo":"lipo_4s_1300","folga":0.5,"parede":2.0}   berço aberto em cima (piso em thickness)
    dovetail: {"size":[larg,alt,comp],"tipo":"macho"|"femea","angle":60,"folga":0.25,"parede":2.5}
    snap_clip: {"radius":6,"parede":2,"height":8,"abertura":8,"folga":0.2}   clipe C para tubo/cabo
    forja catalogo [busca] [--categoria bateria] [--json]     lista peças prontas + links de loja
  VOO (cena "voo": {"cd":1.0,"area_m2":0.02,"velocidades_kmh":[20,40,60],"asa":{"envergadura_mm":1000,"corda_mm":180,"cl_max":1.2}}):
    com motores/hélices/bateria do catálogo: empuxo/peso, hover %, corrente, autonomia, carga de disco,
    velocidade de passo; arrasto, velocidade terminal/máxima; asa: perda (stall), CL necessário e g máx.
    Sai em report.voo (multirotor, aerodynamics, lift, alerts) e no texto do relatório.

RPC (POST http://127.0.0.1:4777/rpc, corpo JSON)
  {"cmd":"help"}                                         lista tudo
  {"cmd":"load","path":"exemplos/suporte.json"}
  {"cmd":"set_scene","scene":{...}}
  {"cmd":"add_part","part":{...}}
  {"cmd":"update_part","name":"base","part":{"size":[80,40,8]}}
  {"cmd":"remove_part","name":"furo"}
  {"cmd":"eval"} | {"cmd":"get_scene"} | {"cmd":"get_report"}
  {"cmd":"secao","eixo":"z","pos":24}            corte sem alterar a cena (comprimentos por peça + PNG)
  {"cmd":"cortes_tubos"}                         plano de cortes de tubos (esquadria/sela) + moldes_tubos.png
  {"cmd":"historico"}                            snapshots das alterações (até 50)
  {"cmd":"reverter"} | {"cmd":"reverter","id":N} desfaz a última alteração (ou volta ao snapshot N)
  {"cmd":"situacao"}                             diálogo com a cena: encaixes, sobreposições com
                                                 quanto mover, pontos fracos, paredes finas, peças
                                                 soltas, bloqueios, próximos passos e imagens
  {"cmd":"vistas"}                               (re)gera e lista vistas.png, vista_*.png, explodida.png e cortes
  {"cmd":"explodida","fator":0.6}                vista explodida (PNG)
  {"cmd":"catalogo","q":"lipo","categoria":"bateria"} peças prontas com dims, peso, specs e links de loja
  Toda alteração já reavalia, renderiza e devolve {"ok", "report", "text", "scene", "situacao"}.
  O campo "situacao" é o resumo curto (bloqueio, sobreposições, encaixes falhos, pontos fracos).

EXEMPLOS
  forja novo cena.json                          bloco com furo
  forja novo suporte.json --exemplo suporte     base + parede + boss + furos
  forja novo flange.json --exemplo flange       flange com pescoço, cone e 4 furos
  forja novo drone.json --exemplo drone         drone quadricóptero com braços, hélices, câmera e esquis
  forja novo fpv.json --exemplo drone_fpv       carcaça de drone FPV oca (loft/shell) + braços sweep
  forja novo triciclo.json --exemplo triciclo   chassi de triciclo elétrico (tubes com junta automática, params)
  forja novo encaixes.json --exemplo encaixes   berço de bateria + trilho dovetail + clipe C
  forja catalogo lipo                           peças prontas (baterias, motores...) + links de loja
  forja cortes triciclo.json --out saida        plano de cortes dos tubos + moldes_tubos.png
"##
    .to_string()
}

struct Opcoes {
    arquivo: Option<PathBuf>,
    out: PathBuf,
    porta: u16,
    render: bool,
    largura: u32,
    altura: u32,
    exemplo: String,
    forcar: bool,
    video: bool,
    eixo: String,
    pos: f64,
}

fn parse_opcoes(args: &[String]) -> Result<Opcoes, String> {
    let mut o = Opcoes {
        arquivo: None,
        out: PathBuf::from("saida"),
        porta: 4777,
        render: true,
        largura: 640,
        altura: 480,
        exemplo: "simples".into(),
        forcar: false,
        video: true,
        eixo: "z".into(),
        pos: 0.0,
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut prox = |nome: &str| -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("{nome} precisa de um valor"))
        };
        match a {
            "--out" | "-o" => o.out = PathBuf::from(prox("--out")?),
            "--porta" | "--port" => o.porta = prox("--porta")?.parse().map_err(|_| "--porta precisa ser um número".to_string())?,
            "--largura" | "--width" => o.largura = prox("--largura")?.parse().map_err(|_| "--largura precisa ser um número".to_string())?,
            "--altura" | "--height" => o.altura = prox("--altura")?.parse().map_err(|_| "--altura precisa ser um número".to_string())?,
            "--exemplo" => o.exemplo = prox("--exemplo")?,
            "--eixo" | "--axis" => o.eixo = prox("--eixo")?,
            "--pos" => o.pos = prox("--pos")?.parse().map_err(|_| "--pos precisa ser um número".to_string())?,
            "--sem-video" => o.video = false,
            "--sem-render" | "--no-render" => o.render = false,
            "--forcar" | "--force" => o.forcar = true,
            outro if outro.starts_with('-') => return Err(format!("opção desconhecida '{outro}'")),
            outro => {
                if o.arquivo.is_some() {
                    return Err(format!("argumento sobrando '{outro}'"));
                }
                o.arquivo = Some(PathBuf::from(outro));
            }
        }
        i += 1;
    }
    if o.largura < 64 || o.largura > 4096 || o.altura < 64 || o.altura > 4096 {
        return Err("largura/altura precisam estar entre 64 e 4096".into());
    }
    Ok(o)
}

fn f2(v: f64) -> String {
    format!("{:.2}", v)
}

fn ler_cena(path: &PathBuf) -> Result<Scene, String> {
    let texto = std::fs::read_to_string(path).map_err(|e| format!("não consegui ler {}: {e}", path.display()))?;
    scene::interpretar_cena(&texto).map_err(|e| format!("{e} ({})", path.display()))
}

fn main() -> ExitCode {
    // Booleanas CSG (BSP) podem recursar fundo em malhas densas; usa pilha grande.
    match std::thread::Builder::new()
        .name("forja".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(executar)
    {
        Ok(h) => match h.join() {
            Ok(c) => c,
            Err(_) => {
                eprintln!("erro: falha interna (panic) ao executar");
                ExitCode::from(1)
            }
        },
        Err(e) => {
            eprintln!("erro: não consegui iniciar a thread principal: {e}");
            ExitCode::from(1)
        }
    }
}

fn executar() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        println!("{}", ajuda());
        return ExitCode::SUCCESS;
    };
    let resto = &args[1..];
    match cmd.as_str() {
        "ajuda" | "help" | "-h" | "--help" => {
            println!("{}", ajuda());
            ExitCode::SUCCESS
        }
        "versao" | "version" | "-V" | "--version" => {
            println!("forja 0.1.0");
            ExitCode::SUCCESS
        }
        "materiais_pe" => {println!("{}",serde_json::to_string_pretty(&materiais::biblioteca()).unwrap_or_default());ExitCode::SUCCESS}
        "solar" | "orcamento" => {
            if resto.len()!=1 {eprintln!("uso: forja {cmd} cena.json");return ExitCode::from(2);}
            let cena=match ler_cena(&PathBuf::from(&resto[0])) {Ok(c)=>c,Err(e)=>{eprintln!("erro: {e}");return ExitCode::from(1)}};
            if cmd=="solar" {
                let r=cena.solar.as_ref().ok_or("Declare solar na cena.".to_string()).and_then(solar::calcular);
                match r {Ok(v)=>{println!("{}",serde_json::to_string_pretty(&v).unwrap_or_default());ExitCode::SUCCESS},Err(e)=>{eprintln!("erro: {e}");ExitCode::from(1)}}
            } else {
                let res=match scene::avaliar(&cena){Ok(r)=>r,Err(e)=>{eprintln!("erro: {e}");return ExitCode::from(1)}};
                let (rel,_)=report::montar(&cena,&res);
                let r=orcamento::calcular(&cena.orcamento.clone().unwrap_or_default(),rel["parts"].as_array().map(Vec::as_slice).unwrap_or(&[]),&rel["solar"]);
                match r {Ok(v)=>{println!("{}",serde_json::to_string_pretty(&v).unwrap_or_default());ExitCode::SUCCESS},Err(e)=>{eprintln!("erro: {e}");ExitCode::from(1)}}
            }
        }
        "buscar_compras" => {
            if resto.is_empty() { eprintln!("uso: forja buscar_compras \"item\" [\"local\"]"); return ExitCode::from(2); }
            match suprimentos::buscar(&resto[0], resto.get(1).map(String::as_str).unwrap_or("")) {
                Ok(v) => {println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()); ExitCode::SUCCESS},
                Err(e) => {eprintln!("erro: {e}"); ExitCode::from(1)},
            }
        }
        "corrigir" => {
            if resto.len()!=2 { eprintln!("uso: forja corrigir cena.json nova_cena.json"); return ExitCode::from(2); }
            let resultado = (|| -> Result<(),String> {
                use std::io::Write;
                let texto=std::fs::read_to_string(&resto[0]).map_err(|e|e.to_string())?;
                let mut raw:serde_json::Value=serde_json::from_str(texto.trim_start_matches('\u{feff}')).map_err(|e|e.to_string())?;
                let mudancas=engenharia::corrigir(&mut raw)?;
                let cena=scene::interpretar_cena(&raw.to_string())?;
                let res=scene::avaliar(&cena)?;
                let (rel,_)=report::montar(&cena,&res);
                let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(&resto[1]).map_err(|e|e.to_string())?;
                f.write_all(serde_json::to_string_pretty(&raw).map_err(|e|e.to_string())?.as_bytes()).map_err(|e|e.to_string())?;
                println!("{}",serde_json::to_string_pretty(&serde_json::json!({"mudancas":mudancas,"blocked":rel["blocked"],"engenharia":rel["engenharia"]["alerts"]})).unwrap_or_default());
                Ok(())
            })();
            match resultado {Ok(())=>ExitCode::SUCCESS,Err(e)=>{eprintln!("erro: {e}");ExitCode::from(1)}}
        }
        "pacote" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => { eprintln!("erro: {e}"); return ExitCode::from(2); }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("uso: forja pacote <cena.json> [--out PASTA_NOVA] [--sem-video]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => { eprintln!("erro: {e}"); return ExitCode::from(1); }
            };
            let pasta = if o.out == PathBuf::from("saida") { PathBuf::from("pacote_forja") } else { o.out };
            match projeto::gerar(&cena, &pasta, o.video) {
                Ok(r) => {
                    println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
                    if !r["erro_video"].is_null() || !r["erro_animacao"].is_null() || !r["erro_fabricacao"].is_null() { return ExitCode::from(1); }
                    ExitCode::SUCCESS
                }
                Err(e) => { eprintln!("erro: {e}"); ExitCode::from(1) }
            }
        }
        "run" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja run <cena.json> [--out PASTA]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let mut est = server::Estado::novo(cena, Some(arq), o.out, o.render, o.largura, o.altura);
            let rel = server::processar(&mut est);
            print!("{}", est.texto);
            let ok = rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if !ok {
                if let Some(e) = rel.get("erro").and_then(|v| v.as_str()) {
                    eprintln!("erro: {e}");
                }
                return ExitCode::from(1);
            }
            if rel.get("blocked").and_then(|v| v.as_bool()).unwrap_or(false) {
                eprintln!("EXPORTAÇÃO BLOQUEADA pelo crítico: corrija os problemas acima ou use \"critico\": {{\"bloquear\": false}}.");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "situacao" | "status" | "dialogo" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja situacao <cena.json> [--out PASTA]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let mut est = server::Estado::novo(cena, Some(arq), o.out, o.render, o.largura, o.altura);
            let rel = server::processar(&mut est);
            let sit = server::situacao_de(&est);
            print!("{}", server::situacao_texto(&sit));
            let ok = rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if !ok {
                return ExitCode::from(1);
            }
            if rel.get("blocked").and_then(|v| v.as_bool()).unwrap_or(false) {
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "bom" | "lista_compras" | "bom_csv" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja bom <cena.json> [--out PASTA] [--sem-render]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let mut est = server::Estado::novo(cena, Some(arq), o.out, false, o.largura, o.altura);
            let rel = server::processar(&mut est);
            let txt = bom::texto(&rel["bom"]);
            if txt.is_empty() {
                println!("Nada a comprar: nenhuma peça de catálogo e nenhum componente elétrico na cena.");
            } else {
                print!("{txt}");
            }
            if let Some(p) = rel["files"]["bom_csv"].as_str() {
                println!("BOM (CSV): {p}");
            }
            ExitCode::SUCCESS
        }
        "catalogo" | "catalog" | "pecas" => {
            let mut q = String::new();
            let mut cat: Option<String> = None;
            let mut json_out = false;
            let mut i = 0;
            while i < resto.len() {
                match resto[i].as_str() {
                    "--json" => json_out = true,
                    "--categoria" | "--cat" => {
                        i += 1;
                        if let Some(c) = resto.get(i) {
                            cat = Some(c.clone());
                        }
                    }
                    "--q" => {
                        i += 1;
                        if let Some(c) = resto.get(i) {
                            q = c.clone();
                        }
                    }
                    x if x.starts_with("--") => {}
                    x => {
                        if q.is_empty() {
                            q = x.to_string();
                        }
                    }
                }
                i += 1;
            }
            let v = catalogo::buscar_json(&q, cat.as_deref());
            if json_out {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{}", catalogo::texto(&v));
            }
            ExitCode::SUCCESS
        }
        "secao" | "section" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja secao <cena.json> --eixo z --pos 24 --out PASTA");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let res = match scene::avaliar(&cena) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let eixo = match o.eixo.trim().to_lowercase().as_str() {
                "x" => 0usize,
                "y" => 1usize,
                "z" => 2usize,
                outro => {
                    eprintln!("erro: --eixo inválido '{outro}' (use x, y ou z)");
                    return ExitCode::from(2);
                }
            };
            let mut todos: Vec<([f64; 2], [f64; 2])> = Vec::new();
            let mut achou = false;
            for s in res.solids.iter().filter(|s| s.visible) {
                let tris = geom::tris_do_csg(&s.csg);
                let sec = critic::secao_plano(&tris, eixo, o.pos);
                if sec.segmentos.is_empty() {
                    continue;
                }
                achou = true;
                let comp = critic::comprimento_secao(&sec);
                let bb = sec
                    .bbox
                    .map(|(a, b)| format!("bbox [{}..{}, {}..{}]", f2(a[0]), f2(b[0]), f2(a[1]), f2(b[1])))
                    .unwrap_or_default();
                println!(
                    "- {:<14} {} segmentos | comprimento {} mm {}",
                    s.name,
                    sec.segmentos.len(),
                    f2(comp),
                    bb
                );
                todos.extend(sec.segmentos.iter().copied());
            }
            if !achou {
                println!("plano {}={} não corta nenhuma peça", ["x", "y", "z"][eixo], f2(o.pos));
            }
            if let Some(rgb) = critic::desenhar_secao(&todos, 600, 420) {
                let _ = std::fs::create_dir_all(&o.out);
                let nome = format!(
                    "secao_{}{}.png",
                    ["x", "y", "z"][eixo],
                    format!("{:.2}", o.pos).replace('-', "m").replace('.', "p")
                );
                let p = o.out.join(&nome);
                match render::salvar_png(&p, 600, 420, &rgb) {
                    Ok(()) => println!("corte em {}", p.display()),
                    Err(e) => {
                        eprintln!("erro: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "cortes" | "cuts" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja cortes <cena.json> [--out PASTA]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let plano = tubos::plano(&cena);
            let txt = tubos::texto(&plano);
            if txt.is_empty() {
                println!("nenhum tubo com from/to elegível para plano de cortes nesta cena");
                return ExitCode::SUCCESS;
            }
            print!("{txt}");
            if plano.qtd_moldes() > 0 {
                if let Err(e) = std::fs::create_dir_all(&o.out) {
                    eprintln!("erro: não consegui criar {}: {e}", o.out.display());
                    return ExitCode::from(1);
                }
                let p = o.out.join("moldes_tubos.png");
                match tubos::salvar_moldes(&plano, &p) {
                    Ok(n) => println!("Moldes ({}): {}", n, p.display()),
                    Err(e) => {
                        eprintln!("erro: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "mcp" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            if let Err(e) = mcp::servir_stdio(o.arquivo, o.out, o.render, o.largura, o.altura) {
                eprintln!("erro MCP: {e}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "serve" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja serve <cena.json> [--porta 4777] [--out PASTA]");
                return ExitCode::from(2);
            };
            let cena = match ler_cena(&arq) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(1);
                }
            };
            let out = o.out.clone();
            let porta = o.porta;
            let arq_display = arq.display().to_string();
            let mut est = server::Estado::novo(cena, Some(arq), out.clone(), o.render, o.largura, o.altura);
            let rel = server::processar(&mut est);
            print!("{}", est.texto);
            if !rel.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                eprintln!("aviso: a cena tem erro; o servidor sobe mesmo assim e mostra o erro no viewer");
            }
            println!("Forja rodando em http://127.0.0.1:{porta}/  (cena: {arq_display}, saída: {})", out.display());
            println!("RPC: POST http://127.0.0.1:{porta}/rpc  {{\"cmd\":\"help\"}}   |   Ctrl+C para parar");
            if let Err(e) = server::servir(est, porta) {
                eprintln!("erro: {e}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        "novo" | "new" | "init" => {
            let o = match parse_opcoes(resto) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("erro: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(arq) = o.arquivo else {
                eprintln!("erro: use forja novo <cena.json> [--exemplo simples|suporte|flange|drone|drone_fpv|triciclo]");
                return ExitCode::from(2);
            };
            if arq.exists() && !o.forcar {
                eprintln!("erro: {} já existe (use --forcar para sobrescrever)", arq.display());
                return ExitCode::from(1);
            }
            let conteudo = match o.exemplo.as_str() {
                "simples" => EXEMPLO_SIMPLES,
                "suporte" => EXEMPLO_SUPORTE,
                "flange" => EXEMPLO_FLANGE,
                "drone" => EXEMPLO_DRONE,
                "drone_fpv" | "fpv" => EXEMPLO_DRONE_FPV,
                "triciclo" | "triciclo_eletrico" => EXEMPLO_TRICICLO,
                outro => {
                    eprintln!("erro: exemplo desconhecido '{outro}' (use simples, suporte, flange, drone, drone_fpv ou triciclo)");
                    return ExitCode::from(2);
                }
            };
            if let Err(e) = std::fs::write(&arq, conteudo) {
                eprintln!("erro ao escrever {}: {e}", arq.display());
                return ExitCode::from(1);
            }
            println!("criei {} (exemplo: {})", arq.display(), o.exemplo);
            ExitCode::SUCCESS
        }
        outro => {
            eprintln!("erro: comando desconhecido '{outro}' (use forja ajuda)");
            ExitCode::from(2)
        }
    }
}
