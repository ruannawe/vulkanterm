# Decisão de Backend Vulkan (`vt-gpu`): `ash` vs `vulkano`

## Decisão Atual

O crate `vt-gpu` utiliza **`ash`** (bindings diretos e finos para a API C do Vulkan), mantendo todo o código `unsafe` encapsulado atrás de uma API segura exposta aos demais crates (`vt-app`, `vt-atlas`, `vt-ui`).

## Por que `ash` foi escolhido agora

1. **Controle total sobre Wayland e Swapchain:** integração direta com `VK_KHR_wayland_surface`, `VK_COMPOSITE_ALPHA_PRE_MULTIPLIED_BIT_KHR` (transparência em Hyprland/Sway) e recriação explícita da swapchain em *fractional scaling*.
2. **Alinhado ao modelo *Zero Idle Frames*:** controle direto de sincronização, `present_mode` e submissão sob demanda sem camada de validação em runtime a cada frame.
3. **Pipeline 2D enxuto:** o terminal exige um grafo de render fixo e pequeno (glyph atlas, buffers instanciados e no máximo 2 *render passes*), reduzindo o custo real do boilerplate inicial.
4. **Build rápido e binário pequeno:** poucas dependências e sem proc-macros pesadas.
5. **Estabilidade de API:** segue diretamente a especificação do Vulkan, com menos *breaking changes* entre versões.

## Alternativa considerada: `vulkano`

[`vulkano`](https://github.com/vulkano-rs/vulkano) é um wrapper seguro e idiomático em Rust sobre Vulkan e permanece uma segunda opção viável caso a arquitetura do `vt-gpu` precise evoluir no futuro.

### Prós de uma eventual troca para `vulkano`

- **Segurança em tempo de compilação e execução:** valida lifetimes, layouts de imagem, sincronização e acesso a buffers automaticamente.
- **Redução drástica de `unsafe`:** praticamente elimina código `unsafe` manual dentro do `vt-gpu`.
- **Menos boilerplate para pipelines complexos:** caso o terminal passe a ter múltiplos *render passes* dinâmicos, efeitos de pós-processamento complexos ou um *render graph* extensível.

### Contras de uma eventual troca para `vulkano`

- **Custo de compilação e tamanho do binário:** grafo de dependências maior e proc-macros pesadas (como `vulkano-shaders`), aumentando o tempo de build e o tamanho do executável.
- **Menor previsibilidade em bordas de Wayland/performance:** ajustes finos em swapchain, transparência alfa no compositor e apresentação sob demanda podem exigir contornar abstrações da crate.
- **Overhead de validação em runtime:** pequeno custo de CPU em cada submissão de command buffer para garantir segurança.
- **Manutenção de versões:** histórico mais frequente de *breaking changes* entre releases.

## Estratégia para manter a troca barata

Para que uma migração futura de `ash` para `vulkano` (ou outro backend) não impacte o resto do projeto:

- Toda dependência de `ash` fica restrita exclusivamente ao crate `crates/vt-gpu`.
- `vt-app` passa apenas os ponteiros brutos Wayland (`wl_display` e `wl_surface`) e dimensões físicas/escala para inicializar ou redimensionar o renderer.
- `vt-atlas`, `vt-shell` e `vt-ui` comunicam-se com `vt-gpu` apenas por tipos agnósticos de GPU (retângulos, instâncias de glifos, cores RGBA e estado de cursor).
