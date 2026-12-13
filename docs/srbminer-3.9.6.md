# SRBMiner 3.9.6 na RTX 3070: revisão de 13 de dezembro de 2026

Fontes primárias: [release 3.9.6](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.6) (13/12/2026) e [parâmetros](https://github.com/doktor83/SRBMiner-Multi/blob/master/Parameters). Revisão anterior: [SRBMiner 3.9.5](srbminer-3.9.5.md).

**Estado: está no catálogo verificado; o changelog não anuncia mudança para `pearlhash` em NVIDIA, mas melhora `quantus` em NVIDIA (a moeda QTC do comutador).** Os hashes foram conferidos nos dois canais oficiais. A versão padrão do instalador continua sendo a 3.8.0.

## O que mudou (3.9.5 → 3.9.6)

| Item do changelog | Efeito na RTX 3070 |
|---|---|
| Algoritmo `quantus` melhorado em GPUs NVIDIA | Afeta o [comutador de moedas](multi-moeda.md) quando ele escolhe a QTC: o hashrate medido por moeda (`coin_runtime`) passa a refletir a versão nova depois de algumas horas de medição. Nenhum ganho é declarado antes de medir. |
| Algoritmo `neb` melhorado em GPUs AMD e NVIDIA | Não muda nada: o HashPilot minera `pearlhash` (e `quantus` no comutador). |
| Algoritmo `noid` melhorado em GPUs NVIDIA (eficiência) | Não se aplica. |
| Algoritmo `oggpow` removido | Não se aplica: o HashPilot nunca usou esse algoritmo. |
| Correções de bugs (sem detalhe) | Sem efeito conhecido; só a medição dirá. |

Sem ganho anunciado para a Pearl na RTX 3070: hashrate e eficiência só contam depois de medidos com a memória no mesmo ponto.

## Parâmetros

Os parâmetros que o HashPilot passa ao minerador são os mesmos da [revisão da 3.9.2](srbminer-3.9.2.md#parâmetros); o changelog da 3.9.6 não remove nem renomeia nenhum deles. O afinador nativo (`--gpu-power-tuner*`) e `--gpu-vddc-offset` continuam desligados.

## Hashes publicados e inclusão no catálogo

O pacote oficial foi baixado para a memória pelo `hashpilot release inspect 3.9.6` (sem gravar em `%TEMP%`, onde o Defender bloqueia a leitura do ZIP) e conferido sem extrair nem executar nada.

| Campo | Valor |
|---|---|
| `SRBMiner-Multi-3-9-6-win64.zip` (35.838.993 bytes), SHA-256 exibido pelo GitHub e calculado | `11c6c4d9757dedf836b037446fe12b53fcc2d28b48f071db9937cd0fec4aa020` |
| MD5 publicado na release e calculado | `4b1b43d0f10703dee818ba9b1e1203e9` |
| SHA-256 do `SRBMiner-MULTI.exe` (36.027.392 bytes) | `6b1d61544df7b89f0eda306521ddea143d7d12ae278a553a7f74f2ffd8d17236` |
| Caminho no pacote | Padrão (`SRBMiner-Multi-3-9-6/SRBMiner-MULTI.exe`), sem `archive_member` |

As entradas foram sincronizadas em `miner_update.CATALOG`, `rust/hashpilot-rig/src/miner_install.rs` (golden `rig_support`), `Permissao-Defender.ps1` e `Referencia-Comum.ps1`. Na ativação, o serviço guarda a versão anterior e volta para ela sozinho se não houver hashrate válido em 180 s.
