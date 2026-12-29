# Forja

Modelador 3D **headless** (sem janela obrigatória) feito para uma IA controlar por texto:
CLI, HTTP/JSON local, servidor MCP (stdio) e arquivo de cena com hot-reload. Você descreve a
peça em JSON, o Forja constrói o sólido, exporta a malha e devolve **vistas em PNG + relatório
em texto** (mais moldes de corte de tubos em PNG) para a IA conferir o que fez e corrigir. No
`serve`, o viewer ainda mostra o modelo em **3D interativo** (Three.js leve embutido) ao lado
das vistas e do relatório.

Unidade: **mm**. Eixos: **X** largura, **Y** profundidade, **Z** altura.

## Como rodar

Precisa de Rust (testado com 1.100). Na pasta `forja/`:

```bash
cargo build --release
cargo test --release                                   # 20 testes
./target/release/forja.exe novo cena.json              # exemplo simples
./target/release/forja.exe novo cena.json --exemplo suporte   # simples | suporte | flange | drone | drone_fpv | triciclo
./target/release/forja.exe run cena.json               # gera saida/ + imprime o relatório
./target/release/forja.exe serve cena.json             # viewer + RPC em http://127.0.0.1:4777
./target/release/forja.exe bom cena.json --out saida     # lista de compras (BOM), fiação + bom.csv
./target/release/forja.exe cortes cena.json --out saida  # plano de cortes de tubos + moldes_tubos.png
./target/release/forja.exe secao cena.json --eixo z --pos 24   # corte avulso (sem alterar a cena)
./target/release/forja.exe mcp cena.json               # servidor MCP via stdio
```

No Git Bash use `./target/release/forja.exe`; no PowerShell, `.\target\release\forja.exe`.
Opções comuns: `--out PASTA` (padrão `saida`), `--sem-render` (pula as vistas PNG, mais rápido),
`--largura N` / `--altura N` (padrão 640 x 480), `--forcar` (no `novo`, sobrescreve).

