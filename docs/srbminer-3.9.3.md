# SRBMiner 3.9.3 na RTX 3070: revisão de 5 de dezembro de 2026

Fontes primárias: [release 3.9.3](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.3) (03/12/2026) e [parâmetros](https://github.com/doktor83/SRBMiner-Multi/blob/master/Parameters). Revisão anterior: [SRBMiner 3.9.2](srbminer-3.9.2.md).

**Estado: está no catálogo verificado; o ganho na RTX 3070 ainda depende de medição.** Os hashes foram conferidos nos dois canais oficiais (ver [Inclusão no catálogo](#inclusão-no-catálogo)). A versão padrão do instalador continua sendo a 3.8.0.

## O que mudou (3.9.2 → 3.9.3)

| Item do changelog | Efeito na RTX 3070 |
|---|---|
| "Efficiency improvements on algorithm 'pearlhash' for NVIDIA 2000, 3000, 4000 and 5000 GPUs" | Vale para a placa (série 3000). O changelog não traz números; ganho só conta depois de comparar hashrate por watt com a memória no mesmo ponto. |
| "Improved efficiency fine-tuner on NVIDIA GPUs" (as GPUs descem mais na tensão do núcleo; o autor pede `--gpu-power-tuner-reset`) | Não muda nada: o afinador nativo continua desligado, para não disputar a GPU com o supervisor térmico do HashPilot. |
| Algoritmo `neb` para GPUs AMD | Não muda nada: o HashPilot minera só `pearlhash` em NVIDIA. |
| "Bug fixes" | Sem detalhe no changelog. |

## Parâmetros

Os 18 parâmetros que o HashPilot passa ao minerador são os mesmos da [revisão da 3.9.2](srbminer-3.9.2.md#parâmetros); o changelog da 3.9.3 não remove nem renomeia nenhum. O afinador nativo (`--gpu-power-tuner*`) e `--gpu-vddc-offset` continuam desligados.

## Hashes publicados

| Pacote | SHA-256 exibido pelo GitHub | MD5 do texto da release | Conferência |
|---|---|---|---|
| `SRBMiner-Multi-3-9-3-win64.zip` | `68096f2175bcf3b81b7d27cd1b4a3a2df73822673476dd3b554ff5f961aece49` | `d7adff1e6c46916c8937739e7c4c2d4c` | Os dois batem com o pacote oficial baixado em 05/12/2026 |

## Inclusão no catálogo

O pacote oficial (34.828.502 bytes) foi baixado para a memória e conferido sem extrair nem executar nada. O Microsoft Defender bloqueia a leitura do ZIP gravado numa pasta temporária, por isso a conferência não passou pelo arquivo em disco do `hashpilot release inspect` (corrigido na v0.5.23: a CLI baixa direto para a memória e deu os mesmos hashes); o cálculo é o mesmo (SHA-256 e MD5 do ZIP, um único `SRBMiner-MULTI.exe` no caminho padrão e o SHA-256 dele).

| Campo | Valor |
|---|---|
| SHA-256 do ZIP | `68096f2175bcf3b81b7d27cd1b4a3a2df73822673476dd3b554ff5f961aece49` |
| SHA-256 do `SRBMiner-MULTI.exe` (35.016.192 bytes) | `09bfaf6ed74434aaff4378e325b0617a33330060addb6d04677656374459a7fe` |
| Caminho no pacote | Padrão (`SRBMiner-Multi-3-9-3/SRBMiner-MULTI.exe`), sem `archive_member` |

As entradas foram sincronizadas em `miner_update.CATALOG`, `rust/hashpilot-rig/src/miner_install.rs` (golden `rig_support`), `Permissao-Defender.ps1` e `Referencia-Comum.ps1`. Na ativação, o serviço guarda a versão anterior e volta para ela sozinho se não houver hashrate válido em 180 s.

Revisão seguinte: [SRBMiner 3.9.4](srbminer-3.9.4.md).
