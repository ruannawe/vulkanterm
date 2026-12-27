# Comparação com o kitty

Medição de 27/12/2026 com VulkanTerm 0.1.3 e kitty 0.47.0. Os valores são medianas, com o mínimo e o máximo entre parênteses.

| Medida | VulkanTerm | kitty | Leitura |
|---|---|---|---|
| Abrir até o texto aparecer | 112 ms (87–126) | 212 ms (175–278) | VulkanTerm mais rápido |
| Programa escreve até o terminal enviar o quadro | 2,1 ms (1,4–21) | 4,1 ms (3,6–21) | VulkanTerm mais rápido |
| Memória ao abrir | 23 MB | 56 MB | VulkanTerm menor |
| Memória com 10.000 linhas de histórico | 67 MB | 100 MB | VulkanTerm menor |
| CPU em repouso | 0,0% | 0,2% (0,0–0,2) | Desprezível nos dois |
| CPU com animação em tela cheia | 21% (21–21) | 25% (25–25) | Pequena vantagem do VulkanTerm |

## Velocidade de processamento

Resultados do `kitten __benchmark__`, a ferramenta do próprio kitty, em MB/s. Valores maiores são melhores.

| Conteúdo | VulkanTerm | kitty | VulkanTerm, com desenho | kitty, com desenho |
|---|---|---|---|---|
| ASCII | 83 (82–87) | 82 (79–93) | 51 (51–53) | 42 (39–43) |
| Unicode | 138 (135–145) | 83 (76–89) | 83 (78–83) | 52 (47–59) |
| Códigos CSI | 145 (142–146) | 47 (37–52) | 119 (108–132) | 46 (41–52) |
| Códigos de escape longos | 308 (288–322) | 244 (233–286) | 300 (233–301) | 284 (282–310) |

Há empate em ASCII sem desenho e em códigos longos com desenho, porque os intervalos se sobrepõem. As colunas com desenho também usam o histórico (`--render --with-scrollback`).

## Ambiente

- Intel Core Ultra 7 255U com GPU integrada, na tomada, Linux 7.1.3 e Mesa 26.1.4.
- Weston 15.0.1 sem monitor, com saída virtual de 60 Hz.
- As duas janelas com 138 × 41 células, fonte `monospace` de 14 px e histórico de 10.000 linhas. O restante segue o padrão de cada terminal.
- Terminais alternados a cada repetição. Abertura com 10 repetições, latência com 120 escritas por terminal e as demais medidas com 3.
- Uma rodada anterior, com o mesmo código, chegou às mesmas conclusões. A latência foi medida somente nesta rodada.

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