O código de saída do `run`/`secao`/`cortes` é `1` se a exportação foi bloqueada pelo crítico
(veja [Crítico](#crítico-qualidade-antes-de-exportar)) ou se houve erro de leitura; `2` para uso
errado das opções.

## O loop de trabalho da IA

```bash
forja run cena.json --out saida
```

1. A IA escreve/edita a cena (JSON) ou chama o RPC/MCP.
2. O Forja responde com texto: tamanho, volume, massa, CG, colisões, alertas, crítico, DFM...
3. A IA abre `saida/vistas.png` (frente | lado na linha de cima; topo | isométrica na de baixo),
   `saida/explodida.png` (vista explodida) e, se houver tubos com junta, `saida/moldes_tubos.png`.
   O RPC `vistas` lista todas as imagens prontas (vistas, explodida, cortes) com nome e caminho.
4. A IA pergunta "como tá a situação": RPC `situacao` (ou CLI `forja situacao`, ou ferramenta MCP
   `forja_status`) devolve o diálogo com a cena — o que encaixa, o que sobrepõe e quanto/onde mover,
   pontos fracos de esforço, paredes finas, peças soltas, bloqueios e próximos passos. Toda
   alteração também devolve um resumo curto em `situacao`.
5. Erro ou peça torta? Edita e roda de novo. Com `serve`, salvar o arquivo já atualiza tudo
   (hot-reload lê BOM UTF-8 e expande `params`, igual ao CLI).

Com `serve`, as mesmas ações funcionam por HTTP (o servidor escuta só em 127.0.0.1):

```bash
curl -X POST http://127.0.0.1:4777/rpc -d '{"cmd":"help"}'
curl -X POST http://127.0.0.1:4777/rpc -d '{"cmd":"add_part","part":{"name":"furo","shape":"cylinder","radius":5,"height":30,"at":[0,0,-5],"op":"subtract","target":"base"}}'
curl -X POST http://127.0.0.1:4777/rpc -d '{"cmd":"update_part","name":"base","part":{"size":[80,40,8]}}'
curl -X POST http://127.0.0.1:4777/rpc -d '{"cmd":"remove_part","name":"furo"}'
curl -X POST http://127.0.0.1:4777/rpc -d '{"cmd":"cortes_tubos"}'
```

| Comando RPC | Efeito |
|---|---|
| `help`, `ping`, `get_scene`, `get_report`, `eval` | ajuda, estado atual, reavalia/renderiza/exporta |
| `load {"path":"..."}` / `set_scene {"scene":{...}}` | troca a cena (e passa/volta a observar o arquivo) |
| `add_part`, `update_part`, `remove_part` | edição incremental da cena |
| `secao {"eixo":"z","pos":24}` | corte avulso: comprimentos por peça, bbox e `secao.png` |
| `cortes_tubos` | plano de cortes de tubos (esquadria/sela/comprimento) + `moldes_tubos.png` |
| `historico` / `reverter [{"id":N}]` | snapshots das alterações (até 50) e desfazer |
| `situacao` | diálogo com a cena: encaixes ok/falhos, sobreposições com ajuste (eixo + mm), pontos fracos, paredes finas, peças soltas, bloqueios, próximos passos e caminhos das imagens |
| `vistas` | (re)gera e lista `vistas.png`, `vista_*.png`, `explodida.png` e cortes (`name`, `label`, `path`) |
| `explodida {"fator":0.6}` | vista explodida em isométrica (`explodida.png`) |
| `catalogo {"q":"lipo","categoria":"bateria"}` | peças prontas (baterias, motores, hélices, ESCs, controladoras, câmera/VTX/antena, servos, receptor, GPS) com dims, peso, specs e links de loja |
| `bom` | lista de compras (peças de catálogo com qtd, peso e links; peças a imprimir), fiação estimada (bitola AWG + comprimento) e alertas de tensão/corrente; grava `bom.csv` |

Endpoints GET: `/` (viewer: 3D interativo + vistas + relatório), `/api/status`, `/api/report`,
`/api/scene`, `/vistas.png`, `/explodida.png`, `/modelo.stl`, `/modelo.obj`, `/modelo.3mf`, `/three.module.min.js`.
RPC também em `POST /api/rpc`. Toda alteração já reavalia e devolve `{"ok", "report", "text", "scene", "situacao"}`.

No 3D do viewer: arraste para girar, botão direito (ou shift+arraste) para mover, roda para zoom,
duplo clique para reenquadrar; **corte** fatia na horizontal para ver casca oca por dentro. O
visualizador usa o `modelo.stl` (cor única); as cores por peça aparecem nas vistas PNG.

## Servidor MCP

`forja mcp [cena.json] [--out PASTA] [--sem-render]` fala JSON-RPC 2.0 por stdio (protocolo
`2024-11-05`), com as ferramentas:

`forja_help`, `forja_schema`, `forja_materials`, `forja_get_scene`, `forja_set_scene`,
`forja_load`, `forja_save`, `forja_add_part`, `forja_update_part`, `forja_remove_part`,
`forja_eval`, `forja_section`, `forja_pipe_cuts`, `forja_mass_properties`, `forja_history`,
`forja_revert`, `forja_fastener_specs`, `forja_render_view`, `forja_measure`,
`forja_export_parts`, `forja_suggest_orientation`, `forja_status`, `forja_views`,
`forja_exploded`, `forja_catalog`, `forja_bom`.

`forja_pipe_cuts` devolve o texto do plano de cortes e o `moldes_tubos.png` como imagem (base64);
`forja_eval` e `forja_render_view` devolvem vistas PNG do mesmo jeito.

## Formato da cena

```json
{
  "title": "suporte",
  "params": { "lado": 70, "parede": 3 },
  "parts": [
    { "name": "base", "shape": "box", "size": ["$lado", 40, 8] },
    { "name": "parede", "shape": "box", "size": ["$lado", 8, 42], "at": [0, 16, 8], "color": "#f0963c" },
    { "name": "furo", "shape": "cylinder", "radius": 6, "height": 30, "at": [0, 0, -5],
      "op": "subtract", "target": "base", "material": "petg" }
  ],
  "critico": { "ativo": true, "espessura_min": 0.8, "bloquear": true }
}
```

| Forma | Campos | Origem local |
|---|---|---|
| `box` | `size [x,y,z]` | centrada em X/Y, base em z=0 |
| `rounded_box` | `size [x,y,z]`, `fillet` | como `box`, cantos XY arredondados |
| `cylinder` | `radius`, `height` | eixo Z, base em z=0 |
| `cone` | `radius`, `radius2`, `height` | eixo Z, base em z=0 (`radius2` = topo; 0 = ponta) |
| `sphere` | `radius` | centro na origem |
| `torus` | `radius`, `radius2` (ou `tube`) | anel/O-ring/pneu, eixo Z |
| `tube` | `from/to [x,y,z]` ou `height`; redondo: `radius` + `inner_radius`\|`thickness`; metalon: `size [w,h]` + `thickness` | tubo redondo ou perfil retangular (vazado com `thickness`); `bend_radius` para curva |
| `extrude` | `profile`, `height` | polígono 2D em XY, extrudado em +Z |
| `revolve` | `profile [[r,z],...]`, `angle?` (1..360) | sólido de revolução no eixo Z |
| `loft` | `sections`, `cap?` | 2+ seções em `at [x,y,z]`: `profile` livre, `size [x,y]` ou `radius`, `rotate`; `cap: "flat"`, `"dome"` ou `{"start":"dome","end":"dome","height":h}` |
| `sweep` | `profile`, `path`, `closed?`, `taper?`, `twist?` | seção 2D ao longo de caminho 2D/3D, com escala e torção variando pelo comprimento |
| `slot` | `size [comp, larg, alt]` | furo/chapa oblonga com pontas semicirculares |
| `gusset` | `size [base, altura, espessura]` | nervura/mão-francesa triangular em XZ |
| `hole` | `radius`, `height`, `counterbore_radius?`, `counterbore_depth?` | furo com rebaixo (para `subtract`) |
| `bolt_hole` | `metric` (M2..M12), `height`, `fit?` (`clearance`\|`tap`\|`insert`), `head?` (`none`\|`socket`\|`hex`) | furo de fixação com folga/rosca/inserto e rebaixo de cabeça |
| `hex_nut` | `metric`, `height?`, `radius?` | porca sextavada real (ou cavidade com `subtract`) |
| `bolt` | `metric`, `height?` (haste, padrão 25), `head?` (`hex`\|`socket`) | parafuso |
| `pulley` | `radius`, `height`, `groove_radius?`, `bore_radius?` | polia/roldana com canal e furo |
| `gear` | `teeth` (6..200), `module?` (padrão 2), `height?`, `bore_radius?` | engrenagem reta com furo |

Campos comuns (opcionais, menos `shape`): `name`, `op` (`add` padrão, `union`, `subtract`,
`intersect`), `target`, `at [x,y,z]`, `rotate [rx,ry,rz]` em graus, `scale [sx,sy,sz]`,
`color "#rrggbb"`, `material`, `segments`, `stacks`, `visible`, `note`, `mate`, `frame`.

Ordem: a peça nasce na origem local → `scale` → `rotate` → `at` → `anchor` → `subdivide` → `shell` → `mirror`/`array`.
Quem tem `union`/`subtract`/`intersect` é ferramenta: age sobre a peça já criada com o nome em
`target` e não vira corpo próprio. A ordem das peças importa. Campos desconhecidos dão erro com
o nome do campo (ajuda a IA a achar erro de digitação). O arquivo pode ter BOM UTF-8 (Bloco de
Notas/PowerShell) — a leitura é a mesma no CLI, `serve`, hot-reload e MCP.

### Parâmetros e expressões (`params`)

```json
"params": { "cel_l": 75.5, "parede": 3, "diag": "=sqrt($cel_l^2 + 60^2)" },
"parts": [
  { "name": "longarina", "shape": "tube", "radius": 12, "thickness": "$parede",
    "from": [0, 0, 0], "to": ["$cel_l + 2*$parede", 0, 0] }
]
```

- Qualquer campo numérico (ou item de lista) pode ser string de expressão: começando com `$var`
  ou com `=`. Operadores `+ - * / ^`, parênteses, e funções `sqrt`, `abs`, `min`, `max`, `sin`,
  `cos`, `tan`, `rad`, `deg`; constante `pi`. Parâmetros podem depender de outros (resolvidos em
  até 8 passadas, independente da ordem).
- `params` vive no topo da cena e é expandido antes de virar `Scene` (`scene::interpretar_cena`).

### Perfis 2D com arcos e curvas

`profile` (e `path` do sweep) aceita, misturados na ordem que quiser:

```json
"profile": [
  [0, 0],
  { "arc": [30, 0, 30], "start": 180, "end": 360, "segments": 24 },
  { "curve": [[60, 20], [80, 40], [100, 20]], "segments": 16 }
]
```

- Ponto: `[x, y]`.
- Arco: `{"arc":[cx, cy, raio], "start": graus, "end": graus, "segments": n}`.
  Graus no sentido anti-horário; se `end < start` anda no sentido horário; `end == start` = círculo completo.
- Curva de Bézier cúbica: `{"curve":[[c1x,c1y],[c2x,c2y],[ex,ey]], "segments": n}` — começa no último ponto do perfil.
- `fillet: r` arredonda todos os cantos do perfil; `chamfer: c` chanfra. Só um dos dois, e só em `extrude`/`sweep`.

Para uma placa arredondada: `extrude` com 4 cantos e `"fillet": 12`.
Para um tubo/cano: `sweep` com `profile` (ex. quadrado `[[-4,-4],[4,-4],[4,4],[-4,4]]`, `fillet: 2`)
e `path` reto/curvo; `closed: true` (ou último ponto = primeiro) faz um anel.

### Formas orgânicas: loft polimórfico, sweep 3D, shell e subdivide

**Loft polimórfico** — cada seção pode ter um perfil diferente (ex.: frente arredondada → cabine larga →
traseira afilada). Todas são reamostradas para o mesmo número de vértices por comprimento de arco,
preservando os cantos de todas; `segments` é o alvo (mínimo 56, máximo 512).
`cap: "dome"` (ou `{"start":"dome","end":"dome","height":h}`) fecha as pontas com anéis em cos/sen e
uma ponta (nariz arredondado); altura padrão = 0.35 × maior dimensão da seção.

```json
{ "name": "casco", "shape": "loft", "segments": 44,
  "sections": [
    { "profile": [[-30,0],[30,0],{"curve":[[60,0],[60,30],[30,40]],"segments":10},{"curve":[[0,40],[-60,30],[-60,0]],"segments":10}], "at": [0,0,0] },
    { "radius": 36, "at": [0,0,80] }
  ],
  "cap": { "start": "dome", "end": "dome" } }
```

**Sweep 3D com taper/twist** — `path` aceita `[x,y]`, `[x,y,z]`, `arc` (XY) e `curve` 2D ou 3D
(`{"curve":[[c1x,c1y,c1z],[c2x,c2y,c2z],[ex,ey,ez]],"segments":n}`). Os quadros seguem por transporte
paralelo (estável em curva 3D). `taper` varia largura/altura pelo caminho:
`0.5` (afunila até 50%) ou `[[t, escala], ...]` ou `[[t, escala_u, escala_v], ...]`, onde `t` é a fração
do **comprimento de arco** (0 = base, 1 = ponta). `twist` = graus totais ao longo do caminho.

```json
{ "name": "braco", "shape": "sweep", "profile": [[-7,-5],[7,-5],[7,5],[-7,5]], "fillet": 3,
  "path": [[62,-124,14], {"curve":[[80,-133,13],[100,-147,14],[110,-151,16]],"segments":10}],
  "taper": [[0,1.25,1.05],[0.6,0.85,0.85],[1,1.15,1.0]], "twist": 0 }
```

**Casca oca (`shell`)** — `"shell": 2.5` ou `"shell": {"thickness":2.5, "open":["bottom"]}`
(`open`: `bottom|top|front|back|left|right`, uma ou várias). Deslocamento de malha (estilo Solidify): cada
vértice externo é recuado pela interseção dos planos das faces vizinhas recuados em `thickness` (espessura
uniforme inclusive em quinas) e a borda aberta é costurada com quads. Funciona em qualquer malha fechada
(loft, sweep, subdivide...), inclusive côncava. Limite: se `thickness` passar do raio de curvatura local a
casca interna se auto-intersecta; em modelos muito densos prefira subdividir antes.

  A abertura (`open`) remove a placa plana no extremo (ex.: a base inteira numa peça apoiada em Z=0);
  a borda costurada fica em laço fechado (shell manifold). Com `subdivide` antes, o shell pode acusar
  dobras em vincos; subdivida só depois de validar no crítico.

**Suavização (`subdivide`)** — `"subdivide": 1` ou `"subdivide": {"levels":1, "crease_angle":42}`:
Catmull-Clark malha a malha (quantização 1e-4 mm), com vincos por ângulo diedral: aresta cujo ângulo entre
faces passa de `crease_angle` (graus, padrão 35) vira vinco duro; borda aberta (ex.: abertura do shell) também
conta como vinco. Canto com 3+ vincos fica fixo. `levels` 0..3 (level 3 só até 8 000 faces; limite 400 mil faces).

```json
{ "name": "casco", "shape": "loft", "sections": [...], "cap": "dome",
  "subdivide": { "levels": 1, "crease_angle": 42 },
  "shell": { "thickness": 2.5, "open": ["bottom"] } }
```

### Espelho e padrões (array)

Repetem a peça inteira (inclusive ferramentas `subtract`/`union`). As cópias viram `nome_2`, `nome_3`...

```json
{ "name": "furo", "shape": "cylinder", "radius": 5, "height": 12, "at": [43, 25, -2],
  "mirror": ["x", "y"], "op": "subtract", "target": "placa" }

{ "name": "aleta", "shape": "box", "size": [6, 30, 14],
  "array": { "count": 3, "step": [16, 0, 0] } }

{ "name": "parafuso", "shape": "cylinder", "radius": 4.5, "height": 30, "at": [25, 0, -5],
  "array": { "count": 4, "axis": "z", "center": [0, 0, 0], "angle": 360, "start": 0 },
  "op": "subtract", "target": "disco" }
```

- `mirror`: `"x"` | `["x","y"]` | `{"axis":"x","plane":0}`. Espelha no plano global (x = plane, etc.);
  dois eixos geram 4 cópias.
- `array` linear: `{"count": n, "step": [dx,dy,dz]}`.
- `array` circular: `{"count": n, "axis": "z", "center": [x,y,z], "angle": 360, "start": 0}`.
  `angle` = 360 distribui em círculo fechado; outro ângulo distribui de ponta a ponta.
- Ordem: espelho primeiro, array depois, sobre todas as cópias (limite de 400 cópias).

### Encaixe relativo (anchor)

Em vez de calcular coordenadas na mão, encaixe a peça numa face de outra peça já criada:

```json
{ "name": "tampa", "shape": "box", "size": [40, 30, 5], "anchor": "base.top" }
{ "name": "furo", "shape": "cylinder", "radius": 5, "height": 12,
  "anchor": { "ref": "placa", "face": "top", "offset": [43, 25, -8], "own": "bottom" },
  "op": "subtract", "target": "placa" }
```

- `own`: ponto da peça nova que vai na face — `bottom` (padrão), `top` ou `center`.
- `face` da peça `ref`: `top`, `bottom`, `front` (-Y), `back` (+Y), `left` (-X), `right` (+X) ou `center`.
- `offset` some depois do encaixe. A face é a da caixa envolvente da peça no estado em que ela está
  naquele ponto da lista (antes das peças seguintes).

### Tubos: juntas automáticas, plano de cortes e moldes

Tubos (`shape`: `tube`, `tubo`, `metalon`, `barra`) com `from`/`to` e sem `rotate`/`at`/`scale`/
`array`/`anchor`/`path`/`subdivide`/`shell` recebem **juntas automáticas** ao serem construídos:

- **Canto em L** (ponta a até 3 mm de outra ponta): **esquadria** (*miter*) nos dois tubos; o ângulo
  do corte em relação à seção reta é metade do ângulo entre os tubos (canto de 90° → 45°).
- **Junta em T** (ponta a até 3 mm do meio de outro tubo, em 4%..96% do comprimento dele): **sela**
  (*cope/fishmouth*) com recuo igual à dimensão transversal do tubo de referência (`r` do redondo ou
  `max(larg, alt)/2` do metalon). Só se aplica se o tubo tiver comprimento maior que `2*recuo + 10 mm`.
- Sem junta: corte reto 90°.

O relatório traz `pipe_cuts` (JSON) e as seções "BOM de tubos (cortes)" e "Plano de cortes de tubos"
(texto). O mesmo cálculo está em `forja cortes cena.json [--out PASTA]`, no RPC `{"cmd":"cortes_tubos"}`
e na ferramenta MCP `forja_pipe_cuts`.

```json
{
  "count": 2, "special_cuts": 2, "total_length_mm": 270, "total_length_m": 0.27,
  "tubes": [
    { "part": "a", "profile": "tubo Ø20x2 mm", "shape": "round", "material": "pla",
      "length_axis_mm": 100, "length_min_mm": 90, "length_max_mm": 110,
      "from": [0,0,50], "to": [100,0,50], "direction": [1,0,0],
      "ends": [
        { "end": "from", "cut": "square", "angle_deg": null, "recess_mm": 0, "ref_part": null, "ref_profile": null },
        { "end": "to", "cut": "miter", "angle_deg": 45, "recess_mm": 0, "ref_part": "b", "ref_profile": "tubo Ø20x2 mm", "template_id": 1 }
      ] }
  ],
  "templates": [
    { "id": 1, "type": "miter", "profile": "tubo Ø20x2 mm",
      "description": "esquadria de 45° em tubo Ø20x2 mm (linha de corte desenvolvida; desnivel total 40 mm)",
      "perimeter_mm": 62.83, "range_mm": [-20, 20], "amplitude_mm": 40 }
  ]
}
```

- `ends[].cut`: `square` | `miter` (com `angle_deg`) | `cope` (com `recess_mm`); `ref_part`/`ref_profile`
  apontam o tubo da junta; `template_id` aponta o molde em `templates` (quando existe).
- `length_axis_mm` = comprimento no eixo (subtrai os recuos de sela); `length_min_mm`/`length_max_mm` =
  faixa da linha de corte (esquadria: ± `r_max * tan(ângulo)`; sela: recuo).
- **Moldes desenvolvidos** (`moldes_tubos.png`, um painel numerado por molde, fundo escuro):
  esquadria: altura `h = tan(ângulo) * x` ao longo do contorno desenvolvido; sela em tubo de
  referência redondo: `h = sqrt(R² - y²) - R`; sela em face plana (referência retangular) não gera
  molde — o corte é reto com recuo. A escala do desenho é uniforme (mm → px, não distorce o ângulo);
  o número do painel é o `template_id`. O relatório lista cada molde por número e descrição.
- Limite: o plano cobre tubos retos definidos por `from`/`to` (não calcula plano para tubos curvos via
  `path`/`bend_radius`); os moldes são o desenvolvimento proporcional do contorno, não um arquivo de
  corte CNC.

### Crítico (qualidade antes de exportar)

```json
"critico": { "ativo": true, "manifold": true, "auto_intersecao": true, "espessura_min": 0.8, "bloquear": true }
```

- `manifold`: arestas não-manifold (mais ou menos de 2 faces); `auto_intersecao`: triângulos que se
  cruzam na mesma peça (encosto de rim de furo/T-junction não conta); `espessura_min` (mm, padrão 0.8):
  parede fina demais por amostragem de raios normais.
- `bloquear: true` (padrão): se houver erro, STL/OBJ/3MF **não** são gerados, `relatorio.json` traz
  `"blocked": true`, o `run` sai com código 1 e o texto avisa "EXPORTAÇÃO BLOQUEADA pelo crítico".
  As vistas PNG continuam sendo geradas para você ver o problema.
- `ativo: false` desliga os três checks e o bloqueio; `"manifold": false` ou
  `"auto_intersecao": false` desligam cada check individualmente, e `"espessura_min": 0` (ou um
  valor menor) afrouxa o limite de parede. `bloquear: false` mantém o diagnóstico sem bloquear
  (é o que o exemplo `drone.json`, de estresse, usa).
- O relatório tem `critic` (por peça: triângulos, arestas ruins, pares auto-intersectantes, espessura
  mínima, erros) e `blocked`.

### Materiais, massa e centro de gravidade

Cada peça pode ter `"material": "..."` (id ou apelido). Sem material na peça vale `esforco.material` da
cena e, sem ele, `pla`. Materiais embutidos (`critic::MATERIAIS`):

| id | material | E (MPa) | fy (MPa) | densidade (g/cm³) |
|---|---|---|---|---|
| `pla` | PLA | 3500 | 50 | 1.24 |
| `petg` | PETG | 2200 | 48 | 1.27 |
| `petg-cf` | PETG-CF (Carbono) | 5200 | 60 | 1.29 |
| `abs` | ABS | 2300 | 40 | 1.04 |
| `asa` | ASA | 2100 | 42 | 1.07 |
| `pc` | Policarbonato (PC) | 2400 | 65 | 1.20 |
| `nylon` | Nylon / PA12 | 1800 | 45 | 1.01 |
| `tpu` | TPU 95A | 26 | 20 | 1.21 |
| `aluminio` | Alumínio 6061-T6 | 69000 | 270 | 2.70 |
| `aco` | Aço 1020 | 205000 | 350 | 7.85 |
| `aco4130` | Aço 4130 (Cromoly) | 205000 | 460 | 7.85 |
| `inox304` | Aço Inox 304 | 193000 | 215 | 8.00 |
| `fibra_vidro` | Fibra de Vidro (G10/FRP) | 22000 | 240 | 1.85 |
| `madeira` | Compensado Naval | 10000 | 35 | 0.65 |

Apelidos comuns são aceitos (`aço`, `steel`, `al`, `6061`, `cromoly`, `cf`, `pa12`...). A massa de cada
peça sai de `volume x densidade` (e `esforco.infill` reduz a densidade efetiva: `0.25 + 0.75*infill`).
O total traz massa (g e kg) e centro de gravidade `cg_mm`; `stability` mostra o deslocamento do CG em
relação ao centro da caixa envolvente, a excentricidade `%` e `balanced` (`true` se < 15% em X e Y).

### Diagnóstico por peça e por cena

```json
{ "name": "tampa", "shape": "box", "size": [40,30,5], "anchor": "base.top",
  "mate": { "ref": "base", "folga": 0.2 },
  "frame": { "origem": [0,0,0], "eixo": [0,0,1] } }
```

- `mate`: distância mínima real até a peça `ref` comparada com `folga` (padrão 0.2 mm): `ok`, `colide`
  (penetrou) ou `folga insuficiente` (distância menor que a pedida). Gera alerta e sai em `mates`
  e no texto.
- `frame`: nó de montagem da peça (`origem`/`eixo`) — sai em `frames`.
- `cortes` (na cena): `[{"eixo":"z","pos":24}]` gera `corte_<eixo><pos>.png` e comprimentos da seção;
  cada peça também aceita `secao` via RPC `{"cmd":"secao","eixo":"z","pos":24}`.
- `esforco` (na cena): `{"carga_n":10,"material":"pla","eixo":"y","engaste":false,"infill":1.0}`
  estima tensão, flecha e massa por peça usando a seção real (viga engastada ou simplesmente apoiada,
  carga no eixo escolhido ou na maior dimensão da peça, com `infill` reduzindo E/fy/densidade). Sai
  em `effort` e no texto; serve de orientação preliminar, não substitui FEA.
- **Conectividade**: grafo de contato entre peças visíveis (tolerância 1.5 mm) — lista peças soltas
  ("floating") e o gap até o conjunto principal. Sai em `connectivity` e no texto.
- **DFM 3D (impressão FDM)**: percentual de superfície em overhang > 45° e > 60° e área de contato
  com a mesa (`dfm_3d`), com flags e sugestão de orientação (ferramenta MCP `forja_suggest_orientation`).
- **Clearances**: pares de peças a menos de 12 mm, com distância mínima real.
- **Colisões**: pares que se penetram (com volume de interseção quando a BSP dá conta; ver limites).

### Diálogo com a cena (`situacao` / `forja_status`)

`{"cmd":"situacao"}` (ou `forja situacao cena.json`, ou MCP `forja_status`) lê o último relatório e
responde em texto e JSON:

- **summary**: `OK`, `ATENCAO` (há algo a revisar) ou `EXPORTACAO BLOQUEADA`;
- **fits_ok** / **fits_failed**: encaixes (`mate`) que passam e os que colidem ou têm folga curta;
- **overlaps**: cada par que se sobrepõe com `adjustment`: eixo e `delta_mm` para afastar uma peça
  (ou trocar por `"op": "union"`/`"subtract"`);
- **weak_points**: peças com fator de segurança (FS) baixo no `esforco` (agrupadas por família no texto);
- **thin_walls**: paredes perto do `espessura_min`; **floating**: peças sem encaixe e longe (> 2 mm) das outras;
- **next_actions**: lista pronta do que corrigir, na ordem; **views**: caminhos das imagens.
- `vistas` e `explodida` (RPC) e as ferramentas MCP `forja_views`/`forja_exploded` entregam os PNGs;
  na vista explodida, peças aninhadas dentro de outra (ex.: bateria no casco) saem para cima.

### Catálogo de peças e lojas (`catalogo`)

Peças prontas com dimensões, peso, especificações e **links de compra** (busca no Mercado Livre e
AliExpress; componentes de drone também na GetFPV): `bateria` (LiPo 1S/3S/4S/6S, Li-ion 3S 18650),
`motor` (0802 whoop até 2216 de asa), `helice` (2", 3", 5", 10"), `esc`, `controladora`, `camera`,
`vtx`, `antena`, `receptor`, `gps`, `servo` (SG90, MG996R).

```json
{ "name": "bateria", "catalogo": "lipo_4s_1300", "at": [0, 0, 2.9] }
{ "name": "motor", "catalogo": "motor_2207_1750kv", "at": [114, -152, 23], "mirror": ["x", "y"] }
{ "name": "chumbo", "shape": "box", "size": [30,20,5], "peso_g": 120 }
```

- Se `shape`/`size`/`radius`/`height`/`color` não forem declarados, vêm do item (dá para
  sobrescrever: ex. bateria do catálogo com `size` próprio).
- O **peso real** do item (g) substitui densidade × volume na massa, no CG, na estabilidade e no
  voo (`mass_source: "catalogo/peso"` no relatório). `peso_g` faz o mesmo para peças avulsas.
- Consultar: CLI `forja catalogo [busca] [--categoria X] [--json]`, RPC `catalogo`, MCP `forja_catalog`.
- Os valores são típicos de referência e os links são de busca — confira o anúncio.

### Encaixes prontos: `battery_tray`, `dovetail`, `snap_clip`

- **`battery_tray`** — berço aberto em cima para uma bateria: `{"catalogo":"lipo_4s_1300"}` (ou
  `"size":[x,y,z]` da bateria), `folga` (padrão 0.5, por lado), `parede` (2.0), `thickness` (piso,
  padrão = `parede`), `height` (altura das paredes, padrão = bateria + folga + parede).
- **`dovetail`** — trilho/cauda de andorinha: `size:[largura, altura, comprimento]` (perfil em XY,
  comprimento em Z), `tipo:"macho"` (padrão) ou `"femea"` (canal que recebe o macho), `angle`
  (padrão 60°), `folga` (0.25), `parede` (2.5, só na fêmea). O macho encosta na fêmea como
  `mate` de distância igual à folga.
- **`snap_clip`** — clipe "C" (abracadeira) para tubo/cabo: `radius` (raio do tubo), `parede`
  (2.0), `height` (largura do clipe, 8), `abertura` (fenda frontal, padrão 0.8 × diâmetro
  interno), `folga` (0.2).
- Somados aos fixadores ISO (`bolt_hole`, `hex_nut`, `bolt`), `anchor` e `mate`, cobrem encaixes
  por folga, trilho deslizante, clipe e parafuso.

### Voo, aerodinâmica e sustentação (`voo`)

Declare `"voo": {...}` na cena (campos todos opcionais) e/ou use motores, hélices e bateria do
catálogo:

```json
"voo": { "cd": 1.0, "area_m2": 0.02, "velocidades_kmh": [20, 40, 60],
         "asa": { "envergadura_mm": 1200, "corda_mm": 200, "cl_max": 1.2 } }
```

- **Multirotor** (com peças `motor`/`helice`/`bateria` do catálogo): nº de motores, empuxo máximo
  (g e N), **empuxo/peso (T/W)**, % de acelerador no hover, corrente de hover, **autonomia
  estimada** (80% da capacidade), carga de disco (N/m²), velocidade de passo (kv × tensão × passo).
- **Aerodinâmica**: Cd, área frontal (`area_m2` informada ou estimativa 0.30 × largura × altura da
  caixa envolvente), arrasto e potência em cada velocidade, **velocidade terminal** e velocidade
  máxima nivelada (empuxo = arrasto, limitada pela velocidade de passo).
- **Sustentação (asa)**: área, alongamento, **velocidade de perda (stall)**, e por velocidade:
  sustentação máxima (N e g), CL necessário e se sustenta o peso.
- Alertas automáticos (entram em `voo.alerts`, no texto, no `situacao` e nos `alerts`): T/W < 1.1
  (não levanta) ou < 2, hover > 70%, autonomia < 4 min, carga de disco > 350 N/m², corrente de
  hover acima do limite da bateria, velocidade máxima perto/abaixo do stall, asa que não sustenta.
- É uma estimativa analítica (não CFD nem FEA): serve para comparar escolhas de motor/hélice/bateria.

### Lista de compras (BOM) e fiação (`bom`)

`report.bom` (CLI `forja bom`, RPC `bom`, MCP `forja_bom`) monta a lista pronta a partir das peças:

- **comprar**: peças com `catalogo` agrupadas pelo id (qtd, peso unitário/total, specs, links de
  Mercado Livre/AliExpress/GetFPV);
- **imprimir**: peças próprias (sem catálogo) com material, volume e massa;
- **fios**: ligações prováveis entre componentes elétricos (motor → ESC/controladora, bateria →
  ESC/controladora, controladora → ESC/receptor/GPS/VTX, servo → receptor, câmera → VTX/controladora,
  VTX → antena). Bitola AWG pela corrente de pico (24 a 10 AWG; 26 AWG para sinais; coaxial na
  antena) e comprimento = distância entre centros × 1,35 + 40 mm (rota + folga), arredondado a 10 mm;
- **alertas**: bateria acima/abaixo das células do motor, corrente máxima dos motores acima da
  descarga do pack (mAh × C), ESC abaixo da corrente do motor ou da soma, ESC a menos que o nº de
  motores, motor sem ESC/controladora, falta de bateria.
- Também grava `bom.csv` na pasta de saída (compras e peças a imprimir, com links).

## Saída

- `vistas.png` — folha 2x2 (frente | lado / topo | isométrica); cada vista também sai em `vista_*.png`.
- `explodida.png` — vista explodida em isométrica (peças afastadas do centro do conjunto).
- `relatorio.txt` / `relatorio.json` — por peça: tamanho, caixa envolvente, volume, massa, CG, área,
  triângulos; no total: tamanho, volume, massa, triângulos; colisões, alertas, crítico, `blocked`,
  `clearances`, `mates`, `frames`, `bom_tubes`, `pipe_cuts`, `stability`, `dfm_3d`, `connectivity`,
  `effort`, `voo` (multirotor, aerodynamics, lift, alerts).
- `modelo.stl` (binário, mm) e `modelo.obj` (um grupo por peça) — não gerados se o crítico bloquear.
- `modelo.3mf` — 3MF multi-corpo (um objeto por peça, metadados Forja: tolerância/material).
- `modelo_blender.obj` — OBJ em metros, Y-up, para importar direto no Blender.
- `corte_*.png` — cortes declarados em `cena.cortes` (ou `forja secao`).
- `moldes_tubos.png` — moldes desenvolvidos dos cortes de tubos (esquadria/sela), quando há moldes.

## Exemplos

- `exemplos/simples.json` — bloco com furo.
- `exemplos/suporte.json` — base + parede + boss + furos (contato tangente não gera falso positivo de colisão).
- `exemplos/flange.json` — flange com pescoço, cone e 4 furos em padrão circular (um `array` só).
- `exemplos/drone.json` — drone quadricóptero montado à mão num teste de estresse (30 peças), com
  `critico.bloquear: false` para o estresse não travar a exportação.
- `exemplos/drone_fpv.json` — carcaça de drone FPV oca: loft com perfis Bézier + `cap:"dome"` +
  `shell` (aberta embaixo), braços em sweep 3D com `taper`, motores/hélices, bateria/controladora/
  câmera dentro da cavidade; motores, bateria, controladora, câmera e antena do catálogo e bloco
  `voo` ativo (T/W, hover, autonomia, velocidade máxima).
- `exemplos/encaixes.json` — base + `battery_tray` para `lipo_4s_1300` + trilho `dovetail`
  macho/fêmea + `snap_clip` num tubo, com mates de folga.
- `exemplos/triciclo_eletrico.json` — chassi de triciclo elétrico com `params` e 21 tubos
  (`tube`/metalon): 14 com corte especial (esquadria/sela), gera `moldes_tubos.png` com 7 moldes.

## Decisões do núcleo (e limites)

- **Geometria:** malha poligonal com booleanas CSG (tipo Blender), não B-Rep paramétrico
  (tipo AutoCAD/FreeCAD). Exporta `.stl`, `.obj`, `.3mf` e `.obj` para Blender; **não** exporta
  `.step`, não tem cotas/restrições paramétricas nem histórico de features.
- **Booleanas:** crate `csgrs` 0.15.2 (BSP), com `f64`, **embutido em `vendor/csgrs` com uma correção local**: em `f64` o
  EPSILON do crate é 1e-12, menor que o ruído de planos recalculados (~1e-11 em peças de ~100 mm); um polígono
  podia ficar classificado "na frente" do próprio plano e o BSP recursava para sempre (stack overflow em
  sweep/loft dentro de booleanas). O patch usa tolerância 1e-9 em `vendor/csgrs/src/plane.rs` (`split_polygon`).
  A versão mais nova do crate (0.16+) não resolve dependência hoje (`core2 0.4` foi retirado do crates.io).
- **Loft/sweep na BSP:** faces tortas viram triângulos e tampas grandes são trianguladas, porque a BSP do
  csgrs é sensível a polígonos não planos.
- **Loft/sweep:** o Forja monta as faces (quads/triângulos) e usa o `csgrs` só para booleanas.
  Loft interpola em linha reta entre seções (o perfil de cada seção pode ter curvas Bézier; o comprimento
  é interpolado linearmente, sem spline entre seções); sweep segue o caminho 2D/3D com quadro estável
  (transporte paralelo; junções fazem quina, sem arredondar o cotovelo). Fillet/chanfro são de perfil 2D
  (cantos de placas/perfis), não de arestas 3D de qualquer sólido.
- **Shell/subdivide:** são operações de malha (sem booleana): shell por recuo de planos vizinhos (limite:
  auto-interseção quando `thickness` passa do raio de curvatura local) e subdivide Catmull-Clark com vincos
  por ângulo. `subdivide` vem antes de `shell`: a casca sai com a espessura da superfície já suavizada.
- **Colisão em malhas densas:** acima de 4 000 polígonos somados a BSP do csgrs pode estourar a pilha;
  nesses pares a colisão usa teste direto (vértice/centroide dentro + aresta cruzando face). Esse teste
  trata **contato como contato, não colisão**: faces encostadas, tangência e arestas compartilhadas não
  contam; só há colisão com penetração real. O volume de sobreposição não é calculado nesses pares (o
  relatório diz só "se sobrepõem"). Para booleanas (`union`/`subtract`/`intersect`) com outra peça,
  prefira aplicar o corte na peça-base antes de subdividir.
- **Tubos:** as juntas automáticas são aplicadas na geometria (`scene.rs`) e descritas pelo mesmo
  critério em `tubos.rs` (plano de cortes/moldes). O comprimento no eixo e a faixa de corte são
  calculados a partir dos segmentos `from`/`to`, não medidos na malha booleanizada.
- **Leitura da cena:** um único caminho (`scene::interpretar_cena`) para CLI, servidor, hot-reload e
  MCP: remove BOM UTF-8, expande `params`/`$var`/`=expr` e só então desserializa.
- **Render:** rasterizador próprio com z-buffer e contorno por diferença de profundidade/normal (crate `png` para gravar).
  Não depende de GPU nem de janela. O 3D interativo do viewer usa Three.js (arquivo embutido no exe, sem CDN).
- **Script:** a cena é o script (JSON + expressões em `params`). Ainda não há Rhai/Lua embutido.
- **Cores por peça** (não por face); sem textura, sem materiais PBR.

## Estrutura

- `src/main.rs` — CLI (`run`, `serve`, `novo`, `secao`, `cortes`, `mcp`, ajuda), leitura da cena.
- `src/scene.rs` — leitura da cena (`interpretar_cena`) e avaliação (formas, perfis, loft/sweep, transformações, anchor, mirror/array, booleanas, juntas de tubos).
- `src/params.rs` — expansão de `params` e expressões (`$var`, `=expr`, funções).
- `src/hardware.rs` — tabela de fixadores métricos (M2..M12: folga, rosca, inserto, cabeça).
- `src/critic.rs` — crítico (manifold, auto-interseção, espessura), DFM 3D, materiais, esforço, conectividade, orientação.
- `src/tubos.rs` — plano de cortes de tubos, moldes desenvolvidos e `moldes_tubos.png`.
- `src/geom.rs` — sólidos, triângulos, métricas, caixa envolvente, colisão densa, STL/OBJ/3MF.
- `src/render.rs` — vistas por software.
- `src/report.rs` — relatório JSON + texto.
- `src/server.rs` — HTTP, viewer, RPC, hot-reload e geração de `moldes_tubos.png`.
- `src/mcp.rs` — servidor MCP via stdio.
- `src/viewer.html` — viewer local (3D interativo + vistas + relatório, atualiza sozinho).
- `src/three.module.min.js` — Three.js 0.160 embutido para o viewer.
- `vendor/csgrs/` — csgrs 0.15.2 com o patch do `plane.rs` (licença MIT).
- `exemplos/` — `simples.json`, `suporte.json`, `flange.json`, `drone.json`, `drone_fpv.json`, `triciclo_eletrico.json`.

## Testes

`cargo test --release` cobre: juntas de tubos (L → esquadria 45°, T → sela com recuo), colisão densa
(contato não colide, penetração colide), leitura com BOM + `params`, contato base/parede do `suporte`,
formas/shell/subdivide/loft/sweep, entre outros (20 testes).
