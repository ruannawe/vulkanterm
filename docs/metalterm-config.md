# Configurações do Metalterm e lacunas do VulkanTerm

[Voltar ao backlog](backlog.md) · [Guia de design](design-ux.md) · [Exemplo funcional do VulkanTerm](settings.example.toml)

## O que funciona hoje

O [leitor atual](../crates/vt-app/src/config.rs) abre `$XDG_CONFIG_HOME/vulkanterm/settings.toml` ou `~/.config/vulkanterm/settings.toml` na inicialização e após gravação ou substituição atômica. A tabela lista as opções locais. A matriz abaixo dela descreve a referência. O exemplo usa os padrões visuais da instalação nova. Com tema vazio e cores padrão, a paleta ANSI segue o tema `metalterm`.

| Grupo | Chaves e padrões locais |
|---|---|
| `window` | `title = "vulkanterm"`, `width = 1280`, `height = 800`, `opacity = 1.0`, `always_show_tabs = false`, `close_on_exit = true`, `confirm_close = "running"` |
| `colors` | `background = "#0b0b0f"`, `foreground = "#e2d8c9"` |
| `shell` | `command = ""` para novas sessões e `scrollback = 10000` ao vivo, de 0 a 50000. `input_dock = true` fixa a entrada com integração OSC 133. `git_status = false` desliga a consulta local a Git |
| `appearance` | `theme = ""` mantém as cores locais. Um tema substitui fundo, texto e ANSI 16. `command_gutter = false` |
| `appearance.material` | `grain = 1.0`, `sheen = 1.0` |
| `scroll` | `smooth = true` |
| `typography` | `family = "monospace"`, `font_size = 14.0` em pixels lógicos, `line_height = 1.2`, `cursor = "bar"` |
| `motion` | `feed_lift = "smooth"`, `keypress = "rise"`, `delete_mode = "shatter"`, `cursor_motion = "ease"` (cada um aceita `"off"`), `duration = 240`, `status_bar_animation = "on"`, `reduce_motion = "system"`. Veja a tabela Motion abaixo |

## Compatibilidade dos arquivos

O VulkanTerm usa os mesmos nomes em 23 dos 40 campos da referência. As seis opções locais são `window.title`, `window.width`, `window.height`, `colors.background`, `colors.foreground` e `shell.git_status`. As outras 17 chaves da referência ainda não têm efeito.

