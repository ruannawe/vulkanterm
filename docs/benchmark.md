# Comparação com o kitty

Medição de 27/12/2026 com VulkanTerm 0.1.4 e kitty 0.47.0. Os valores são medianas, com o mínimo e o máximo entre parênteses.

| Medida | VulkanTerm | kitty | Leitura |
|---|---|---|---|
| Abrir até o texto aparecer | 102 ms (85–118) | 210 ms (195–277) | VulkanTerm mais rápido |
| Programa escreve até o terminal enviar o quadro | 2,2 ms (1,5–22) | 4,2 ms (3,7–19) | VulkanTerm mais rápido |
| Memória ao abrir | 23 MB | 56 MB | VulkanTerm menor |
| Memória com 10.000 linhas de histórico | 67 MB | 99 MB | VulkanTerm menor |
| CPU em repouso | 0,0% | 0,2% | Desprezível nos dois |
| CPU com animação em tela cheia | 18% (18–19) | 23% (23–23) | Pequena vantagem do VulkanTerm |

## Velocidade de processamento

Resultados do `kitten __benchmark__`, a ferramenta do próprio kitty, em MB/s. Valores maiores são melhores.

| Conteúdo | VulkanTerm | kitty | VulkanTerm, com desenho | kitty, com desenho |
|---|---|---|---|---|
| ASCII | 125 (117–135) | 95 (73–104) | 74 (73–79) | 49 (45–50) |
| Unicode | 222 (211–223) | 91 (80–106) | 123 (119–129) | 54 (51–67) |
| Códigos CSI | 162 (147–166) | 50 (46–57) | 160 (117–165) | 46 (46–68) |
| Códigos de escape longos | 313 (285–314) | 272 (264–289) | 312 (308–323) | 301 (290–305) |

Em códigos longos sem desenho os intervalos se sobrepõem, então a diferença não é conclusiva. As colunas com desenho também usam o histórico (`--render --with-scrollback`).

## O que mudou na 0.1.4

A 0.1.3 foi medida logo depois, no mesmo computador.

| Conteúdo, sem desenho | 0.1.3 | 0.1.4 | Diferença |
|---|---|---|---|
| ASCII | 87 | 125 | +44% |
| Unicode | 131 | 222 | +70% |
| Códigos CSI | 134 | 162 | +21% |
| Códigos de escape longos | 328 (319–332) | 313 (285–314) | Código não alterado |

O perfil mostrou que quase todo o tempo ia para gravar cada caractere na grade. A leitura da PTY e a GPU não limitavam. O caso comum agora localiza a linha uma única vez, dispensa a lista de links quando ela está vazia e reaproveita a linha que sai do histórico.

Nos códigos CSI e nos longos, boa parte do tempo restante está na biblioteca [vte](https://crates.io/crates/vte), que separa os bytes em comandos. Medida sozinha com os mesmos dados, ela chega a cerca de 300 MB/s em cada um. Ir muito além exigiria trocar ou alterar essa biblioteca.

O código novo e o anterior receberam os mesmos fluxos aleatórios, com redimensionamentos. Em 3,4 milhões de comparações, texto, cores, links, cursor e histórico ficaram idênticos. A busca também revelou duas quedas antigas ao redimensionar, corrigidas nos dois lados antes da comparação final.

## Ambiente

- Intel Core Ultra 7 255U com GPU integrada, na tomada, Linux 7.1.3 e Mesa 26.1.4.
- Weston 15.0.1 sem monitor, com saída virtual de 60 Hz.
- As duas janelas com 138 × 41 células, fonte `monospace` de 14 px e histórico de 10.000 linhas. O restante segue o padrão de cada terminal.
- Terminais alternados a cada repetição. Abertura com 10 repetições, latência com 120 escritas por terminal e as demais medidas com 3.
- As rodadas anteriores, com a 0.1.3, chegaram às mesmas conclusões.

## Limites

- A latência termina quando o terminal entrega o quadro ao compositor. Não inclui o teclado, o compositor nem o monitor.
- O kitty espera alguns milissegundos por padrão para agrupar a saída (`input_delay` e `repaint_delay`). Ele pode responder antes com outra configuração, que não foi testada.
- A memória é o PSS do processo e não inclui a memória da GPU. A CPU também não inclui o trabalho da GPU nem o do compositor.
- O teste de imagens ficou de fora porque o VulkanTerm não implementa o protocolo gráfico do kitty.
- Vale para uma máquina. Outras GPUs, drivers e compositores podem mudar o resultado.

## Repetir

```sh
nix-shell --run 'scripts/bench.sh "$(command -v vulkanterm)" "$(command -v kitty)"'
```

A execução completa leva cerca de 3 minutos. Para rodar só uma parte, use por exemplo `SECTIONS="startup latency"`. As seções não rodam em paralelo porque disputariam o processador. O [script](../scripts/bench.sh) usa diretórios temporários e não altera a configuração dos terminais.
