# SRBMiner 3.9.5 na RTX 3070: revisão de 12 de dezembro de 2026

Fontes primárias: [release 3.9.5](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.5) (11/12/2026) e [parâmetros](https://github.com/doktor83/SRBMiner-Multi/blob/master/Parameters). Revisão anterior: [SRBMiner 3.9.4](srbminer-3.9.4.md).

**Estado: está no catálogo verificado; o changelog não anuncia mudança para `pearlhash` em NVIDIA.** Os hashes foram conferidos nos dois canais oficiais. A versão padrão do instalador continua sendo a 3.8.0.

## O que mudou (3.9.4 → 3.9.5)

| Item do changelog | Efeito na RTX 3070 |
|---|---|
| Algoritmo `neb` melhorado em GPUs AMD e NVIDIA | Não muda nada: o HashPilot minera `pearlhash` (e `quantus` no comutador). |
| Algoritmo `noid` melhorado em GPUs AMD | Não se aplica. |
| Algoritmos `randomx2` (Zycord) e `randomzecnero` (Zecnero) para CPU, taxa 0,85% | Não se aplica: a mineração em CPU fica desligada. |
| Correções de bugs (sem detalhe) | Sem efeito conhecido; só a medição dirá. |

Sem ganho anunciado para a Pearl na RTX 3070: hashrate e eficiência só contam depois de medidos com a memória no mesmo ponto.

## Parâmetros

Os parâmetros que o HashPilot passa ao minerador são os mesmos da [revisão da 3.9.2](srbminer-3.9.2.md#parâmetros); o changelog da 3.9.5 não remove nem renomeia nenhum deles. O afinador nativo (`--gpu-power-tuner*`) e `--gpu-vddc-offset` continuam desligados.

## Hashes publicados e inclusão no catálogo

O pacote oficial foi baixado para a memória pelo `hashpilot release inspect 3.9.5` (sem gravar em `%TEMP%`, onde o Defender bloqueia a leitura do ZIP) e conferido sem extrair nem executar nada.

| Campo | Valor |
|---|---|
| `SRBMiner-Multi-3-9-5-win64.zip` (36.101.964 bytes), SHA-256 exibido pelo GitHub e calculado | `d1936033a2ce93fbd8171489e04e4b6ea525bd3f90dc19298b17c561da55b31d` |
| MD5 do arquivo `.md5` da release e calculado | `ae723731136f826fdf707ba8d10559a8` |
| SHA-256 do `SRBMiner-MULTI.exe` (36.286.976 bytes) | `5ed3e0cb613d9f3ad49c5ad864e015a755bc10a89625eddebddc5f0c8b0c96b2` |
| Caminho no pacote | Padrão (`SRBMiner-Multi-3-9-5/SRBMiner-MULTI.exe`), sem `archive_member` |

As entradas foram sincronizadas em `miner_update.CATALOG`, `rust/hashpilot-rig/src/miner_install.rs` (golden `rig_support`), `Permissao-Defender.ps1` e `Referencia-Comum.ps1`. Na ativação, o serviço guarda a versão anterior e volta para ela sozinho se não houver hashrate válido em 180 s.

Revisão seguinte: [SRBMiner 3.9.6](srbminer-3.9.6.md).
