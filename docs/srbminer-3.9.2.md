# SRBMiner 3.9.2 na RTX 3070: revisão de 29 de novembro de 2026

Fontes primárias: [release 3.9.0](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.0) (22/11/2026), [release 3.9.1](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.1) (26/11/2026), [release 3.9.2](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.2) (29/11/2026) e [parâmetros](https://github.com/doktor83/SRBMiner-Multi/blob/master/Parameters). Revisão anterior: [SRBMiner 3.8.9](srbminer-3.8.9.md).

**Estado: está no catálogo verificado, mas o ganho não foi medido.** Os hashes foram conferidos nos dois canais oficiais (ver [Inclusão no catálogo](#inclusão-no-catálogo)). A versão padrão do instalador continua sendo a 3.8.0. A 3.9.0 e a 3.9.1 não entraram no catálogo: a 3.9.2 traz as mudanças delas e corrige problemas em algoritmos que o HashPilot não usa.

## O que mudou (3.8.9 → 3.9.2)

| Item do changelog | Efeito na RTX 3070 |
|---|---|
| "Fine tuned many NVIDIA GPUs on algorithm 'pearlhash'" (3.9.0) | Vale para a placa, mas o changelog não diz quais modelos. Ganho só conta depois de um A/B medido. |
| "The default OC delay is now 0 seconds" (3.9.2) | O HashPilot não passa `--oc-delay`. Os clocks de `--gpu-cclock0`, `--gpu-mclock0` e dos parâmetros parecidos passam a ser aplicados sem pausa. O supervisor térmico continua controlando a GPU depois da partida. |
| Algoritmo `neb` e os aliases `neb_tess` e `neb_kepler`, `--hashrate-report-interval` (3.9.1 e 3.9.2) | Não muda nada: o HashPilot minera só `pearlhash`. |
| Melhorias em `quantus` e correção do `randomjuno` | Não muda nada: o HashPilot não usa esses algoritmos. |

## Parâmetros

Os 18 parâmetros que o HashPilot passa ao minerador continuam na lista oficial: `--disable-cpu`, `--disable-msr-tweaks`, `--disable-worker-watchdog`, `--disable-gpu-amd`, `--disable-gpu-intel`, `--algorithm-gpu`, `--gpu-id`, `--pool`, `--wallet`, `--worker`, `--gpu-off-temperature`, `--log-file`, `--gpu-cclock0`, `--gpu-coffset0`, `--gpu-mclock0`, `--gpu-fan0`, `--gpu-plimit0` e `--gpu-reset-oc`. O afinador nativo e `--gpu-vddc-offset` continuam desligados.

## Hashes publicados

| Pacote | SHA-256 exibido pelo GitHub | MD5 do texto da release | Conferência |
|---|---|---|---|
| `SRBMiner-Multi-3-9-2-win64.zip` | `47ae0f8ad497ed1444b142f9420d45322bf31ff099df97552cd09d61ab3f86ba` | `f99436fb438abe9233d94d6bbd9624c9` | Os dois batem com o pacote oficial baixado em 29/11/2026 |

## Inclusão no catálogo

O pacote oficial (38.396.012 bytes) foi inspecionado pela CLI em Rust (`hashpilot release inspect 3.9.2 --archive-sha256 … --md5 …`), sem extrair nem executar nada:

| Campo | Valor |
|---|---|
| SHA-256 do ZIP | `47ae0f8ad497ed1444b142f9420d45322bf31ff099df97552cd09d61ab3f86ba` |
| SHA-256 do `SRBMiner-MULTI.exe` (38.578.176 bytes) | `a0c8f148031ec6116dedebf93b1914b2e7119538610761569396897b9cb9dd8b` |
| Caminho no pacote | Padrão (`SRBMiner-Multi-3-9-2/SRBMiner-MULTI.exe`), sem `archive_member` |

As entradas foram sincronizadas em `miner_update.CATALOG`, `rust/hashpilot-rig/src/miner_install.rs` (golden `rig_support`), `Permissao-Defender.ps1` e `Referencia-Comum.ps1`. Na ativação, o serviço guarda a versão anterior e volta para ela sozinho se não houver hashrate válido em 180 s.

Revisão seguinte: [SRBMiner 3.9.3](srbminer-3.9.3.md).
