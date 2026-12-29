# Teste de renderização e consumo no Linux

O teste em `crates/vt-app/tests/e2e.rs` executa o binário real com uma saída virtual de 800 × 480 a 60 Hz. O compositor Weston usa GL e o VulkanTerm usa Vulkan. A captura inclui apenas a saída do compositor temporário. O teste não altera o arquivo TOML do usuário.

## Execução

Para os testes sem interface gráfica, use o comando do [README](../README.md#test). Para os testes gráficos, execute os comandos abaixo na raiz do repositório após instalar as dependências.

```sh
cargo test --locked --release -p vulkanterm --test ime -- --ignored
VT_TEST_TUIS=1 VT_TEST_SHELLS=1 cargo test --locked --release -p vulkanterm --features e2e --test e2e -- --ignored --nocapture --test-threads=1
```

O primeiro comando usa Sway e wtype. O segundo usa Weston com suporte a headless, GL, desktop, kiosk, `--fake-seat` e `weston-screenshooter`, uma fonte monoespaçada e `getconf`. Os testes usam `/bin/sh`, `stty` e `seq`. O teste precisa de acesso a `/proc` e de drivers compatíveis. Confira o dispositivo selecionado em `app.log` antes de comparar máquinas.

Com Nix, `nix-shell --run scripts/test.sh` executa a formatação, o Clippy, os testes unitários e os gráficos. Os cenários funcionais rodam em paralelo e o `wayland_vulkan`, que mede desempenho, roda sozinho no fim.

A execução normal de `cargo test` dispensa o compositor. A opção `--features e2e` compila a instrumentação e `--ignored` seleciona os testes gráficos. Use `--test-threads=1` para evitar que o teste de redimensionamento interfira nas medidas de desempenho. Apenas o processo criado pelo teste recebe `VT_E2E_REDRAWS` para forçar os redesenhos.

A suíte completa usa Git, Bash, Zsh, Fish, Nushell, wl-clipboard, vttest e as ferramentas dos cenários de [SSH](#ssh-e-terminfo) e [tela alternativa](#aplicativos-em-tela-alternativa). Para testar os plugins do Zsh, defina `VT_TEST_ZSH_HIGHLIGHT` e `VT_TEST_ZSH_AUTOSUGGESTIONS` com os caminhos dos arquivos `zsh-syntax-highlighting.zsh` e `zsh-autosuggestions.zsh`, respectivamente. As capturas e métricas do cenário principal ficam em `target/tmp/vulkanterm-e2e/`.

### Ambiente opcional com Nix

Se você usa Nix, execute `nix-shell` na raiz do repositório antes dos comandos do README ou deste guia. O [shell.nix](../shell.nix) disponibiliza as ferramentas, configura as bibliotecas de execução e define os caminhos dos plugins do Zsh. O driver Vulkan e as fontes vêm do sistema.

## Migração das preferências

O cenário `wayland_vulkan` começa com `config.toml`, troca esse arquivo por gravação atômica e testa uma recarga inválida e outra válida. Ao salvar o tema pela interface, verifica a criação de `settings.toml`, os nomes novos, um comentário e o conteúdo original intacto. O restante do cenário edita o novo arquivo com a sessão aberta. O teste clica em Squeeze e em 300 ms no painel Motion, muda Erase pelo teclado e verifica os três valores gravados. Com `VT_TEST_SHELLS=1`, o Bash exercita cada efeito de digitação e exclusão. O teste confere a seleção do efeito ao montar os glifos e captura Shatter para revisão visual.

## Composição de texto no Wayland

Execute `cargo test --locked --release -p vulkanterm --test ime -- --ignored --nocapture`. O [teste em Rust](../crates/vt-app/tests/ime.rs) abre o Sway sem monitor físico com GLES2, diretório de execução privado e teclado virtual via wtype. Um método de entrada de teste usa `input-method-v2` para conversar com o VulkanTerm por meio do compositor e de `text-input-v3`. A aplicação roda sem instrumentação.

O cenário inicia uma composição no terminal e muda o foco antes de confirmar. Na busca, na paleta e na renomeação, confere que a prévia de `に` deixa o campo vazio, confirma `ação` e substitui os três bytes finais por `úcar`. Ao voltar ao shell, combina uma confirmação em português e japonês com teclas mortas de til e acento agudo. O arquivo gravado pelo shell deve conter exatamente `ação日本ãé`.

O teste verifica o texto transmitido. A aparência da janela de candidatos com IBus ou Fcitx5, o teclado ABNT2 físico e o alinhamento em escalas fracionárias ainda precisam de conferência manual.

## Teclado Kitty

O mesmo teste do Sway executa um script com a PTY em modo bruto. Ele consulta o estado inicial, ativa a opção 1 e compara os bytes de Ctrl+Enter, Ctrl+A, Esc e Enter. Ao remover o nível da pilha, o script confirma a resposta zero e os bytes tradicionais de Ctrl+Enter e Ctrl+A.

Os testes unitários cobrem as opções 1, 4 e 16 do MetalTerm, a identidade física de uma tecla com caractere cirílico, a composição de texto, as pilhas independentes por tela, o limite de oito níveis e o reset por RIS. As opções 2 (tipos de evento) e 8 (todas as teclas como sequências de escape) ficam desativadas.

## Layouts e seleção

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- --ignored --test-threads=1 keyboard_layouts selection_gestures`. Os dois cenários usam o Weston e uma PTY em modo bruto.

- `keyboard_layouts` injeta eventos com símbolos obtidos de mapas XKB russos e brasileiros. Com Ctrl, as posições de C, D e [ produzem os bytes 3, 4 e 27. Sem Ctrl, a sessão recebe `с` e `ç` em UTF-8. O teclado é simulado.
- `selection_gestures` testa o arraste por palavras e linhas, a direção da seleção, Shift+seta e Shift+clique. Na entrada fixa, um clique triplo seleciona o comando sem o prompt. Shift+esquerda envia a seta normal à PTY em modo de aplicação. O programa move o cursor duas colunas e a seleção deve conter os dois caracteres percorridos.
- Com `VT_TEST_TUIS=1`, o cenário `wayland_vulkan` verifica se a rolagem e uma nova seleção alcançam o conteúdo da tela principal depois de sair do tmux.

## Sugestões de histórico

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- history_suggestions --ignored --nocapture`. O Weston abre sessões isoladas de Bash e Zsh com um HISTFILE temporário. O cenário confere a preferência pelo comando mais recente, a aceitação de texto acentuado com →, da próxima palavra com Alt+→ e do restante com End, a execução somente após Enter e o descarte de uma sugestão ignorada. Um novo comando da sessão deve ficar disponível no próximo prompt. As sessões adicionais usam uma macro Readline e o plugin real `zsh-autosuggestions`.

A cada prompt, o shell envia a saída de `fc -lr -256` a um descritor de memória por sessão via `/proc`. A busca por prefixo ocorre em memória. Se o acesso ao descritor falhar ou a captura superar 256 KiB, o terminal segue sem sugestões próprias. A integração não altera as opções de persistência do shell.

O cenário também verifica que `git st` prioriza `git stash list` quando o comando existe no histórico. Sem correspondência para `docker compose bu`, Ctrl+E insere o restante de `build`. O teste cancela a linha antes de executá-la. Testes unitários cobrem as dez ferramentas, subcomandos completos, prefixos ambíguos e operações que exigem quatro letras, como `terraform dest`.

## Recarga do Zsh

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- zsh_reload --ignored --nocapture`. O teste usa um diretório pessoal temporário no Weston.

O cenário carrega três vezes um `.zshrc` com `zsh-syntax-highlighting` e um tema que redefine `PROMPT`, `precmd_functions` e `preexec_functions`. Após cada recarga, o shell executa `false`. O teste verifica o código de saída 1 e três comandos concluídos. Ele também confere a cor de `printf` nas células, o texto do tema, a posição do cursor, a entrada fixa, a sugestão do histórico e a execução de um comando com acentos. Em seguida, abre e cancela uma continuação.

Uma quarta recarga com `. ~/.zshrc` define uma macro ZLE para →. O teste confirma que a macro recebe a tecla e que a integração preserva o arquivo. A recuperação imediata das listas depende de o Zsh ainda chamar a função `precmd` da integração. O VulkanTerm preserva uma função `precmd` definida pelo usuário.

## Histórico compartilhado

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- shared_history --ignored --nocapture`. O cenário inicia duas instâncias do VulkanTerm com diretórios pessoais separados e um arquivo de histórico temporário comum. O Zsh usa `SHARE_HISTORY`. No Bash, a configuração de teste grava e importa o histórico pelo `PROMPT_COMMAND`. O VulkanTerm respeita a decisão de cada shell sobre quando compartilhar comandos.

As duas sessões precisam sugerir o comando recebido da outra após atualizar o prompt. Ao fechar as sessões, o teste confirma que cada comando aparece exatamente uma vez no arquivo.

## Comandos multilinha

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- multiline_input --ignored --nocapture`. O cenário abre sessões Bash e Zsh com arquivos de inicialização temporários no Weston. As aspas abertas provocam o prompt secundário. O teste corrige a segunda linha com Backspace, confere que a grade mantém o cursor e seleciona as duas linhas com o mouse. O `wl-paste` lê a área de transferência do compositor isolado. O texto deve preservar a quebra e dois espaços de recuo, sem incluir o prompt secundário. O teste compara o conteúdo gravado por `printf` e verifica a volta da entrada fixa após execução e após Ctrl+C.

A integração identifica continuações com uma marca invisível no PS2. Um shell que substitua esse prompt após a inicialização pode remover a marca. O teste não cobre editores que recebem um bloco colado de uma só vez.

## Notificações de desktop

Execute `cargo test --locked --release -p vulkanterm --test notify -- --ignored`. O [teste em Rust](../crates/vt-app/tests/notify.rs) abre um D-Bus e um Sway privados e registra um serviço de notificações próprio. Ele confere OSC 9, 777 e 99, atualização, botões, expiração, avisos de foco (DECSET 1004), a volta à janela e à aba de origem ao clicar e a reconexão a um serviço reiniciado. Nenhuma notificação chega à sua sessão.

## Seleção e cópia

Execute `cargo test --locked --release -p vulkanterm --test clipboard -- --ignored`. O [teste em Rust](../crates/vt-app/tests/clipboard.rs) cria um mouse virtual em um Sway privado. Ele confere copiar, colar com o botão do meio, soltar o botão fora da grade, arrastar além da borda, copiar depois que o programa redesenha a tela, Shift com o mouse capturado, o envio de Ctrl+Shift+C ao programa e OSC 52 permitido, desativado e sem leitura. A área de transferência da sua sessão não é usada.

## Pasta inicial das guias

Execute `cargo test --locked --release -p vulkanterm --test tabs -- --ignored`. O [teste em Rust](../crates/vt-app/tests/tabs.rs) confere em um Sway privado que uma guia nova abre na pasta pessoal e uma divisão abre na pasta atual.

## Redimensionamento durante a saída

O cenário `resize_during_output` usa o Weston em modo desktop. O aplicativo começa com 464 × 326 pixels lógicos e uma grade de 48 colunas e 14 linhas. O teste seleciona a primeira linha do histórico e mantém o mesmo processo em primeiro plano enquanto o Weston alterna dez vezes entre os estados de janela normal e maximizada.

A saída contém 10 mil linhas numeradas com um caractere de largura dupla, em dez lotes. A última linha de cada lote fica incompleta até o aplicativo apresentar o novo tamanho. O teste compara `stty size` com a grade após cada transição e exige o tamanho original a cada restauração. No fim, verifica todas as linhas lógicas em ordem, o texto selecionado, a posição de leitura e o cursor. Os registros ficam em `target/tmp/vulkanterm-resize/`.

Para repetir só esse cenário, execute `cargo test --release -p vulkanterm --features e2e --test e2e -- resize_during_output --ignored --nocapture`. A suíte Rust também varia a largura da grade de 18 a 64 colunas e de volta a 18 durante a recepção de UTF-8 fragmentado. O arrasto manual das bordas no Hyprland permanece fora do teste.

## Controle do cursor com vttest

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- vttest_reports_and_cursor --ignored --nocapture`. O teste abre o VulkanTerm no Weston e conduz os menus 1, 6.3 e 6.4 do `vttest`. As grades enviadas para renderização ficam em `target/tmp/vulkanterm-vttest/frames.log`.

Com a margem superior na linha 4 e a origem relativa ativa, a consulta de posição agora retorna linha 5 para o cursor na linha física 8. O teste também verifica o estado do terminal, os atributos primários, as bordas de asteriscos e sinais de mais, o quadro de letras E, a quebra automática e o posicionamento com zeros à esquerda. As duas passagens usam 80 colunas e 24 linhas. A alternância para 132 colunas fica fora deste cenário.

## Saída sincronizada

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- synchronized_output --ignored --nocapture`. O cenário usa o Weston com animações desativadas. Um programa na PTY muda texto e fundo entre `CSI ? 2026 h` e `CSI ? 2026 l`. A cada quadro enviado ao Vulkan, o teste compara a grade e a cor usadas para apresentação com o estado anterior. Durante o bloco, o programa consulta o modo e a posição do cursor. As respostas devem refletir o estado novo. Ao fechar o bloco, a grade apresenta o texto final.

Na segunda passagem, o programa deixa o bloco aberto e espera. O terminal deve apresentar o conteúdo após o prazo de 150 ms sem depender de novos bytes. A consulta seguinte deve indicar que o modo foi desativado. O tempo registrado inclui a leitura da PTY, o agendamento e a apresentação. Os registros ficam em `target/tmp/vulkanterm-sync/frames.log`.

Os testes unitários cobrem sequências fragmentadas, repetição de DECSET sem prorrogar o prazo, tela alternativa, histórico rolado e resets RIS e DECSTR.

## Cores OSC

O cenário `wayland_vulkan` usa três painéis no Weston. Um script no painel inferior direito muda a cor ANSI 1, o texto, o fundo e o cursor por OSC 4, 10, 11 e 12. O teste lê as respostas da PTY com GNU `timeout --foreground` e `dd`, confere os bytes e compara as capturas `osc.png` e `osc-reset.png` antes e depois de OSC 104, 110, 111 e 112. Os dois painéis vizinhos devem manter o fundo original.

Os [testes do parser](../crates/vt-shell/src/colors.rs) cobrem consultas fragmentadas, terminadores BEL e ST, formatos `#RRGGBB` e `rgb:`, entradas inválidas, restauração seletiva e mudança do tema de base. Como na referência, os índices 16 a 255 são somente para consulta. OSC 12 afeta o cursor da grade. A entrada fixa mantém seu próprio cursor.

## SSH e terminfo

Execute `cargo test --locked --release -p vulkanterm --features e2e --test e2e -- ssh_terminfo --ignored --nocapture` como usuário comum. O teste requer OpenSSH, ncurses, Bubblewrap e suporte a namespaces de usuário sem privilégios.

O [cenário](../crates/vt-app/tests/e2e.rs) inicia o VulkanTerm no Weston. O [script](../crates/vt-app/tests/e2e/ssh.sh) gera chaves temporárias de cliente e servidor, fixa a chave do servidor em um arquivo próprio e liga o cliente ao `sshd -i` por um canal local, sem porta de escuta. A sessão usa a conta local e um comando fixo de teste. O cliente dispensa o agente e a configuração SSH pessoal.

1. A primeira conexão recebe `TERM=xterm-256color` e verifica `tput colors` igual a 256. Na tela alternativa, o teste confere a cor de índice 196 e compara os bytes da seta para cima com `tput kcuu1`.
2. Antes e depois de maximizar a janela, o tamanho informado por `stty size` na PTY remota deve coincidir com a grade do VulkanTerm.
3. O Bubblewrap oculta as bases de terminfo do sistema apenas para o processo `tput`. Com uma base que contém somente `xterm`, o teste exige o código 3 para o terminal desconhecido. Uma segunda conexão com `TERM=xterm` deve reconhecer oito cores.
4. Ao sair, o teste verifica o conteúdo da tela principal e a desativação do modo de cursor de aplicação. Os registros ficam em `target/tmp/vulkanterm-ssh/`. A mensagem de terminal desconhecido em `remote.log` é esperada.

## Aplicativos em tela alternativa

Com `VT_TEST_TUIS=1`, a suíte também exige `less`, `vim`, `tmux` e terminfo para `xterm-256color`. O teste usa arquivos temporários e um socket exclusivo para o tmux.

- No less, verifica a primeira linha após rolar três linhas para baixo e voltar com a roda.
- No Vim, entra em modo de inserção, move o cursor com a seta esquerda, insere um caractere, salva e confere o arquivo.
- No tmux, passa texto por uma sessão temporária e compara o arquivo recebido.
- Após cada saída, confere se o conteúdo anterior da tela principal continua visível. No final, a roda deve voltar a percorrer o histórico local por três linhas e retornar ao fim.

## O que o teste verifica

1. O teste inicia `/bin/sh` com diretório pessoal temporário. Eventos sintéticos passam pelo codificador de teclas e pelo PTY para executar `printf` e `stty size`. O teste não cobre o recebimento de eventos de um teclado físico no Wayland. O último escape ativa o modo de setas de aplicativo e sinaliza que a saída inicial está completa.
2. O aplicativo precisa responder aos callbacks do Wayland. Após dez intervalos de aquecimento, o teste mede 120 intervalos de redesenho da mesma amostra.
3. Depois de 300 ms para estabilização, o processo deve continuar vivo sem enviar quadros por três segundos.
4. A primeira captura deve ter a resolução e o fundo configurados, além de pixels verdes nas cinco linhas previstas. Essa checagem detecta uma janela vazia e falhas de cor ou posição. O teste também procura o fundo vermelho definido via ANSI e a barra do cursor. Ele não confere cada caractere.
5. O teste simula um arrasto sobre `vulkanterm` e verifica o destaque azul em uma segunda captura. O teste aciona Copy e Paste pelo menu do botão direito. A cópia usa o número de série do foco de teclado no Weston. O teste aguarda a oferta de texto do compositor isolado, cola pela área de transferência Wayland e confere o eco no PTY. A área de transferência do desktop permanece intacta.
6. O teste limpa a linha com Ctrl+U, envia `seq 10000` e espera o callback de um quadro cuja grade contém a linha final. Eventos de roda simulados devem mover o histórico três linhas e retornar à posição inicial. O teste preserva o shell para as etapas seguintes.
7. Dois salvamentos atômicos exercitam a rejeição de 50.001 linhas e a aceitação de 50.000. O teste arrasta a seleção para trás por 46 linhas numeradas, confere o conteúdo com as duas pontas fora da tela e novamente ao voltar ao fim. Reduz a largura do PTY pela metade, restaura a largura inicial, confere o texto em cada etapa e solicita a cópia. Ctrl+Shift+J revela a seleção fora da tela e Ctrl+Shift+A inclui o início e o fim da sequência sem mudar a posição. Depois volta mais de 9.900 linhas, retorna ao fim, busca 5432 no histórico, clica em Aa e Esc e aciona **Scroll to bottom** por clique na paleta filtrada.
8. O cenário abre uma segunda aba pelo botão +, confere o sublinhado âmbar, divide em dois eixos, arrasta um separador, equaliza e cancela o fechamento. `stty size` precisa indicar 10 × 42, 22 × 42 e 22 × 85 conforme os painéis terminam. O teste volta à aba inicial e verifica a saída anterior.
9. O PTY recebe uma demonstração ANSI via `printf`. O teste verifica fundo, controles e divisor do rodapé. Além do modo negociado com o Weston, simula as duas disposições do cabeçalho e verifica por pixels o tamanho da engrenagem e a posição do botão de fechar. As capturas mostram apenas a superfície do aplicativo. O teste verifica o destaque de Split Right no menu de contexto e o fechamento por Esc. Ao final, usa as setas e Enter para limpar o histórico. O teste restaura o modo negociado, abre a paleta pelo botão de reticências e verifica a faixa da ação selecionada. A paleta abre a prévia de temas. O teste confere os pixels do tema claro, salva a escolha, lê o arquivo e verifica se o limite de histórico foi preservado. Verifica o destino OSC 8 ao mover o ponteiro com Ctrl sem abrir aplicativos externos. Depois força 50.050 linhas, verifica o limite real de 50.000, desativa o histórico e repete a carga.
10. Com `VT_TEST_SHELLS=1`, o teste cria uma aba por shell (Bash, Zsh, Fish e Nushell), espera o diretório anunciado por OSC 7, envia um comando e espera a conclusão por OSC 133. No Bash, entra e sai de um repositório Git temporário, verificando a branch, um arquivo novo e a remoção dos indicadores. É necessário ter Git no PATH. Sem a variável, só essa etapa é omitida.
11. No Bash integrado, a entrada fixa recebe texto pelo PTY. Durante a digitação e o Backspace, o teste exige que a posição desenhada do cursor coincida com a célula indicada pelo PTY em cada quadro. No Ctrl+W, exige a desaceleração e o alinhamento final. O teste verifica a linha superior da entrada, captura o Backspace durante a animação e confere a região apagada e a posição final do cursor após Ctrl+W. Depois percorre o histórico e verifica a linha da entrada fixa. A suíte também cria três painéis Bash, executa uma saída de texto, uma falha e um comando de 1,1 s e confere os seis divisores da entrada e do rodapé.
12. A engrenagem abre as preferências. O teste navega até **Motion** e desliga o efeito de exclusão. A asserção lê o TOML temporário após a gravação.
13. O teste habilita o cursor animado por 100 ms e aguarda a estabilização dos callbacks. Com `close_on_exit = false`, o processo precisa permanecer aberto após `exit`. O atalho de fechamento com confirmação encerra o processo.

Os eventos de arrasto e rolagem entram diretamente no manipulador do aplicativo. Os atalhos físicos, o dispositivo de entrada e a interoperabilidade com outros aplicativos precisam de validação separada.

## Como interpretar o relatório

O diretório `target/tmp/vulkanterm-e2e/` contém `metrics.json`, `dock.png`, `panes.png`, `shatter.png`, `word.png`, `scrolled.png`, `preferences.png`, `default.png`, `context.png`, `server.png`, `client.png`, `palette.png`, `preview.png`, `selection.png`, `search.png`, `tabs.png`, `split.png`, `theme.png`, `app.log`, `weston.log` e `frames.log`. Cada execução reutiliza os mesmos nomes. Guarde os arquivos antes de repetir e evite execuções simultâneas no mesmo diretório de build.

| Campo | Interpretação |
|---|---|
| `first_callback_observed_ms` | Tempo desde o lançamento do aplicativo até o teste observar o primeiro callback. A leitura do log ocorre a cada 3 ms e inclui atrasos de escalonamento. |
| `callback_ms_p50`, `callback_ms_p95` | Mediana e percentil 95 dos intervalos entre callbacks. Dependem do ritmo do compositor e não medem a latência física do monitor ou o FPS máximo. |
| `cpu_percent_one_core` | Variação do tempo de CPU do processo em relação ao tempo real. Um núcleo ocupado equivale a 100%. Um zero pode indicar consumo abaixo da resolução dos contadores. |
| `rss_kib`, `peak_rss_kib` | Memória residente ao final da amostra e pico acumulado desde o início do processo, em KiB. |
| `drm_render_ms` | Tempo acumulado no motor de renderização durante o intervalo, atribuído aos clientes DRM do aplicativo. |
| `drm_resident_kib` | Memória residente reportada pelo driver. Pode incluir buffers compartilhados e memória do sistema. Evite somá-la ao RSS. |
| `scroll_10000_ms` | Tempo do envio de `seq 10000` ao callback do quadro com a última linha, incluindo shell, PTY e agendamento. |
| `rss_after_scroll_kib` | Memória residente do VulkanTerm após a rolagem. |
| `rss_history_50000_kib`, `rss_after_disable_kib` | RSS após encher 50 mil linhas e após desativar o histórico. O processo é o mesmo e o alocador pode reter memória. |
| `directory_ms` | Do pedido de nova aba até observar o primeiro diretório informado pelo shell. Inclui inicialização do processo e leitura do log. |
| `command_to_submission_ms` | Do comando sintético até a observação de sua saída no log de envio do quadro. Inclui interpretação pelo shell e leitura do log. |
| `idle_submissions` | Quantidade de novos envios durante o repouso. O teste exige zero. |

Os [contadores DRM do Linux](https://docs.kernel.org/gpu/drm-usage-stats.html) variam por driver. Campos indisponíveis aparecem como `null`. Os contadores de CPU, memória e GPU cobrem apenas o processo do VulkanTerm. Para comparar mudanças, repita o teste em modo release na mesma máquina e examine a mediana de várias execuções. A medição de redesenhos usa a grade já preenchida. A rolagem acontece em uma etapa separada.

## Registro de 25/12/2026

Execuções em release com Weston a 800 × 480, 60 Hz, escala inteira e Intel Graphics (ARL). A coluna de rolagem representa uma amostra por etapa. Houve alterações de carga e de instrumentação entre elas, portanto os valores não isolam o efeito de cada mudança.

| Versão testada | Verificação adicionada | 10 mil linhas | Envios em repouso |
|---|---|---:|---:|
| P0 | Histórico profundo e substituição atômica do TOML | 33,6 ms | 0 |
| P1 | Busca no histórico e retorno ao fim pela paleta | 33,4 ms | 0 |
| P2 | Segunda aba, árvore mista, cancelamento e dimensões dos PTYs | 42,6 ms | 0 |
| P3 | Prévia, persistência e captura de tema claro | 39,6 ms | 0 |
| Integrada | Quatro shells, Git, link, separador, limites de memória, animação e retenção após saída | 48,8 ms | 0 |

A rodada integrada passou em 7,57 s. O intervalo p95 entre callbacks foi 17,025 ms. O RSS foi 58,5 MiB em repouso, 82,3 MiB após 10 mil linhas, 181,7 MiB com 50 mil linhas e 86,0 MiB depois de desativar o histórico. O contador de CPU do aplicativo mediu 2% de um núcleo na sequência de redesenhos e não registrou uso nos três segundos de repouso. O driver registrou 15,25 ms de atividade do motor de renderização em dois segundos de redesenhos e zero no repouso.

A suíte Rust passou em 28 testes, além do cenário gráfico. Formatação, Clippy com avisos tratados como erros e build sem a feature de teste passaram. Permanecem fora dessa evidência teclado físico, IME, leitor de tela, múltiplos monitores, comparação visual no macOS e abertura real de URLs. O [backlog](backlog.md) conserva os critérios em aberto.

## Comparação com os vídeos locais

Depois do E2E com `VT_TEST_SHELLS=1`, o teste opcional [reference.rs](../crates/vt-app/tests/reference.rs) lê dois vídeos de 25/12/2026 no diretório indicado por `VT_REFERENCE_DIR`. Requer FFmpeg no PATH. Os vídeos ficam fora do projeto.

```sh
VT_REFERENCE_DIR="$HOME/Downloads" cargo test --release -p vulkanterm --features e2e --test reference -- --ignored --nocapture
```

O teste usa as gravações de 14.28.16 e 14.38.46 nos instantes 3 e 27 s. Compara perfis verticais de luminância entre as gravações e as capturas de Weston. A tolerância é de 0,5 px lógico para cada altura em três regiões. O fator 2 da referência é uma hipótese de escala Retina. O segundo teste usa 2,1 s da gravação de 14.28.16 a partir de 02:08,60. O FFmpeg extrai em memória um recorte de 200 × 70 px a 60 quadros/s. O teste compara a queda de luminância da letra com a opacidade registrada em `frames.log` (tolerância de 80 ms). Para Ctrl+W, compara a fração restante do deslocamento do cursor em cada quadro renderizado com a posição interpolada no vídeo (tolerância de 10% da distância total). A trajetória de cada fragmento e a semelhança tipográfica ainda exigem revisão visual.
