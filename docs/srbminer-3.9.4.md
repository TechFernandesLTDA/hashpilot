# SRBMiner 3.9.4 na RTX 3070: revisão de 10 de dezembro de 2026

Fontes primárias: [release 3.9.4](https://github.com/doktor83/SRBMiner-Multi/releases/tag/3.9.4) (09/12/2026) e [parâmetros](https://github.com/doktor83/SRBMiner-Multi/blob/master/Parameters). Revisão anterior: [SRBMiner 3.9.3](srbminer-3.9.3.md).

**Estado: está no catálogo verificado; o changelog não anuncia mudança para `pearlhash` em NVIDIA.** Os hashes foram conferidos nos dois canais oficiais. A versão padrão do instalador continua sendo a 3.8.0.

## O que mudou (3.9.3 → 3.9.4)

| Item do changelog | Efeito na RTX 3070 |
|---|---|
| Algoritmo NEB pronto para o hardfork do bloco 30420 (`neb_tess` e `neb_kepler` removidos) | Não muda nada: o HashPilot minera `pearlhash` (e `quantus` no comutador). |
| Melhorias no algoritmo `quantus` para GPUs AMD | Não muda nada nesta placa NVIDIA. |
| Devfee de `panthera` passa a 0% | Não se aplica. |
| Algoritmo `verushash` removido | Não se aplica. |

Sem ganho anunciado para a Pearl na RTX 3070: hashrate e eficiência só contam depois de medidos com a memória no mesmo ponto.

## Parâmetros

Os parâmetros que o HashPilot passa ao minerador são os mesmos da [revisão da 3.9.2](srbminer-3.9.2.md#parâmetros); o changelog da 3.9.4 não remove nem renomeia nenhum deles. O afinador nativo (`--gpu-power-tuner*`) e `--gpu-vddc-offset` continuam desligados.

## Hashes publicados e inclusão no catálogo

O pacote oficial foi baixado para a memória pelo `hashpilot release inspect 3.9.4` (sem gravar em `%TEMP%`, onde o Defender bloqueia a leitura do ZIP) e conferido sem extrair nem executar nada.

| Campo | Valor |
|---|---|
| `SRBMiner-Multi-3-9-4-win64.zip` (35.269.364 bytes), SHA-256 exibido pelo GitHub e calculado | `5b6e29e7053dd41ce0fd50f6026f0379117b643ef6b17def677bfcedf9feb81b` |
| MD5 do texto da release e calculado | `7791ec2daa5d8e6f1ba3dd76dba80dbe` |
| SHA-256 do `SRBMiner-MULTI.exe` (35.453.952 bytes) | `b8153feee64758dcaa3ff980699878b3c360d1ece0ad523f34196c5ecf1ce75c` |
| Caminho no pacote | Padrão (`SRBMiner-Multi-3-9-4/SRBMiner-MULTI.exe`), sem `archive_member` |

As entradas foram sincronizadas em `miner_update.CATALOG`, `rust/hashpilot-rig/src/miner_install.rs` (golden `rig_support`), `Permissao-Defender.ps1` e `Referencia-Comum.ps1`. Na ativação, o serviço guarda a versão anterior e volta para ela sozinho se não houver hashrate válido em 180 s.

Revisão seguinte: [SRBMiner 3.9.5](srbminer-3.9.5.md).
