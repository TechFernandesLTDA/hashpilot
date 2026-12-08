# Cotação da PRL e recomendação de venda

O HashPilot mostra o preço atual da Pearl (PRL) em reais e dólares, a variação de 24 horas, 7 e 30 dias e uma recomendação de venda para quem minera. O cálculo é feito pelo `hashpilot market advice` (Rust); o painel só exibe o resultado na aba **Rendimentos** (cartão "Venda de PRL") e no resumo da bandeja.

**Não é recomendação financeira; o preço da PRL oscila muito.** As regras são fixas e públicas (abaixo). Ninguém, nem a IA, escolhe a ação de outro jeito.

## Fontes de preço

1. CoinGecko pública, `coins/pearl-2/market_chart` em BRL e em USD, 90 dias, de hora em hora, com volume. São duas consultas, reaproveitadas por 30 minutos no `market-chart-cache.json` da pasta de estado (o painel consulta a cada 15 minutos, muito abaixo do limite gratuito).
2. Se a CoinGecko falhar: o mesmo cache, com até 7 dias, e um aviso.
3. Sem cache: as cotações que o HashPilot gravou a cada minuto no `history.sqlite3` desde 24/10/2026 (sem volume). A confiança cai um nível.
4. Sem nenhuma fonte: "Sem dados de preço". Dado ausente nunca vira zero.

O preço atual é o mais novo entre o último ponto da série e a cotação de 60 s do coletor de rendimentos (`finance-cache.json`).

## Indicadores

Calculados sobre os fechamentos diários em reais (último preço de cada dia no fuso do computador):

| Indicador | Uso |
|---|---|
| MM7 e MM30 | Tendência: queda se MM7 < 98% da MM30 e o preço está abaixo da MM7; alta no caso simétrico; senão, lateral |
| RSI de 14 dias (Wilder) | Acima de 70: sobrecomprado; abaixo de 30: sobrevendido |
| Bandas de Bollinger de 20 dias (2 desvios) | Preço acima da banda superior é sinal de topo |
| Percentil de 60 dias | Fatia dos fechamentos dos últimos 60 dias abaixo ou igual ao preço atual |
| Faixa de 60 dias | 0 = mínima, 100 = máxima (horárias) |
| Queda desde a máxima de 60 dias | Motivo mostrado ao usuário |
| Volume / média de 30 dias | Só informativo |

## Regras (na ordem)

1. Sem cotação: **Sem dados**.
2. Menos de 15 dias de fechamento: **parcela pequena (10%)**, confiança baixa.
3. Preço abaixo da mínima de 60 dias (sem contar as últimas 24 h): **parcela de proteção (20%)**, com aviso de risco de queda maior.
4. Sinais de topo (percentil ≥ 80, preço acima da banda superior, RSI > 70; o preço-alvo do usuário atingido conta como mais um): dois ou mais, **vender 50%**; um, **vender 30%**. Em três parcelas: agora, se subir 5% e se subir 10%.
5. Zona de fundo (percentil ≤ 20, RSI < 30 ou preço nos 20% de baixo da faixa de 60 dias): **segurar** (não vender no fundo). Com tarifa de energia configurada, vende só o que paga 30 dias de energia, calculado com a potência medida do rig.
6. Tendência de queda longe do fundo: **parcela pequena (10%)**.
7. Neutro: **parcela regular**, 15% acima da MM30 e 10% abaixo.

A confiança (alta, média, baixa) cai um nível com fonte reserva ou menos de 55 dias de série.

## Sobre a quantidade

A porcentagem vale sobre o PRL que o HashPilot conhece: saldo na pool Kryptex mais os pagamentos já recebidos. **Vendas feitas fora do HashPilot e o saldo real da carteira não aparecem.** Para usar o saldo real, informe-o em `settings.json`:

```json
"sell_strategy": {"holdings_prl": 12.5, "target_price_brl": 12.0}
```

- `holdings_prl`: saldo de PRL que você ainda tem (substitui pool + pagamentos).
- `target_price_brl`: preço-alvo; atingido, aparece um aviso e ele conta como sinal de topo.
- A tarifa de energia continua em `electricity_price_brl_kwh`.

## Comentário da IA

Com a IA ligada nas configurações e o provedor **Ollama local**, o painel pede um parágrafo curto comentando os indicadores. Só os números de mercado e a ação já calculada são enviados, nada da carteira. O comentário que contradiz a ação é descartado. Provedores na nuvem não são usados aqui. Sem IA, tudo funciona igual.

## Linha de comando

```text
hashpilot market advice                 # resumo em texto
hashpilot market advice --json          # o que o painel lê
hashpilot market advice --json --ai     # com o comentário do Ollama local
hashpilot market advice --offline       # sem rede: cache e histórico local
```

Sem `--cache`, a CLI não grava nada. O painel passa `--cache <pasta de estado>\market-chart-cache.json`. Ele procura o `hashpilot.exe` do serviço (`rig-rust-exe.txt`) e o compilado pelo `Atualizar-Rig.ps1` em `rust\target\atualizacao`; `HASHPILOT_CLI` força outro caminho. Executável antigo, sem o subcomando, aparece como "indisponível".
