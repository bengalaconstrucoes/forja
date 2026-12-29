# Análises térmica e aerodinâmica

As duas análises são opcionais. Veja `exemplos/caixa_termica.json` e execute
`forja run exemplos/caixa_termica.json --sem-render`. Os resultados aparecem no
texto, em `report.termica` e `report.aerodinamica` e na resposta de `situacao`.
O esquema MCP também descreve os campos. Cenas existentes continuam válidas.

## Térmica

Informe potência dissipada em W, temperatura ambiente em °C, área de troca em
mm², coeficiente de convecção em W/(m²·K) e calor específico em J/(kg·K).
`massa_g` é opcional e usa a massa total visível da cena quando omitida.
Para incluir condução, informe `espessura_mm` e `condutividade_w_mk`.
`inicial_c` e `tempo_s` habilitam a estimativa transitória. `limite_c` gera
um alerta se o equilíbrio ultrapassar a temperatura informada.

O modelo assume potência e propriedades constantes, uma única área e
resistências de condução e convecção em série. A capacidade térmica é
concentrada em um único nó. Radiação, contatos, ventilação variável e pontos
quentes locais ficam fora do cálculo. Valide a estimativa com medições.

## Aerodinâmica

Informe `cd` e `velocidades_kmh`. `eixo` indica a direção do fluxo e aceita
`x`, `y` ou `z`. Sem `area_m2`, usa-se a área do retângulo projetado da caixa
envolvente da cena. `comprimento_mm` pode substituir a dimensão no eixo do
fluxo para Reynolds. A densidade e a viscosidade padrão representam ar em
condições próximas ao nível do mar e podem ser substituídas por
`densidade_kg_m3` e `viscosidade_pa_s`.

A tabela calcula pressão dinâmica, arrasto e número de Reynolds. O usuário
deve fornecer um Cd apropriado à geometria e à área de referência. A caixa
envolvente é uma aproximação, especialmente para formas vazadas. O cálculo
não resolve o escoamento nem substitui ensaios ou simulação CFD.
