# Projetos e vídeos de montagem

O agente que controla o Forja pode converter um pedido em uma cena e preencher
`projeto`. O executável avalia a geometria, organiza o dossiê e gera o vídeo a
partir dos dados declarados. Ele não interpreta linguagem natural sozinho.

## Executar

```powershell
forja pacote exemplos/banco_praca.json --out pacote_banco
forja pacote exemplos/banco_praca.json --out pacote_banco_sem_video --sem-video
```

Use uma pasta de saída nova. O pacote contém `dossie.md`, `dossie.json`, a pasta
`arquivos` com modelos e vistas, e `montagem.mp4` quando solicitado. A exportação
3MF respeita o bloqueio do crítico geométrico. O vídeo precisa de `ffmpeg` no PATH
com `drawtext` e `libx264`. Se necessário, configure `FORJA_FONT` com o caminho
de uma fonte TTF. Se o vídeo falhar, o dossiê permanece e o comando retorna erro.

No MCP, use `forja_pacote` depois de definir a cena. No HTTP, envie
`{"cmd":"pacote","video":true}` para `/rpc`. O servidor cria uma pasta nova
sob sua saída. A geração do vídeo é síncrona e pode demorar.

## Campos do projeto

Veja `exemplos/banco_praca.json`. Dentro de `projeto`, `objetivo` descreve o uso,
`contexto` registra as condições locais e `entradas` registra dados com `nome`,
`valor`, `fonte` e `confirmado`. Dados sem confirmação viram pendências.
`requisitos` aceita `descricao` e `limite_xyz_mm` opcional. O limite compara a
caixa externa da cena. Requisitos sem limite ficam para revisão manual.
`compras` contém `item`, `quantidade`, `unidade`, `especificacao` e `fonte`
opcional. `etapas` contém `titulo`, `instrucao`, `verificacao` e `partes`
opcional, com nomes de sólidos a mostrar no vídeo. `revisoes` lista verificações
pendentes. As imagens de etapas mostram as peças nas posições da cena.

O vídeo usa slides com textos e vistas das peças. Ele não demonstra movimentos
de montagem, não inclui narração e não substitui desenhos técnicos aprovados.
Os arquivos 3MF representam a geometria fornecida. A aprovação estrutural,
elétrica, dimensional de cavidades e de segurança exige revisão e testes reais.
O exemplo de banco é um estudo preliminar, com estrutura e fixações a dimensionar.
