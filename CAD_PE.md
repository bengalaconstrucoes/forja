# Materiais, solar e orçamento

Abra o visualizador local com `forja serve exemplos/cad_pe.json`. A página abre no endereço exibido no terminal. Clique em uma peça para selecioná-la. Use o modo Medir para escolher dois pontos, ajuste a explosão ou ative a cor por material. A seção por Z fica nos controles do visor. O modelo é desenhado localmente com WebGL e a biblioteca Three.js incluída no projeto.

## Materiais e preços

A biblioteca mostra densidade, propriedades mecânicas e térmicas nominais quando disponíveis. Os valores servem para estudos preliminares e variam por fabricante, orientação e temperatura. Concreto, cimento e brita têm dados limitados e não habilitam cálculo estrutural específico. A massa de granel usa densidade aparente estimada.

Os preços de referência PE são amostras datadas de tabelas SINAPI reproduzidas por [OPIC](https://opic.exxata.com.br/sinapi/pe), [Buscador SINAPI](https://buscadorsinapi.com.br/pe/insumo/1379-cimento-portland-composto-cp-ii-32) e [OrçaCerto](https://orcacerto.app.br/preco/estado/pe/). Consulte também a [CAIXA](https://www.caixa.gov.br/poder-publico/modernizacao-gestao/sinapi/Paginas/default.aspx). As referências não são cotações em tempo real. Para preços de sua cidade, selecione o material, informe unidade, valor e fonte e aplique ao orçamento. Não se deve usar preço de CA-50 para outras ligas.

## Estudo solar

Informe consumo, horas de sol pleno, rendimento, potência e área do módulo. Os números iniciais são exemplos. Consulte o [Atlas Brasileiro de Energia Solar do INPE](https://labren.ccst.inpe.br/atlas_2017.html) para a irradiação local. Área disponível e tarifa são opcionais. A referência de custo instalado é R$ 2,91/Wp para um sistema de 4 kWp em junho de 2026, conforme [Sebrae](https://energiaenegocios.rn.sebrae.com.br/projeto-de-energia-solar-preco/). É uma referência nacional. Substitua pelo preço cotado em PE quando disponível.

Adicionar módulos 3D cria caixas conceituais com as dimensões informadas, até 100 módulos por operação. A disposição não considera sombras, inclinação, afastamentos, estrutura ou instalações elétricas. A estimativa de geração usa 30 dias por mês e não calcula compensação tarifária ou baterias. Informe a massa real do módulo para estimar o peso da cena.

## Orçamento

O orçamento usa volumes ou massas dos sólidos visíveis, conforme a unidade do preço. Perdas incidem sobre quantidades de materiais. Reserva incide sobre o subtotal e taxas sobre subtotal mais reserva. Informe mão de obra, frete e ferramentas, inclusive zero quando comprovadamente não se aplicarem. Preços ausentes aparecem como pendências. Itens adicionais podem ser declarados em `orcamento.itens` no JSON. O custo solar instalado é incluído uma única vez quando a opção correspondente está ativa.

Calcule no painel e baixe o CSV. Aplicar à cena mantém os dados na sessão. Use Baixar cena JSON para salvar as alterações. A CLI também oferece `forja materiais_pe`, `forja solar exemplos/cad_pe.json` e `forja orcamento exemplos/cad_pe.json`.
