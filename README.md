# HashPilot — Tech Fernandes

[Site](https://techfernandesltda.github.io/hashpilot/) | [English](README.en.md) · [Documentação](docs/index.md) · [Instalação](docs/installation.md) · [Para LLMs](llms.txt)

Monitor desktop de mineração Pearl (PRL) para Windows, com telemetria NVIDIA, histórico e acompanhamento de até seis GPUs. **Pré-lançamento:** validado fisicamente em uma RTX 3070; o cenário de seis GPUs é simulado. [Requisitos e instalação](#instalar-no-windows) · [Limites e evidências](#hardware-e-windows).

**Antes de minerar:** a carteira padrão pertence ao autor; pagamentos enviados a ela vão para o autor. Use seu endereço público para receber em sua carteira. A contribuição opcional de até 5% do tempo conectado pode ser desativada. Não informe seed ou chave privada.

**[Baixar v0.5.26 — pré-lançamento](https://github.com/TechFernandesLTDA/hashpilot/releases/tag/v0.5.26)** · [Todas as releases](https://github.com/TechFernandesLTDA/hashpilot/releases) · [Verificar SHA-256 e evidências](docs/verification.md)

<img src="assets/brand/logo-header-source.png" alt="Tech Fernandes" width="280">


## Instalar no Windows

No PowerShell do **Windows 10/11 x64**, com `winget` disponível:

```powershell
irm https://raw.githubusercontent.com/TechFernandesLTDA/hashpilot/v0.5.26/install.ps1 | iex
```

O instalador prepara o mise/Python, instala o aplicativo em `%LOCALAPPDATA%\Programs\HashPilot`, cria atalhos e abre o assistente de configuração. Configurações e histórico existentes são preservados. [Passos, requisitos e solução de problemas](docs/installation.md).

Em **Configurações**, consulte [Atualizações](docs/update.md) para instalar novas releases sem zerar configurações ou histórico, e [Segurança do minerador](docs/defender.md) para entender detecções e solicitar uma exceção local opcional com consentimento e confirmação administrativa. O HashPilot não declara o minerador seguro apenas por ter origem oficial e não altera o Defender automaticamente.

**Carteira padrão: a do autor.** Se você mantiver esse endereço, os pagamentos irão para o autor. Troque pela sua carteira pública no assistente antes de minerar; a configuração pode ser reaberta. O monitor não precisa de seed ou chave privada. A instalação do minerador é uma opção separada: não começa apenas por instalar o painel.

## Veja o aplicativo

![Visão geral da interface com dados simulados de uma GPU](media/current/overview.png)

Captura do visual atual com dados simulados de demonstração (uma GPU fictícia, sem saldos); não são medições de hardware. A carteira exibida é a padrão do autor, já pública neste repositório. [GPU e mineração](media/current/gpu-mining.png) · [Origem e alterações da captura](media/current/README.md).

<details>
<summary>Historical media / Arquivo de demonstracoes</summary>

![Painel com até seis GPUs NVIDIA — simulação de interface](media/v0.2.0/six-gpus-simulation.png)

Painel multiGPU da v0.2.0: **simulação de seis placas**, com valores fictícios. [Captura com a RTX 3070 real](media/v0.2.0/overview-real-rtx3070.png) · [Operação e limites da validação](docs/multi-gpu.md).

[▶ Demonstração histórica v0.1.0 de 44 segundos — vídeo MP4 com legendas em inglês](media/hashpilot-demo.mp4) · [Resultado real da RTX 3070 e metodologia](docs/performance/rtx3070.md)

![Visão geral do HashPilot: GPU, carteira e próximo pagamento](media/screenshots/overview.png)

| GPU e mineração | Rendimentos |
|---|---|
| ![Telemetria e gráficos reais da RTX 3070](media/screenshots/gpu-mining.png) | ![Créditos observados e equivalentes PRL, BRL, USD e BTC](media/screenshots/earnings.png) |

O vídeo e estas capturas documentam a **versão v0.1.0, com uma GPU**, em uma janela isolada alimentada por dados locais reais. A versão atual acrescenta o painel de até seis GPUs. A mídia histórica não representa uma validação física de seis placas. [Origem e reprodução da mídia](media/README.md).


</details>

## O que acompanha

| Página (barra lateral) | Informações |
|---|---|
| **Visão geral** | Hashrate, temperatura, consumo, créditos observados, carteira e próximo pagamento |
| **GPU e mineração** | Sensores NVIDIA, clocks, ventoinhas, controle térmico, gráficos e eventos |
| **Rendimentos** | Períodos observados, saldo da pool, valores em PRL/BRL/USD/BTC, projeções, variação da cotação e [recomendação de venda por regras fixas](docs/venda-prl.md) |

- Histórico SQLite preservado após reinícios; amostras com mais de 30 dias viram uma média por minuto, sem apagar o histórico.
- Barra lateral com as três páginas e **Configurações** (`Ctrl+,`); **Iniciar todas**, **Parar** e o menu **⋯** (benchmark, resumo, console) ficam no cabeçalho.
- Bandeja do Windows, resumo compacto e console textual.
- Coleta local a cada 2 s; pool e cotações públicas a cada 60 s, com idade/cache visíveis.
- Projeções são estimativas. Valores em USD/BTC são equivalentes; **o pagamento continua em PRL**.

## Hardware e Windows

O monitor de hardware usa **NVIDIA `nvidia-smi`**. A **RTX 3070 no Windows** é o perfil de mineração validado de referência deste projeto. Os resultados dessa unidade não certificam outras placas ou ambientes.

**Observação real de 15 minutos:** média de **78,40 TH/s**, **159,06 W** e **75,08 °C**, com ventoinhas em 100% e limite de potência configurado em 240 W. Foram 448 amostras de sensores e 10 atualizações independentes de hashrate. É uma observação desta unidade, sem comparação A/B ou promessa de lucro. [Relatório e evidências](docs/performance/rtx3070.md).

O [catálogo NVIDIA](docs/gpu-catalog.md) reúne **158 modelos com fontes primárias**. Isso valida a origem dos dados, não o overclock de cada placa. O [agente local](docs/gpu-agent.md) identifica GPUs pelo driver/UUID, mede uma baseline de 300 s e permite benchmark manual e controle adaptativo explícito. Ollama na CPU é opcional, sem API paga.

O painel identifica **até seis placas por UUID persistente**, mesmo quando são do mesmo modelo. Cada GPU possui opção de habilitar/desabilitar, carteira herdada da configuração global ou endereço próprio, minerador, supervisor e benchmark separados. Placas novas ficam habilitadas na configuração; **abrir o painel não inicia mineração**. O serviço do rig é iniciado explicitamente. Depois de autorizado, reconciliará a seleção e encerrará somente os processos da GPU desabilitada. Dispositivos além do limite de seis são informados e ignorados. O diálogo de confirmação aparece nas ações de início pela interface; com o serviço já ativo, uma GPU recém-detectada pode ser habilitada automaticamente com a carteira configurada. Confira as carteiras antes de conectar uma nova placa. [Operação multiGPU](docs/multi-gpu.md).

Hashrate e potência podem ser somados por GPU. Créditos reais são consultados e deduplicados **por carteira**: duas placas no mesmo endereço não duplicam o saldo, e hashrate não é usado para inventar ganhos individuais. A validação física disponível continua sendo uma RTX 3070; cenários com seis placas usam testes simulados.

O produto é exclusivo para **Windows 10/11 x64**. Veja [backup e transferência entre computadores Windows](PORTABILIDADE.md).

## Contribuição opcional

Com uma carteira diferente da do autor, a contribuição opcional e desativável reserva **até 5% do tempo conectado**: após 57 minutos autorizados para você, até 3 para o autor. Ela fica visível no assistente e usa proxy TCP, sem reiniciar a GPU ou o minerador. A carteira padrão do autor não recebe uma divisão adicional. Isso é separado da devfee de 2% do SRBMiner. As projeções descontam a contribuição esperada quando ativa; créditos reais observados não são descontados novamente. **Não retira saldo existente nem garante exatamente 5% das moedas. A validação de crédito e pagamento reais ainda está pendente.** [Como funciona](docs/contribution.md) · [Avaliação da v0.3.4](docs/qa/2026-10-25-contribuicao.md).

## Verificação e evidências

[Verificar a release e reproduzir o pacote](docs/verification.md) · [Protocolo de estabilidade de 24/72 horas](docs/verification.md#protocolo-de-estabilidade-de-24-e-72-horas) · [Notas da v0.5.26](docs/releases/v0.5.26.md). Hashes não substituem assinatura de publicador ou revisão independente.

## Código e dados

```text
mise install
mise exec -- python monitor.py
mise exec -- python -m unittest discover -v
```

O snapshot em `portable-data/` pertence ao autor e foi incluído com autorização, assim como seu endereço público. Ele é uma fotografia datada, não o rendimento do seu computador. A restauração inicial não substitui um banco local existente. [Arquitetura](docs/architecture.md) · [Referência técnica](docs/reference.md).

Dados locais: `%LOCALAPPDATA%\PearlMonitor`.

## Participar

[Contribuir](CONTRIBUTING.md) · [Reportar bug](https://github.com/TechFernandesLTDA/hashpilot/issues/new?template=bug_report.yml) · [Pedir recurso](https://github.com/TechFernandesLTDA/hashpilot/issues/new?template=feature_request.yml) · [Segurança](SECURITY.md)

O código está sob **GPL-3.0-only**: [LICENSE](LICENSE). A marca e os logos Tech Fernandes não são licenciados sob GPL; veja [NOTICE](NOTICE) e a [origem dos ativos](assets/brand/ORIGEM.md).

AI providers / Provedores de IA: [OpenRouter Cloud Free, OpenCode Cloud Free e Ollama local](docs/ai-providers.md). A política adaptativa funciona sem IA.

[Discussions and Q&A](https://github.com/TechFernandesLTDA/hashpilot/discussions) | [External testing](docs/external-testing.md) | [Adoption and metrics](docs/adoption.md)
