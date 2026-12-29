# Backlog de paridade do VulkanTerm

O escopo é reproduzir o [Metalterm 0.2.1 na revisão 6a4306a](https://github.com/pioner92/metalterm/tree/6a4306a33ab287d359da516ded21c34d30b21791) no Linux. As prioridades abaixo organizam o trabalho local. Cada entrega deve corresponder a um comportamento da referência, a uma adaptação necessária ao Wayland ou a um teste de paridade.

## O que falta

| Área | Próximo resultado verificável |
|---|---|
| Instalação | [Distribuição](packaging.md) — preparar a receita do AUR. |
| Terminal | Conferir candidatos com IBus ou Fcitx5 e validar a cópia entre blocos. |
| Sessão | Completar o piscar do cursor e comparar os novos efeitos de Motion com gravações de cada modo. A [comparação com os vídeos](referencia-visual.md) já cobre a exclusão, o recuo do cursor e as alturas das faixas. |
| Abas e painéis | Completar menus e lista de abas, mover uma aba entre janelas mantendo a sessão e restaurar layouts com shells novos. |
| Janela | Ao maximizar ou restaurar durante saída contínua, não enviar um quadro com o tamanho antigo. O Weston encerra a conexão em cerca de 5% das execuções de `resize_during_output`. |
| Preferências | Abrir uma janela própria, restaurar padrões e importar temas. Conferir os [40 campos](metalterm-config.md) e registrar diferenças de plataforma. |

**T04, U01 e U02** — O [E2E no Sway](e2e.md#composição-de-texto-no-wayland) cobre composição por IME no terminal, na busca, na paleta e ao renomear abas, além de teclas mortas no shell. Falta conferir a janela de candidatos com escala fracionária e um teclado ABNT2 físico.

**T02 e T04** — O [teste SSH](e2e.md#ssh-e-terminfo) verifica 256 cores, a seta para cima em modo de aplicação, redimensionamento da PTY remota e retorno à tela principal. Também cobre um servidor sem a entrada `xterm-256color` e a reconexão com `TERM=xterm`. O [E2E com aplicativos reais](e2e.md#aplicativos-em-tela-alternativa) cobre rolagem no less, edição e gravação no Vim, entrada pelo tmux e retorno à tela principal. A roda segue o [modo 1007 do Metalterm](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/term/tests/modes.rs#L366-L487), com prioridade para aplicativos que capturam o mouse.

**T05 e T01** — A [seleção](../crates/vt-app/src/pointer.rs) acompanha o histórico da grade principal. O [E2E](e2e.md) cobre o arrasto por 46 linhas. Os testes Rust conferem recomposição com caracteres de largura dupla e descarte de linhas antigas. Ctrl+Shift+A seleciona o conteúdo retido e Ctrl+Shift+J revela a seleção. O [menu contextual](../crates/vt-app/src/context.rs) inclui cópia, colagem, divisões e limpeza. O [teste de redimensionamento](e2e.md#redimensionamento-durante-a-saída) preserva a seleção durante cinco ciclos de maximização e restauração com 10 mil linhas de saída.

Seguimos o [modelo de configurações do Metalterm](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md#settings). A interface e o editor compartilham um TOML com recarga ao salvar. Mantemos o caminho local `~/.config/vulkanterm/settings.toml` e a decoração negociada com o compositor. A [faixa de abas](design-ux.md) aparece por padrão a partir da segunda aba, independentemente da quantidade de painéis.

<details>
<summary>Evidências de implementação e limites por etapa</summary>

| Etapa | Evidência | Limites |
|---|---|---|
| P0 · C01/T01 | [Configuração](../crates/vt-app/src/config.rs), [recomposição](../vendor/vt100/src/grid/reflow.rs), [testes](../crates/vt-shell/src/lib.rs). Recarga atômica, rejeição de campos inválidos e histórico ao vivo. CJK e leitura durante recomposição em testes Rust. | A tela alternativa e regiões de rolagem conservam o redimensionamento original. Falta validar o arrasto contínuo das bordas em escala fracionária no Hyprland. |
| P0 · T02–T06/R01 | [PTY](../crates/vt-shell/src/lib.rs), [mouse](../crates/vt-app/src/pointer.rs), [GPU](../crates/vt-gpu/src/text.rs). DSR 5/6, títulos, mouse SGR e pixels, seleção por clique, colagem filtrada e cópia de blocos alterados de 256 bytes por buffer. | A grade e o atlas ainda são recompostos na CPU. Faltam testes com IMEs de uso diário, arquivos e imagens e troca entre 80 e 132 colunas. |
| P1 · D01/S01/S02/S04/N01 | [Integrações](../crates/vt-shell/src/integration.rs), [grade](../crates/vt-app/src/grid.rs). [Cabeçalho e rodapé](../crates/vt-app/src/chrome.rs), [capturas a 100%](design-ux.md), OSC 7/133, salto entre prompts, tempo e saída, progresso na aba. O rodapé mostra só o contexto da sessão, como na referência. [Notificações de desktop](../crates/vt-app/src/notify.rs) por D-Bus com OSC 9, 777 e 99. [Git local opcional](../crates/vt-app/src/status.rs) em segundo plano. | Sem captura completa de comandos ou ambiente Python. O indicador de rolagem é estático. |
| P1 · S05 | [Links](../crates/vt-app/src/links.rs) HTTP(S) explícitos por OSC 8 e detectados por linha. Ctrl exibe o destino ao mover o mouse. | Sem abertura de caminhos. O E2E cobre o destaque lógico sem lançar o navegador. |
| P1 · U01/U02 | [Busca e paleta](../crates/vt-app/src/overlay.rs). Painéis flutuantes com teclado e mouse. Busca da seleção ou digitada, caixa, regex, palavra, contador e destaque atual. Filtro aproximado e ações de sessão. | Busca síncrona por linha física. Sem recentes persistidos ou lista agrupada. |
| P2 · W01–W04/W06 | [Janela e painéis](../crates/vt-app/src/workspace.rs). Abas, renomeação, ordem, atividade, divisões aninhadas, arrasto de separadores, equalização, foco por direção, maximização, confirmação e retenção após saída. | Janelas em processos separados. Sem transporte entre janelas, restauração, lista geral, menus de abas e links de aba. |
| P3 · C02/D02/D03/L01/Q01 | [Temas](../crates/vt-app/src/themes.rs), [cursor](../crates/vt-app/src/motion.rs), [E2E](../crates/vt-app/tests/e2e.rs). 36 paletas, textura procedural local, prévia, gravação do tema, [preferências](../crates/vt-app/src/settings.rs), rise, shatter, cursor, rolagem, transições de abas e CLI. | Sem janela completa de preferências, importação, demais efeitos, pacote Linux ou AT-SPI. As texturas são aproximações. |

</details>

## Critérios de paridade

**Parcial** indica uma base em uso com lacunas. **Pendente** indica uma experiência ainda indisponível. **Decisão** exige definir a equivalência no Linux. As dependências aparecem pelos códigos das tarefas. Atualizar o estado e vincular a evidência quando uma tarefa passar nos critérios.

### P0 — Sessão confiável e configuração

| ID | Estado | Entrega e aceite |
|---|---|---|
| C01 | Parcial | O `settings.toml` usa os nomes da referência nos 23 campos em comum e migra os quatro nomes antigos na gravação. Seguir o [mapa de configurações](metalterm-config.md) para os outros 17 campos. Abrir o exemplo atual sem alterar a aparência, recarregar após salvamento atômico, apontar o campo inválido, preservar o último valor válido e manter o mesmo PID do shell. |
| T01 | Parcial | Após C01, tornar o histórico ajustável de 0 a 50.000 linhas, com 10.000 como alvo para instalações novas. Estreitar e alargar a janela durante `seq 10000` e texto longo com CJK. Preservar linhas lógicas, posição de leitura, cursor, seleção e tamanho informado por `stty size`. Medir memória com 0, 10 mil e 50 mil. |
| T02 | Parcial | Validar tela principal/alternativa, regiões de rolagem, reset, respostas a consultas de cursor e modos, títulos OSC 0/1/2. O [E2E de saída sincronizada](e2e.md#saída-sincronizada) cobre DECSET 2026, consulta do modo e liberação após 150 ms. O [E2E de cores](e2e.md#cores-osc) cobre OSC 4/10/11/12 e restauração por painel. O E2E cobre Vim, less, tmux e SSH com e sem a entrada de terminfo. O [vttest em 80 colunas](e2e.md#controle-do-cursor-com-vttest) cobre movimentos, alinhamento, DSR e atributos primários. Falta verificar a troca para 132 colunas. |
| T03 | Parcial | Medir células pela fonte, suportar fallback, negrito, itálico, decorações, grafemas combinados, emoji ZWJ e largura dupla. Exercitar o limite do atlas sem perder glifos, inclusive após zoom e troca de monitor. |
| T04 | Parcial | Encaminhar mouse DECSET 1000/1002/1003, SGR 1006 e coordenadas em pixels 1016 quando solicitadas. O [E2E Wayland](e2e.md#teclado-kitty) cobre Ctrl+Enter com Kitty ativo e o retorno à entrada tradicional. O [teste de layouts](e2e.md#layouts-e-seleção) cobre Ctrl com XKB russo e texto em português. Após sair da TUI, a seleção e a rolagem voltam ao terminal. Falta validar candidatos de IME para composição CJK. |
| T05 | Parcial | O [E2E de seleção](e2e.md#layouts-e-seleção) cobre arraste por palavra e linha, inversão de direção, Shift+clique, Shift+setas e entrada fixa de uma linha. O [teste multilinha](e2e.md#comandos-multilinha) confirma a cópia sem PS2. Falta conferir a cópia entre blocos sem decorações do prompt. |
| T06 | Parcial | Arquivos por arrasto/colagem e imagens como caminhos temporários, com citação adequada ao shell em primeiro plano e limpeza em falhas. OSC 52 implementado com escrita configurável e sem leitura. Verificar que colar não executa comandos por conta própria. |
| R01 | Parcial | Atualizar apenas linhas e metadados alterados por buffer em voo. Instrumentar bytes enviados, glifos, tempo de CPU e GPU. Digitar um caractere sem reenviar o atlas inteiro. Em repouso estável, manter zero envios. Testar saída contínua, arrasto de janela e alternância de escala. |

Referências — [terminal e protocolos](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/term/osc.rs), [seleção](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/renderer/selection_tests.rs), [controle de uploads](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/dirty.rs), [validações manuais](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/docs/manual-gates.md) e [divergências entre emuladores](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/docs/oracle-divergences.md).

### P1 — Experiência de uma sessão

| ID | Estado | Entrega e aceite |
|---|---|---|
| D01 | Parcial | Definir os oito papéis de cor, métricas da grade e da interface, cabeçalho compacto, área de conteúdo e indicador de rolagem. Conferir contraste, foco, tamanho mínimo e o espaço reservado em 100%, 150% e 200% conforme o [guia visual](design-ux.md). |
| S01 | Parcial | Integrar zsh, bash, fish e Nushell sem editar os arquivos pessoais. Consumir OSC 7 e 133 A/B/C/D. Confirmar diretório, comando, duração e status sem duplicar blocos no redesenho do prompt. O [E2E de histórico](e2e.md#sugestões-de-histórico) cobre HISTFILE personalizado em Bash e Zsh. O [teste simultâneo](e2e.md#histórico-compartilhado) cobre importação nos dois sentidos e gravação sem duplicação. O [E2E de recarga do Zsh](e2e.md#recarga-do-zsh) cobre realce de sintaxe, troca de tema, substituição das listas de hooks e novo atalho para →. Sem integração, manter o shell utilizável. |
| S02 | Parcial | Após S01, identificar blocos em execução, sucesso, erro e interrupção. Ir ao bloco anterior/seguinte, desenhar tempo à direita, marcador e profundidade opcionais. Preservar a linha do prompt ao limpar tela e histórico. Testar com saída parcial e comandos consecutivos. |
| S03 | Parcial | A entrada fixa exibe uma linha, como no [MetalTerm](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/renderer.rs#L706-L712). Bash e Zsh editam continuações na grade e sugerem comandos do histórico com aceite por →, End, Ctrl+E ou, palavra por palavra, Alt+→. Tab fica com o shell. Sem correspondência, o [catálogo local](../crates/vt-shell/src/completion/catalog.rs) completa subcomandos de dez ferramentas. Conferir colagem multilinha, digitação antecipada, clique no cursor e exclusão. Ceder espaço a perguntas de inicialização, REPL, agentes e TUI. Restaurar o prompt ao voltar. |
| S04 | Parcial | Barra de status com caminho, branch, alterações, arquivos novos, commits à frente, stash e ambiente Python quando disponível. Atualizar fora da thread gráfica. Trocar entre repositório e diretório comum sem exibir dados antigos. |
| S05 | Parcial | Links explícitos OSC 8, URLs e caminhos detectados. Sublinhar somente o trecho sob o modificador. Resolver caminhos pelo diretório da linha, preservar através de T01 e impedir que um caminho remoto seja aberto como local. |
| U01 | Parcial | Busca na sessão e no histórico após T01. Implementar contador, anterior/próximo, caixa, regex, palavra inteira, busca da seleção e destaque. Cobrir zero resultados, padrão inválido, IME e fechamento com Esc. |
| U02 | Parcial | Paleta de comandos com filtro aproximado, grupos, teclas, recentes persistidos e confirmação destrutiva. Uma sobreposição por vez. Ao fechar, devolver foco ao painel sem enviar a consulta ao shell. Incluir ações conforme forem implementadas. |
| N01 | Parcial | OSC 9, 777 e 99 enviam notificações de desktop, com foco ao clicar, botões, atualização e condição de foco. OSC 9;4 só altera o progresso, mostrado na linha inferior da aba. Falta oferecer as opções de BEL, preferências para filtrar notificações e imagens enviadas pelo programa. |

Referências — [integração e blocos](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/semantic.rs), [decisão do dock](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/pty.rs), [Nushell](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/docs/nushell-integration.md), [Git](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/gitstatus.rs), [completação](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/completion.rs) e [links](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/path_link.rs).

### P2 — Janelas, abas e painéis

| ID | Estado | Entrega e aceite |
|---|---|---|
| W01 | Parcial | Separar janela, aba e painel. Cada painel possui PTY, diretório, grade, histórico e seleção. Abrir outra janela e alternar o foco sem misturar entrada, área de busca ou saída. Fechar uma sessão sem encerrar as demais. |
| W02 | Parcial | Após W01 e D01, criar, renomear, selecionar, reordenar e fechar abas. Incluir anterior/próxima, acesso numérico, lista geral, fechar outras, botão de criação e menu contextual. Testar 1 → 2 → 1 abas, opção global e exceção por janela. |
| W03 | Parcial | Após W01, dividir nos dois eixos em árvore, inclusive para esquerda e cima pelo menu. Focar por direção e ordem, arrastar ou mover separadores, equalizar, maximizar e restaurar. Num arranjo misto, conferir o tamanho de cada PTY e o foco após fechar. |
| W04 | Parcial | Após W02 e S02/N01, mostrar atividade, sucesso breve, falha persistente em segundo plano e progresso. Iniciar abas sem travar, continuar drenando PTYs ocultos, liberar buffers dispensáveis e retomar sem piscar nem perder foco. |
| W05 | Pendente | Mover abas entre janelas e destacar para nova janela por menu e arrasto. Prévia, destino de inserção, cancelamento e rolagem nas bordas devem preservar PID, diretório, divisões e histórico. |
| W06 | Parcial | Completar confirmação por processo ativo ou várias abas, cancelamento, opção de manter painel após saída e restauração optativa de layout, foco e diretórios com shells novos. Rejeitar estado inválido e não reexecutar comandos anteriores. |
| W07 | Decisão | Adaptar links efêmeros de aba ao Linux. Definir esquema e variável de ambiente próprios. Abrir o link deve focar a aba e o painel lembrado, respeitando o compositor. Links inválidos, encerrados ou anteriores à reinicialização não produzem ação. |

Referências — [abas personalizadas](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/release-notes/0.2.0.md), [menus](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/menu.rs), [divisões](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/split.rs), [restauração](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/window_restore.rs) e [links de aba](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md#tab-deep-links).

### P3 — Personalização e integração de desktop

| ID | Estado | Entrega e aceite |
|---|---|---|
| C02 | Parcial | Após C01, janela de preferências própria com seis destinos, estados inválidos, alcance das mudanças, restauração e dados da máquina. Editar no disco e na interface sem perder comentários, ordem ou chaves externas. Cada um dos 40 campos deve ter teste ou decisão explícita de plataforma. |
| D02 | Parcial | Catálogo de temas clássicos e materiais, prévia, seleção imediata, grão e brilho. Importar temas Ghostty/Kitty sem sobrescrever arquivos, criar modelo e recarregar sob demanda. Conferir ANSI 16, cubo de cores e RGB explícito. |
| D03 | Parcial | Movimento da entrada, apagamento, cursor, saída, rolagem e status. Respeitar redução de movimento, duração zero, foco, economia de energia, limite de quadros e substituição optativa do spinner. Verificar que efeitos terminados deixam de solicitar quadros. |
| L01 | Parcial | Traduzir serviços do Finder, Dock e menus de aplicativo para ações do desktop e gerenciador de arquivos. Incluir abrir pasta em janela/aba, ajuda, versão, notas de versão e relato de problemas. Definir pacote e atualização conforme o canal Linux. |
| L02 | Decisão | Avaliar acessibilidade via AT-SPI, foco por teclado, anúncio da aba selecionada e ações de fechar. Validar em leitor de tela e com movimento reduzido. Adaptar ativação, blur e restauração ao suporte de cada compositor. |
| Q01 | Parcial | Ampliar [E2E](e2e.md) com capturas por estado, testes diferenciais de VT, latência de entrada e fluxo prolongado. Avaliar a ponte local de automação do Metalterm separadamente. O binário normal deve continuar sem o canal de teste. |

Referências — [preferências](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/settings_ui/screen.rs), [temas](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/theme.rs), [serviços](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/services.rs), [acessibilidade](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/tabbar/accessibility.rs) e [ponte de desenvolvimento](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md#agent-bridge).

Os casos de teclado, IME e zsh seguem as [correções da versão 0.2.1](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/release-notes/0.2.1.md).

## Como fechar uma tarefa

1. Vincular a implementação e os casos de teste ao ID. Indicar se a equivalência foi verificada em código, em captura ou por uso interativo. Registrar qualquer diferença intencional do Linux.
2. Executar os testes pertinentes e o [cenário gráfico](e2e.md) para mudanças visuais ou de entrada. Medir em condições comparáveis. Distinguir callbacks, tempo de GPU e latência percebida.
3. Atualizar este backlog, o README e o exemplo TOML somente com o que passou a funcionar. Ao mudar a revisão do Metalterm, conferir novamente campos, menus, padrões, notas de versão e itens removidos.
