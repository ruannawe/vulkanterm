# Referência visual do Metalterm em 25/12/2026

Três gravações locais de 3024 × 1964 px, H.264, com média de 57 a 58 quadros por segundo. Os tempos abaixo são relativos ao início de cada vídeo. Os arquivos originais ficam fora do repositório. As medidas descrevem esta sessão, sem pressupor que sejam padrões universais.

| Arquivo pelo horário | Trecho | O que comparar |
|---|---|---|
| 14.28.16 | 00:03 e 00:30 | Grade vazia, histórico alinhado à base, resultado de sucesso e falha |
| 14.28.16 | 01:52–01:54 | Exclusões rápidas com partículas sobrepostas |
| 14.28.16 | 02:08,60–02:13,50 | Exclusão isolada e três remoções de palavras |
| 14.28.16 | 04:13–04:37 | Rolagem e transição entre saída e histórico |
| 14.36.40 | 00:09, 00:21 e 00:25 | Aparência, cursor e movimento |
| 14.38.46 | 00:05–00:17 e 00:27 | Divisões, troca de foco e quatro painéis |

## V0 e V2 · Estrutura da janela e de cada painel

A 00:03 do primeiro vídeo, o topo da janela começa perto de y=66. O corpo começa em y=157. A faixa de abas ocupa cerca de 90 px físicos. A linha de entrada começa em y=1800 e o rodapé em y=1897. A área útil do histórico termina antes da entrada. Os comandos recentes ficam encostados nela quando há pouca saída. O espaço vazio fica acima. O rodapé mostra caminho e, quando disponível, Git.

A 00:27 do terceiro vídeo, a divisória vertical ocupa x=1511–1512 e a horizontal y=1014–1015. No painel superior a entrada começa em y=850 e o rodapé em y=947. Cada painel possui ambas as faixas. O painel sem foco reduz o contraste do conteúdo. A linha de entrada e a de status são finas, com cerca de um pixel físico cada. A divisória entre painéis ocupa dois. Para Wayland, testar primeiro 1 px lógico entre painéis e 0,5 px lógico nas faixas, com cobertura de pixel em escala fracionária. A conversão presume fator 2 na referência.

A configuração gravada deixa Command gutter e Block depth desligados. A 00:30, a marca de sucesso é verde e a de erro é vermelha. O comando de dois segundos tem duração à direita. Não há moldura fechada em volta de cada comando nesse trecho. A separação mais visível é entre histórico, entrada, rodapé e painéis vizinhos.

## V1 · Exclusão e movimento

- A 02:08,73, a letra final começa a se desfazer. O cursor volta uma célula, a cópia da letra perde opacidade e pequenos fragmentos se espalham. Por volta de 02:09,31 o recorte já voltou ao fundo e ao cursor. Usar aproximadamente 0,55 s como janela de visibilidade nesta captura.
- A 02:10,33, o trecho final desaparece de uma vez. O cursor percorre a distância restante com desaceleração em cerca de 0,18 s. No recorte de x=320 a 559 e y=1784 a 1899, a borda do cursor passa por x=496, 436, 415, 410 e 408. As duas remoções seguintes, perto de 02:11,5 e 02:13, também não mostram uma nuvem de fragmentos.
- As teclas não aparecem no vídeo. A associação com Backspace e Ctrl+W vem do roteiro. O limite de oito caracteres no [código do editor](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-gpu/src/renderer/frame.rs#L451-L468) é uma condição para registrar exclusões. Não garante partículas em toda remoção curta. Manter os dois casos separados no E2E. Testar também histórico, substituição e saída de programas para evitar disparos indevidos.

## V3 a V5 · Configurações e validação

O vídeo das preferências mostra texto 14 pt, altura de linha 1,20, escala de interface 1,0, opacidade 100%, blur desligado e barras transparentes. A duração aparece a partir de um limiar configurado de 1 s. Cursor em barra com piscar ativo. Movimento com Buffer lift smooth, Keypress rise, Status bar on, Erase shatter, Cursor motion ease, Smooth scrolling ativo, Speed 240 ms e Reduce motion system. Os 240 ms controlam a velocidade geral. A duração visível das partículas deve ser medida separadamente.

Validar no Weston com entradas reais do PTY. Comparar geometria por painel, posição final do cursor, extensão e duração dos fragmentos por tempo de apresentação. Conferir repouso sem novos envios após cessar o movimento, com piscar desligado. Verificar também zoom, mudança de foco, seleção e aplicações de tela cheia.

## Estado no VulkanTerm

O [E2E](e2e.md#comparação-com-os-vídeos-locais) de 800 × 480 cobre a geometria dos painéis, o Bash integrado e os pixels afetados por Backspace e Ctrl+W. Na entrada fixa, a [letra apagada](visual/shatter.png) sobe enquanto perde opacidade entre 14 fragmentos. Há um limite de 68 exclusões simultâneas. O efeito usa o texto que já estava visível na célula e espera o eco do PTY. Uma nova digitação cancela a cópia da letra.

O cursor acompanha a célula do PTY ao digitar, colar e apagar individualmente. Ao usar Ctrl+W na entrada fixa, o texto some de uma vez e o cursor desacelera até a [posição final](visual/word.png). O movimento usa o relógio monotônico e os callbacks do compositor. A duração padrão de 240 ms limita essa transição a 180 ms. Reduzir o movimento elimina ambos os efeitos.

No rodapé, o diretório atual tem mais contraste que o caminho anterior. O diretório pessoal aparece como `~`. Quando falta espaço, o corte à esquerda preserva o final do nome e considera caracteres de largura dupla.

### Comparação de movimento em 27/12/2026

A gravação cruzou o limiar de visibilidade da letra em 550 ms. Na primeira execução em Weston, a opacidade calculada pelo renderizador cruzou o limiar equivalente em 562 ms. As nove amostras do cursor ficaram dentro da tolerância de 10% da largura da palavra. Os testes comparam essas medidas e as alturas das faixas. A trajetória de cada partícula, a tipografia e a escala fracionária ainda exigem revisão visual. Falta o piscar do cursor. O caminho e os indicadores do rodapé já têm transições.

O [painel Motion](visual/preferences.png) inclui os oito controles da referência. O efeito Rise começa transparente, 5/24 de linha abaixo da posição final. O shader calcula o deslocamento e a opacidade a cada quadro. Os demais modos também precisam de comparação quadro a quadro com gravações específicas, especialmente a dispersão, a cor e o desfoque ao apagar.

### Resultado em 25/12/2026

A [comparação automática](e2e.md#comparação-com-os-vídeos-locais) mediu as mesmas alturas na janela inteira e nos painéis superior e inferior da direita. Valores em pixels lógicos, com escala 2 presumida na gravação.

| Região | Metalterm | VulkanTerm |
|---|---:|---:|
| Entrada | 48,5 | 48 |
| Rodapé | 33,5 | 34 |
| Total | 82 | 82 |

A [captura dos três painéis](visual/panes.png) mostra o resultado dos comandos `echo VulkanTerm`, `false` e `sleep 1.1`. O E2E em Weston com Intel Graphics (ARL) registrou 60.440 KiB de RSS, zero envios e zero tempo de renderização DRM nos três segundos de repouso. Essa amostra foi feita na janela inicial com a grade estática.
