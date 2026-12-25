# Design e experiência de uso

[Backlog](backlog.md) · [Configurações](metalterm-config.md) · [Metalterm 0.2.1](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md)

## Visual implementado no Wayland

A [demonstração do Metalterm](https://metalterm.dev/) orienta a paleta e a composição. O [desenho da janela](../crates/vt-app/src/chrome.rs) usa pixels lógicos e fonte de interface de 13 px, independente do zoom da grade. O cabeçalho compacto mede 34 px. O título central aparece apenas quando o aplicativo desenha a moldura. Com a faixa de abas visível, a altura passa a 45 px e uma linha âmbar identifica a aba ativa. Cada painel possui um rodapé de 34 px. A faixa de entrada ocupa pelo menos 48 px lógicos. O conteúdo dos painéis sem foco tem contraste reduzido.

Quando o [compositor assume a decoração](visual/server.png), o cabeçalho mantém as ações do terminal. Quando o [aplicativo desenha a moldura](visual/client.png), os controles monocromáticos ficam à direita. Minimizar e maximizar aparecem conforme o suporte do compositor. A engrenagem de 20 × 20 px lógicos abre as preferências e tem área de clique de 34 px de largura. Arraste o espaço livre do cabeçalho para mover a janela ou as bordas para dimensioná-la. O botão `+` cria uma aba e `…` abre a paleta. A busca aparece no canto superior direito. Clique em `Aa`, `.*` ou `ab` para alternar caixa, expressão regular e palavra inteira. As setas percorrem os resultados. Esc fecha a busca ou a paleta.

O [E2E](e2e.md) gerou as capturas de [sessão](visual/default.png), [abas](visual/tabs.png), [painéis com entrada fixa](visual/panes.png), [busca](visual/search.png), [comandos](visual/palette.png) e [temas](visual/theme.png). O conteúdo da sessão de demonstração é uma sequência ANSI reproduzível. A edição continua sob controle do shell. Com integração OSC 133, o VulkanTerm desloca a linha editável para a base e representa o prefixo marcado por A/B com um chevron. A saída anterior se alinha acima dessa faixa. O resultado e a duração de comandos a partir de um segundo são anotações visuais. Linhas quebradas, programas em tela alternativa e sessões sem integração podem usar a grade convencional. A opção `shell.input_dock = false` desativa essa apresentação.

Veja [digitação](visual/dock.png), [exclusão](visual/shatter.png), [remoção de palavra](visual/word.png), [rolagem](visual/scrolled.png) e [preferências](visual/preferences.png). Abaixo estão os critérios de paridade, inclusive itens em aberto no [backlog](backlog.md).

## Janela, abas e foco · D01, W01–W06

| Situação | Comportamento esperado |
|---|---|
| Uma aba, preferência padrão | Cabeçalho compacto, sem faixa de abas. A grade recebe a altura liberada. |
| Uma aba com vários painéis | Manter o mesmo cabeçalho compacto. Contar abas, não PTYs. |
| Uma aba e opção local de mostrar | Exibir a faixa só nessa janela. Permitir ocultá-la sem mudar o arquivo global. |
| Preferência global ativa ou duas ou mais abas | Exibir a faixa. Desabilitar a ação local de ocultar enquanto ela for obrigatória. |
| Volta a uma aba | Reavaliar preferências global e local e ajustar o PTY apenas se as dimensões mudarem. |
| Arrasto externo sobre janela compacta | Mostrar o ponto de inserção temporariamente, sem mudar a grade durante a prévia. Esc cancela. |

A [barra](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/tabbar.rs) pertence à janela. O [menu local](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/window_background/tabs.rs#L264-L355) mantém a preferência global intacta. O [layout](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/tab_layout.rs) usa faixa de 45 pt, abas de 34 pt de altura e 120–180 pt de largura, intervalo de 3 pt. O cabeçalho compacto deriva de 28 pt × 1,2 antes do zoom. O VulkanTerm segue a preferência do compositor pelo [protocolo de decoração do Wayland](https://wayland.app/protocols/xdg-decoration-unstable-v1). Sem esse protocolo, o aplicativo desenha os controles. Em tela cheia, oculta os controles da janela.

- **Abas** — Larguras iguais e adaptativas. Distinguir inativa, sob o ponteiro e selecionada por preenchimento e contraste. Mostrar fechamento ao passar o ponteiro. Manter a aba ativa à vista, com rolagem, lista geral, criação e acesso às preferências. Evitar flashes na troca de contexto.
- **Atividade** — Diferenciar execução, sucesso breve e falha em segundo plano. Indicar progresso explícito na borda inferior. Reduzir movimento sem esconder o estado. O texto acessível deve informar a situação sem depender da cor.
- **Painéis** — Uma aba pode misturar divisões verticais e horizontais. Exibir foco inequívoco. Maximizar preserva a árvore e as proporções anteriores. Voltar à aba restaura o último painel ativo. Uma transferência entre janelas mantém o processo original.
- **Fechamento** — Distinguir painel, aba, outras abas e janela. Mostrar o alcance antes de interromper trabalho. Cancelar mantém foco e processos. Restaurar uma janela salva inicia shells novos nos diretórios recuperáveis.

## Grade, comando e status · T01–T05, S01–S05

A [geometria](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/grid.rs) usa 16 pt nas laterais, 10 pt de margem inferior, faixa de status de 28 pt e marcador de comando de 2 pt a 4 pt da esquerda. O VulkanTerm reserva 16 pixels lógicos nas laterais e 10 acima e abaixo da grade. Medir o avanço da fonte, separar zoom da interface de escala física e alinhar células, ponteiro e IME após cada mudança de monitor.

| Superfície | Interação a validar |
|---|---|
| Histórico | Indicador fino de 3 pt, sem trilho permanente. Desaparecer cerca de um segundo após o gesto. A chegada de texto sozinha não deve fazê-lo surgir. Manter a posição ao ler o passado. |
| Comando | Usar limites informados pelo shell. Alinhar tempo à direita, evitar sobrepor o texto e respeitar o limiar. Marcador lateral e profundidade começam desligados. Excluir tudo isso da cópia. |
| Entrada fixa | No zsh integrado, manter o editor acima do status e a saída mais recente logo acima da entrada. Exibir indicação de entrada somente quando o shell estiver pronto. A sugestão é visual até ser aceita. Selecionar texto no editor permite excluí-lo sem apagar a saída. |
| Prompt nativo | Preservar a edição do bash, fish e Nu e do zsh com dock desligado. Clique que move o cursor depende da capacidade anunciada pelo shell. Não confundir clique com arrasto de seleção. |
| Programa interativo | Ocultar o dock e devolver a altura ao programa, inclusive em REPL e agentes que ficam na tela principal. Ao encerrar, restaurar o editor no lugar correto. |
| Status | Usar diretório e contexto do painel ativo. Mostrar indicadores Git quando houver repositório e ambiente Python quando informado. Truncar caminhos longos sem encobrir o prompt. |
| Links e seleção | Modificador e ponteiro destacam somente o destino clicável. Duplo clique seleciona palavra, triplo seleciona linha sem brancos finais. O [menu de contexto](visual/context.png) oferece copiar, colar, dividir e limpar com ações indisponíveis desabilitadas. |

Fontes — [indicador de rolagem](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/rail.rs), [editor do dock](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/renderer/dock_selection.rs), [contexto do shell](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/shell_context.rs), [suporte por shell](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/docs/nushell-integration.md) e [mudanças recentes](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/release-notes/0.2.1.md).

## Busca, paleta e preferências · U01, U02, C02

| Superfície | Posição e hierarquia | Entrada e saída |
|---|---|---|
| [Busca](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/overlay/find.rs) | Cartão no alto à direita, largura de 276 pt, recuos superior de 12 pt e lateral de 14 pt, raio de 10 pt. Primeira linha com consulta e contador. Segunda com caixa, regex e palavra inteira. Não escurecer os resultados. | Indicar ocorrência atual e total. Navegar nos dois sentidos. Esc remove consulta e destaques. Preservar coluna do cursor, composição e texto do shell. |
| [Paleta](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/overlay/palette.rs) | Painel centralizado, até 720 × 440 pt, a 72 pt do topo, raio de 12 pt. Atenuar o fundo. Exibir consulta, contador, ações, atalhos e faixa preenchida na seleção. | Agrupar sessão, blocos, temas e preferências. Ordenar por correspondência e uso recente. Ações destrutivas não lideram sugestões genéricas. Exigir segunda confirmação em até 1,6 s. |
| [Preferências](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/settings_ui/mod.rs) | Janela separada, lateral de 196 pt, itens de 30 pt, conteúdo com margem de 24 pt, rodapé de 32 pt. Um painel rolável por seção. | Abrir novamente traz a janela existente à frente. Esc fecha. Exibir erros, aplicação futura, redefinição e informações reais do dispositivo. A edição visual e a manual compartilham um arquivo. |

Busca e paleta ocupam a mesma [camada sobre a sessão](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/overlay/mod.rs). Alternar entre elas sem empilhar painéis. A saída continua sendo atualizada. Ao iniciar o fechamento, a próxima tecla já pertence ao terminal. Reduzir medidas e limitar a lista em janelas pequenas, mantendo consulta, foco e ação selecionada visíveis.

## Aparência e movimento · D01–D03

O [README da referência](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md#features) cita 22 temas. A [tabela compilada](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/theme.rs#L455-L1025) e as [contagens do seletor](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/settings_ui/screen.rs) coincidem em **36**, sendo 21 materiais e 15 clássicos. Adotar o inventário do código para a comparação. A aba Custom é separada e não aumenta o total embutido.

| Grupo | Identificadores a conferir |
|---|---|
| Materiais escuros (17) | `anodised-obsidian`, `dark-ceramic`, `carbon-surface`, `smoked-glass`, `obsidian-paper`, `soft-oled`, `volcanic-stone`, `graphite-fabric`, `liquid-graphite`, `soft-touch-polymer`, `meteorite-steel`, `urushi-nightfall`, `charred-oak`, `nocturne-velvet`, `deep-field`, `slate-vellum`, `forged-carbon` |
| Materiais claros (4) | `bone-china`, `cold-pressed`, `sunlit-alabaster`, `brushed-aluminium` |
| Clássicos (15) | `metalterm`, `graphite`, `ember`, `abyss`, `orchid`, `phosphor`, `nocturne`, `slate`, `solstice`, `dune`, `grape`, `repo`, `palenight-dark`, `palenight`, `cappuccino` |

A paleta de referência `metalterm` define fundo `#0b0b0f`, texto `#e2d8c9`, secundário `#75726b`, destaque `#ffb46e`, link `#ffd0a2`, aviso `#f0c674`, erro `#d4826f` e sucesso `#8fa896`. Usar esses papéis para comparar legibilidade e hierarquia. A paleta padrão local continua inalterada.

- O tema selecionado recebe borda de destaque. Exibir grão e brilho só para materiais. Derivar ANSI 16 do tema, respeitar cores fornecidas em importações e manter o cubo e as cores RGB explícitas.
- Em [temas personalizados](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/README.md#custom-themes), importar Ghostty e Kitty para uma cópia `.theme` sem sobrescrever, criar a partir do tema atual e abrir a pasta. Só listar arquivos ao entrar ou recarregar a seção. Com tema personalizado persistido, abrir apenas o arquivo escolhido.
- Conferir estados parado, digitando, rolando, sem foco e em segundo plano. Cancelar animações ao terminar. Testar movimento reduzido e duração zero. O cursor deve continuar localizável. Separar o piscar do cursor das animações de transição.
- O catálogo atual não exige dobrar blocos de saída. O recurso foi removido na [versão 0.1.9](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/release-notes/0.1.9.md). Não confundir indicadores de progresso com substituição automática de barras de progresso.

## Atalhos e validação

A [lista de referência](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/settings_ui/screen.rs#L317-L504) usa teclas macOS. Os [menus](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/menu.rs) também expõem ações sem atalho. A tabela indica o que funciona hoje no Linux e o que ainda precisa de desenho. Reservar Ctrl+C e Ctrl+D para o PTY.

| Fluxo | Metalterm | VulkanTerm |
|---|---|---|
| Copiar e colar | ⌘C / ⌘V | Ctrl+Shift+C / Ctrl+Shift+V, disponíveis |
| Página anterior/seguinte | Shift+Page Up / Page Down | Disponíveis |
| Busca, próxima e anterior | ⌘F, ⌘G, ⌘⇧G | Ctrl+Shift+F, Enter e Shift+Enter |
| Usar seleção, voltar à seleção, selecionar tudo | ⌘E, ⌘J, ⌘A | Ctrl+Shift+F usa a seleção. Ctrl+Shift+J volta à borda mais próxima. Ctrl+Shift+A seleciona o histórico e a tela ocupada |
| Paleta e limpar histórico | ⌘⇧P, ⌘K | Ctrl+Shift+P e Ctrl+Shift+K. A limpeza mantém a linha do cursor e fica indisponível em tela alternativa |
| Preferências e zoom | ⌘ vírgula, ⌘+ / ⌘− / ⌘0 | C02/T03 |
| Comando anterior e seguinte | ⌘↑ / ⌘↓ | Ctrl+Shift+↑ / ↓ |
| Janela, aba, alternar aba | ⌘N, ⌘T, ⌘⇧[ / ⌘⇧], Ctrl+Tab | Ctrl+Shift+N / T e Ctrl+Page Up / Page Down |
| Dividir à direita e abaixo | ⌘D / ⌘⇧D | Ctrl+Shift+D / E |
| Fechar painel, aba, janela | ⌘W, ⌥⌘W, ⌘⇧W | Ctrl+Shift+W fecha painel. Ver W06 |

**Revisão visual proposta.** Comparar imagens das mesmas entradas em uma sessão, duas abas, árvore mista, busca sem resultados e com resultados, paleta, preferências e TUI. Registrar tema, fonte, escala, tamanho, compositor, revisão e estado do foco. Repetir com janela estreita e tema claro. Verificar o retorno ao shell por teclado, ausência de cortes e custo em repouso. Ainda não há capturas pareadas do macOS neste projeto.