Na ausência de `settings.toml`, o programa lê e monitora `config.toml`. A primeira gravação pelo painel ou pelo seletor de temas cria o novo arquivo e preserva o original. O leitor reconhece os [quatro nomes antigos](../README.md#upgrading-from-configtoml) nos dois arquivos. O nome novo tem prioridade para cada opção. Os dois arquivos nunca são mesclados.

## Inventário de referência

**As tabelas seguintes são especificações para o backlog.** Copiá-las para o TOML local não habilita recursos. O Metalterm usa `~/.config/metalterm/settings.toml`. O VulkanTerm mantém seu próprio diretório.

A revisão [6a4306a](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/settings.rs) define [40 caminhos](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/settings.rs#L259-L313), seus [padrões](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/settings.rs#L422-L560), [opções e intervalos](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/settings.rs#L1228-L1378) e [quando entram em vigor](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/settings.rs#L380-L396). A organização abaixo segue a [janela real](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-shell/src/settings_ui/screen.rs), que agrupa a tipografia em Appearance. Os caminhos TOML têm agrupamentos próprios.

**Aplicação na referência** — Ao vivo significa próximo quadro. Grade exige recalcular a geometria e avisar o PTY. Sessão afeta novos processos. Início afeta a próxima abertura do aplicativo. As aspas distinguem opções textuais de booleanos.

### Appearance · 17 campos

| Chave de referência | Padrão | Aplicação | Opções, lacuna local e tarefa |
|---|---|---|---|
| `appearance.theme` | `"metalterm"` | Ao vivo | Tema completo ou `custom:<arquivo>`. 36 paletas locais. Falta importar. D01/D02 |
| `appearance.material.grain` | 1,0 | Ao vivo | 0,3–1,8 em passos de 0,05. Apenas materiais. D02 |
| `appearance.material.sheen` | 1,0 | Ao vivo | 0–1,6 em passos de 0,05. Zero é fosco. D02 |
| `typography.font_size` | 14 pt | Grade | 10–20 pt, passo 0,5. O painel usa passos de 0,5 pixel lógico e aceita de 6 a 128. T03 |
| `typography.line_height` | 1,2 | Grade | 1–1,4, passo 0,05. Local ajustável, padrão 1,2. T03 |
| `typography.family` | `""` | Grade | Vazio usa `monospace` no Linux. T03 |
| `appearance.ui_scale` | 1,0 | Grade | 0,9–1,3, passo 0,1. Escala da interface independente da escala do monitor. D01 |
| `window.opacity` | 1,0 | Ao vivo | 0,6–1, passo 0,05. Local aceita 0–1 ao vivo. Preservar arquivos existentes. C01 |
| `window.background_blur` | 0 | Ao vivo | 0–64, passo 1. Depende do compositor no Linux. L02 |
| `window.transparent_bars` | `true` | Ao vivo | Aplicar a opacidade também ao cabeçalho e ao rodapé. D01 |
| `window.always_show_tabs` | `false` | Ao vivo | Forçar a faixa mesmo com uma única aba. W02 |
| `window.restore_windows` | `false` | Início | Restauração optativa. W06 |
| `appearance.command_duration_threshold` | 1 s | Ao vivo | 0 / 0,5 / 1 / 1,5 / 2 / 3 / 5 / 10 s e desativado, codificado como 10,5. S02 |
| `appearance.command_gutter` | `false` | Ao vivo | Marcas à esquerda dos comandos. S02 |
| `appearance.block_depth` | `false` | Ao vivo | Separação visual entre blocos. S02 |
| `typography.cursor` | `"bar"` | Ao vivo | `bar`, `block`, `underline`. Local aceita os três formatos. Respeitar DECSCUSR. T03 |
| `typography.cursor_blink` | `true` | Ao vivo | Pausar ao digitar. Hoje não pisca. D03 |

### Motion · 8 campos

| Chave de referência | Padrão | Aplicação | Opções e tarefa D03 |
|---|---|---|---|
| `motion.feed_lift` | `"smooth"` | Ao vivo | `off`, `smooth`, `spring` |
| `motion.keypress` | `"rise"` | Ao vivo | `off`, `fade`, `rise`, `pop`, `extrude`, `heat`, `echo`, `drop`, `ink`, `squeeze` |
| `motion.status_bar_animation` | `"on"` | Ao vivo | `off`, `on`. Transição de caminho e contadores |
| `motion.delete_mode` | `"shatter"` | Ao vivo | `off`, `iris`, `undertow`, `echo`, `bleed`, `unravel`, `recede`, `sublime`, `shatter` |
| `motion.cursor_motion` | `"ease"` | Ao vivo | `off`, `ease`, `spring`, `smear`, `squash`, `phosphor`, `arc` |
| `scroll.smooth` | `true` | Ao vivo | Localmente, `scroll.smooth` suaviza o deslocamento visual após passos de linha |
| `motion.duration` | 240 ms | Ao vivo | 0–600 ms, passo 20. Zero desativa as transições |
| `motion.reduce_motion` | `"system"` | Ao vivo | `system`, `on`, `off`. Ao iniciar, consulta o portal do desktop via `busctl`. Se indisponível, lê arquivos do KDE e GTK. Sem preferência detectada, permite animações |

### Shell · 5 campos

| Chave de referência | Padrão | Aplicação | Opções, lacuna local e tarefa |
|---|---|---|---|
| `shell.command` | `""` | Sessão | Vazio segue `$SHELL`. Hoje há fallback para `/bin/sh`. S01 |
| `shell.input_dock` | `true` | Sessão | Entrada fixa exclusiva da integração zsh. S03 |
| `shell.working_directory` | `"same"` | Sessão | `same`, `home`, `repo`. Novos painéis usam o diretório local do shell ativo quando acessível. W01 |
| `shell.startup_command` | `""` | Sessão | Executar uma vez antes do prompt em shell compatível. Avisar se não houver integração. S01 |
| `shell.scrollback` | 10.000 | Ao vivo | 0–50.000, passo 1.000. Implementado ao vivo. T01 |

### Keys · 2 campos

| Chave de referência | Padrão | Aplicação | Opções e tarefa T04 |
|---|---|---|---|
| `keyboard.left_option` | `"auto"` | Ao vivo | `auto`, `native`, `esc`. Adaptar Alt esquerdo ao layout XKB |
| `keyboard.right_option` | `"auto"` | Ao vivo | Mesmas opções, independentes. Preservar AltGr e composição |

### Renderer · 2 campos

| Chave de referência | Padrão | Aplicação | Opções e tarefa D03 |
|---|---|---|---|
| `renderer.frame_cap` | `"display"` | Ao vivo | `"display"`, `"60"`, `"120"`. Hoje segue callbacks do compositor |
| `renderer.energy_saving` | `false` | Ao vivo | Política de segundo plano. Manter o repouso sem trabalho quando possível |

### Other · 6 campos

| Chave de referência | Padrão | Aplicação | Opções, lacuna local e tarefa |
|---|---|---|---|
| `motion.intensity` | 1,0 | Ao vivo | 0–1,8, passo 0,05. D03 |
| `window.close_on_exit` | `true` | Ao vivo | Implementado, inclusive manter painel. W06 |
| `window.confirm_close` | `"running"` | Ao vivo | `never`, `running`, `always`. W06 |
| `window.bell` | `"off"` | Ao vivo | `off`, `audible`, `attention`, `visual`. N01 |
| `clipboard.osc52` | `"write"` | Ao vivo | `off` ou `write`. Sem leitura. Definir a política local antes de habilitar escrita por programas. T06 |
| `renderer.substitute_spinner` | `false` | Ao vivo | Substituição visual optativa do indicador Braille. D03 |

## Contrato de edição proposto para C01 e C02

- Distinguir ausência, valor inválido e chave desconhecida. Testar edição externa, gravação por troca de arquivo, arquivo incompleto e duas janelas abertas. Evitar ciclos entre gravação e recarga.
- Ao salvar, preservar comentários, ordem e opções que esta versão não entende. Atualizar só o campo modificado. Oferecer restauração por campo, grupo e conjunto, com confirmação para redefinir tudo.
- Mostrar quando cada alteração vale. Mudanças de fonte devem preservar a posição lógica do cursor. Alterar o shell padrão não encerra uma sessão em andamento. Oferecer reinício explícito, adiamento ou cancelamento quando aplicável.
- Distinguir controles funcionais, dados somente para leitura e opções ilustrativas. Na referência, shell de login, remapeamento geral, pausa quando oculto, tamanho do atlas e posicionamento subpixel aparecem como controles inativos. A ficha da máquina exibe GPU, renderizador, família e residência do atlas. Esses itens não ampliam a lista de 40 chaves.

