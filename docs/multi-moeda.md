# Várias moedas: Pearl e Quantus, uma por vez, com troca pelo maior lucro

A partir da v0.5.24 o serviço do rig (em Rust) sabe minerar **Pearl (PRL)** e **Quantus (QTC)** com o SRBMiner-MULTI e escolhe sozinho a que dá mais lucro. A Pearl continua sendo a moeda padrão. A Quantus só é escolhida depois que você configura um endereço de recebimento próprio.

## Pesquisa de 5 de dezembro de 2026

| Item | Pearl (PRL) | Quantus (QTC) |
|---|---|---|
| Algoritmo no SRBMiner | `pearlhash` | `quantus` (prova de trabalho com hash Poseidon2, a "QPoW") |
| Suporte no SRBMiner | desde as primeiras versões usadas pelo HashPilot | desde a [3.6.4](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.6.4); otimizado para NVIDIA 3000 na [3.8.3](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.8.3) e na [3.9.0](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.0) |
| Taxa do SRBMiner | 2% | 2% (era 2,5% na estreia, baixou na [3.6.7](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.6.7)) |
| Pool (Kryptex) | `prl.kryptex.network:7048` (SSL 8048) | `qtc.kryptex.network:7049` (SSL 8049); também `qtc-br` (América do Sul) |
| Taxa da pool e mínimo | 3% PPS+, mínimo 1 PRL | 3% PROP, mínimo 0,1 QTC, pagamento a cada hora |
| Endereço | `prl1…` (bech32) | `qz…` (SS58, Base58), criado no app oficial [Quantus Wallet](https://www.quantus.com/wallet/) (iOS e Android) |
| Rede | bloco a cada ~194 s | bloco a cada ~12–14 s, teto de 21 milhões de QTC, assinaturas pós-quânticas ML-DSA |

Fontes: [guia da Kryptex para QTC](https://pool.kryptex.com/en/articles/how-to-mine-quantus-en), [página da pool QTC](https://pool.kryptex.com/en/qtc), [API pública da Kryptex](https://pool.kryptex.com/api) (`/qtc/api/v1/pool/info`, `/api/v1/coin/qtc/info`), [README e lista de algoritmos do SRBMiner](https://github.com/doktor83/SRBMiner-Multi), [CoinGecko: Quantus](https://www.coingecko.com/en/coins/quantus), [site oficial](https://www.quantus.com/) e [GitHub da Quantus](https://github.com/Quantus-Network).

**Dual mining não é possível.** A lista oficial de pares do SRBMiner ("Dual mineable algorithms") não traz `pearlhash` + `quantus`, e as duas usam o núcleo da GPU inteiro; a Kryptex também não oferece mineração dupla para nenhuma das duas (`"dualmining": ""` na API). Por isso o HashPilot minera **uma moeda por vez**. Outros mineradores (Rigel, OneZeroMiner, BzMiner) não anunciam suporte a Quantus em fonte oficial; a Kryptex cita o próprio minerador, o KRig, que não é usado aqui.

**Liquidez e riscos.** A QTC é negociada na BigONE, SafeTrade, Ourbit e em pontes da NEAR e da Solana (volume de cerca de US$ 6,8 milhões em 24 h na CoinGecko em 05/12/2026). É uma moeda de 2026: o preço foi de cerca de US$ 23 para US$ 65 na semana anterior à pesquisa (gráfico da Kryptex), então a vantagem sobre a Pearl pode sumir de um dia para o outro. Nenhuma das duas moedas é negociada em corretora brasileira; para virar real é preciso vender numa corretora estrangeira.

## Como o comutador decide

A cada 5 minutos uma thread do serviço busca, sem conta e sem chave:

- hashrate da rede e taxa da pool na API da Kryptex (`/{moeda}/api/v1/pool/info`);
- emissão diária de moedas (`/api/v1/coin/{moeda}/info`);
- preço em R$ na CoinGecko.

A receita estimada é `seu hashrate ÷ hashrate da rede × emissão diária × (1 − taxa da pool) × (1 − taxa do minerador) × preço`. O lucro desconta a energia (`potência × 24 h × tarifa`) quando `electricity_price_brl_kwh` está configurado; sem tarifa, compara a receita bruta e diz isso no painel.

Hashrate e potência são **medidos nesta placa** enquanto cada moeda minera (média móvel, depois de 15 minutos de aquecimento). Até a primeira medição, só uma RTX 3070 sozinha tem estimativa declarada (Pearl 77 TH/s e 170 W, a medição local; Quantus 359 MH/s e 120 W, da calculadora pública citada pelo autor), sempre marcada como "estimado". Outras placas só entram na disputa depois de medidas.

Regras (padrões entre parênteses):

- **Sem endereço, sem escolha.** Moeda desativada ou com endereço inválido nunca é escolhida.
- **Histerese** (`hysteresis_pct`, 10%): a melhor moeda precisa render mais que a atual por essa margem.
- **Confirmação** (`confirm_minutes`, 15): a vantagem precisa durar esse tempo sem interrupção.
- **Tempo mínimo por moeda** (`min_dwell_minutes`, 60).
- **Moeda que não conecta** (`connect_timeout_minutes`, 10; `failure_cooldown_minutes`, 360): se a moeda nova não tem nenhum share aceito nesse prazo depois de o minerador iniciar (pool recusou, rede fora), o rig volta para a moeda anterior e deixa a outra fora da escolha, automática e manual, pelo período de bloqueio. `"failure_cooldown_minutes": 0` libera na hora.
- **Recuo para a Pearl**: se a moeda atual perde os dados de mercado por mais de `max_data_age_minutes` (30), perde o endereço ou é desativada, o rig volta para a Pearl na hora. Com a Pearl sem dados, não troca às cegas.

**Nome do worker.** A Kryptex QTC só aceita letras latinas e números no nome do worker; com qualquer outro caractere o SRBMiner fica em "Reconnecting" sem minerar (era o defeito da v0.5.24). Fora da Pearl o worker vira só `[A-Za-z0-9]`, com até 17 caracteres (`HashPilot` + 8 do UUID da GPU, ex. `HashPilotbafb0ad5`). A Pearl mantém o nome de sempre, para não quebrar o histórico na Kryptex.

A troca para o minerador e o supervisor da GPU (alguns segundos sem minerar) e o serviço os inicia de novo com a outra moeda, sem passar pelo orçamento de recuperação. O comutador **não mexe em clock, potência, ventoinha nem alvo térmico**; o supervisor térmico continua o mesmo. A única coisa guardada por moeda é a memória do explorador de clock de memória em `thermal-target.json` (`coin_memory`), porque a pontuação em TH/s da Pearl não serve para a Quantus.

## Como ativar a Quantus

1. Crie a carteira no app oficial **Quantus Wallet** (ou use o endereço de depósito de QTC de uma corretora que você controle) e copie o endereço público, que começa com `qz`. **Nunca** cole a frase de recuperação.
2. Em `%LOCALAPPDATA%\PearlMonitor\settings.json`, acrescente:

   ```json
   "coins": {"qtc": {"enabled": true, "wallet": "qz…seu endereço…", "pool": "qtc-br.kryptex.network:7049"}},
   "electricity_price_brl_kwh": 1.0
   ```

   `pool` é opcional (padrão `qtc.kryptex.network:7049`). A tarifa é opcional, mas sem ela a comparação ignora a energia.
3. O serviço relê o arquivo a cada minuto; não precisa reiniciar.

Para escolher a moeda à mão, desligue a troca automática: `"auto_switch": {"enabled": false}, "coin": "qtc"` (ou `"prl"`). Ajustes finos: `"auto_switch": {"hysteresis_pct": 10, "confirm_minutes": 15, "min_dwell_minutes": 60, "max_data_age_minutes": 30, "connect_timeout_minutes": 10, "failure_cooldown_minutes": 360}`.

## Onde acompanhar

- Painel: o subtítulo mostra a moeda ativa, e o bloco de detalhes mostra o modo, o hashrate na unidade da moeda, a última troca e o motivo.
- `%LOCALAPPDATA%\PearlMonitor\coin-switch.json`: moeda ativa, medições, últimas 50 trocas e a última decisão com receita, energia e lucro de cada moeda.
- `%LOCALAPPDATA%\PearlMonitor\coin-market.json`: última leitura de mercado ou o erro de cada fonte.
- `hashpilot coins status`: mercado agora e o que o comutador decidiria, só leitura.

## Limites

- As finanças e o histórico de pagamentos do painel continuam só da Pearl; os ganhos em QTC aparecem na Kryptex (endereço `qz…`).
- A potência por moeda é só medida; mudar limite de potência por moeda não é feito automaticamente.
- Somente uma RTX 3070 foi validada fisicamente; a mineração de Quantus nesta placa ainda não foi medida.
