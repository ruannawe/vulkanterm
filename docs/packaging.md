# Distribuição do VulkanTerm

## Instalação atual

Os [comandos de instalação](../README.md#install) usam um arquivo local. O [workflow Linux packages](../.github/workflows/packages.yml) compila uma vez para Linux x86-64 no Ubuntu 22.04 e usa esse binário nos dois pacotes. A revisão do pacote acompanha o número da execução. Os dois pacotes e o arquivo `SHA256SUMS` estão disponíveis na [release pública v0.1.1](https://github.com/ruannawe/vulkanterm/releases/tag/v0.1.1) sem login.

| Pacote | Validação automatizada | Remoção |
|---|---|---|
| `.deb` | O `dpkg-shlibdeps` calcula as dependências vinculadas. O APT instala o pacote no Ubuntu 22.04. Testar também em Debian 12 e 13 antes de anunciar suporte a essas versões. | `sudo apt remove vulkanterm` |
| `.pkg.tar.zst` | O `makepkg` monta o pacote em um contêiner Arch e o [pacman](https://man.archlinux.org/man/pacman.8.en) instala com `-U`. A receita local depende do binário compilado no workspace. | `sudo pacman -R vulkanterm` |

O CI executa `--version` e `--list-themes` após cada instalação, verifica os avisos das dependências e testa a remoção. Os [testes gráficos](e2e.md) usam Weston e Sway separadamente. Ainda falta abrir pelo menu e testar os drivers reais nas distribuições de destino.

Os pacotes instalam o executável, o lançador, o ícone e os avisos de licença. O driver Vulkan depende da GPU e deve estar disponível no sistema. Sem Wayland acessível ou quando a inicialização do Vulkan falha, o programa sai com código 1 e explica o problema em inglês na saída de erro. Pelo menu, tenta também usar `notify-send` se a sessão oferecer D-Bus. Para diagnosticar, execute `vulkanterm` em um terminal. As opções de consulta funcionam sem ambiente gráfico.

## Publicar uma nova versão

1. Atualizar a versão do workspace e o lockfile, preparar as notas em `docs/releases/vX.Y.Z.md` e enviar as alterações à branch `main`.
2. Esperar o workflow de pacotes passar nesse commit. Antes da próxima versão, testar também a atualização a partir da versão publicada. A passagem da v0.1.0 para a v0.1.1 foi validada em contêineres Ubuntu 22.04 e Arch.
3. Criar e enviar a tag `vX.Y.Z` nesse mesmo commit. O [workflow de publicação](../.github/workflows/release.yml) verifica a versão e os hashes e publica os pacotes já testados.
4. Conferir os downloads sem autenticação e atualizar os links no README e no [histórico](publications.md).

## Próximas entregas

Estimativas de trabalho para uma pessoa, sem incluir espera por revisão externa. Cada canal exige manutenção a cada lançamento.

| Ordem | Canal | Trabalho restante | Estimativa |
|---|---|---|---|
| 1 | [Arch AUR](https://wiki.archlinux.org/title/AUR) | Criar `vulkanterm-bin` com download fixo da release, checksum, `.SRCINFO` e teste em ambiente limpo. Atualizar a receita a cada versão. | 0,5–1 dia |
| 2 | [APT próprio](https://wiki.debian.org/DebianRepository/UseThirdParty) | Hospedar índices por distribuição, assinar metadados, distribuir chave com `Signed-By`, definir rotação e testar atualizações. Após configurar a fonte, usar `sudo apt install vulkanterm`. | 2–4 dias |
| 3 | [Fedora COPR](https://docs.copr.fedorainfracloud.org/user_documentation.html) | Preparar SPEC e fontes Rust para build sem rede, gerar RPM e testar com DNF. Após habilitar o projeto, usar `sudo dnf install vulkanterm`. | 1–3 dias |
| 4 | [Nix / NixOS](https://nixos.org/manual/nixpkgs/stable/#rust) | Empacotar com `buildRustPackage`, fixar dependências, disponibilizar o loader Vulkan em execução e testar fora do shell de desenvolvimento. | 1–2 dias |

O AUR distribui receitas. Para oferecer `sudo pacman -S vulkanterm` é preciso entrar nos repositórios oficiais ou manter um [repositório binário](https://wiki.archlinux.org/title/Pacman/Tips_and_tricks#Custom_local_repository) com banco de pacotes, assinaturas e configuração no cliente. Estimativa adicional de 1–2 dias para o repositório próprio. Priorizar o AUR enquanto houver poucos lançamentos.

Adiar Flatpak até validar o acesso ao [shell do sistema](https://docs.flatpak.org/en/latest/flatpak-command-reference.html#flatpak-spawn), PTY, diretório de trabalho, SSH e integração de comandos fora do sandbox. Isso afeta o comportamento central do terminal.
