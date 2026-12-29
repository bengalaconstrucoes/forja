# Engenharia, compras e fabricação

O exemplo `exemplos/engenharia_demo.json` reúne valores ilustrativos. Os modelos
físicos são independentes da geometria CAD, exceto as verificações dimensionais
que referenciam peças e a exportação OpenFOAM. Substitua as hipóteses antes de usar.

## Executar

```powershell
forja run exemplos/engenharia_demo.json --sem-render --out saida_demo
forja pacote exemplos/engenharia_demo.json --out pacote_demo
forja corrigir cena.json cena_candidata.json
forja buscar_compras "madeira para exterior" "Glória do Goitá PE"
```

O pacote exige uma pasta nova. `--sem-video` desativa vídeos. O vídeo 3D usa as
peças de `projeto.etapas[].partes` em sequência, com legendas e deslocamento
vertical até a posição final. Ele não verifica colisões ao longo do movimento.
Para voz, declare `projeto.narracao: true`. No Windows é necessária uma voz
portuguesa instalada no sistema. Nos demais sistemas é necessário `espeak`.
FFmpeg com `libx264` é necessário para vídeo. O vídeo de slides também usa
`drawtext` e uma fonte TTF disponível via `FORJA_FONT` quando necessário.

O pacote inclui vistas ortográficas em SVG com cotas gerais, desenhos por peça
em `arquivos/desenhos_pecas` com índice, CSV de envelopes,
modelos, relatórios e, quando houver campos numéricos, arquivos VTK para ParaView.
As vistas incluem arestas ocultas. As cotas gerais não definem tolerâncias de
usinagem, detalhes de união ou compensação de ferramenta. Planos de tubos
existentes continuam disponíveis no relatório.

## Encaixes e correções

Cada entrada de `engenharia.encaixes` declara `parte`, dimensões da cavidade
`cavidade_xyz_mm`, tolerâncias máximas absolutas `tolerancia_parte_mm` e
`tolerancia_cavidade_mm`, e folga mínima por face `folga_por_lado_mm`. A análise
compara caixas alinhadas aos eixos globais no pior caso. Opcionalmente,
`alvo_geometria` e `folga_geometrica_min_mm` verificam distância estimada e
sobreposição com outra peça. A distância da malha é aproximada.

`limites_parametros` associa nomes a intervalos `[mínimo,máximo]`.
`corrigir` cria uma cópia e limita os parâmetros numéricos. Para sugerir aumento
de cavidade automaticamente, declare `parametros_cavidade` com três nomes e use
referências diretas como `"$cav_x"` em `cavidade_xyz_mm`. Os parâmetros precisam
ter limites declarados e devem controlar também a geometria da cavidade. A
correção respeita o máximo e reavalia o candidato. Confira as pendências e a
geometria antes de fabricar. O comando nunca sobrescreve o arquivo de origem.
Com `bloquear_falhas: true`, falhas nos critérios de engenharia bloqueiam a
exportação dos modelos. O padrão é apenas alertar.

## Modelos numéricos

- `viga_fem` resolve uma viga Euler–Bernoulli linear 1D de seção retangular.
  Informe dimensões em m, módulo e escoamento em Pa, cargas em N/m e N,
  `apoio` como `engaste` ou `biapoiada`. A carga pontual atua na ponta ou no
  centro, respectivamente. O resultado fornece deslocamento nodal, momento,
  tensão e fator estimado. `elementos` deve ser par, entre 2 e 40.
- `vibracao` usa massa, rigidez, razão de amortecimento, frequência e força
  harmônica de um grau de liberdade. `fadiga` aplica Goodman linear a tensões
  e resistências informadas. Não estima vida em ciclos.
- `placa_termica` resolve difusão 2D em placa retangular com bordas isotérmicas e
  fonte volumétrica constante. Use as unidades indicadas nos nomes dos campos.
- `cavidade_fluido` resolve uma cavidade 2D com tampa móvel pelo método de função
  de corrente e vorticidade. É um modelo laminar didático limitado a Re ≤ 100.
  O relatório traz o resíduo de Poisson e os campos. A convergência temporal e
  de malha precisa ser estudada.

Esses modelos não substituem análise estrutural 3D, ensaio de fadiga ou validação
de segurança. Verifique materiais, cargas, apoios e condições de contorno.

## OpenFOAM

`engenharia.openfoam` exporta um caso inicial para OpenCFD `simpleFoam`, com
`parte`, `dominio_min_mm`, `dominio_max_mm`, `celulas`, `velocidade_m_s` no eixo X
e `viscosidade_cinematica_m2_s`. A superfície deve estar fechada e inteiramente
dentro do domínio. O pacote cria o STL em metros e os dicionários de malha e
solução. O executável não inicia o solucionador. No ambiente OpenFOAM, revise o
caso e execute `blockMesh`, `snappyHexMesh -overwrite`, `checkMesh` e `simpleFoam`.
O caso inicial é laminar e estacionário. Verifique patches, qualidade de malha,
regime, convergência e independência de malha. A compatibilidade entre versões
precisa ser confirmada no ambiente instalado.

Referências [snappyHexMesh](https://doc.openfoam.com/2312/tools/pre-processing/mesh/generation/snappyhexmesh/)
e [simpleFoam](https://doc.openfoam.com/2312/tools/processing/solvers/rtm/incompressible/simpleFoam/).

## Compras

`suprimentos.cotacoes` aceita `item`, `fornecedor`, `unidade`, `moeda`,
`preco_unitario`, `frete_por_unidade`, `data` no formato AAAA-MM-DD, `url` e
`disponivel` opcionais. A comparação usa preço mais frete dentro do mesmo item,
unidade e moeda. Os valores são declarados e precisam ser atualizados.
Quando há itens correspondentes em `projeto.compras`, o relatório inclui uma
estimativa de orçamento por moeda e os itens sem cotação compatível.

`buscar_compras` e a ferramenta MCP `forja_buscar_compras` pesquisam fontes na
web mediante solicitação explícita. Requerem `curl` e a variável de ambiente
`BRAVE_SEARCH_API_KEY`. A busca retorna links e trechos, sem garantir preço ou
estoque. Confirme as condições na fonte e registre as cotações no projeto.
[Documentação da API](https://api-dashboard.search.brave.com/documentation/services/web-search).
