# Distribuição do VulkanTerm

## Instalação atual

Os [comandos de instalação](../README.md#install) usam um arquivo local. O [workflow Linux packages](../.github/workflows/packages.yml) compila uma vez para Linux x86-64 no Ubuntu 22.04 e usa esse binário em todos os pacotes. A revisão do pacote acompanha o número da execução. Os pacotes e o arquivo `SHA256SUMS` estão disponíveis na [release pública v0.1.10](https://github.com/ruannawe/vulkanterm/releases/tag/v0.1.10) sem login.

| Pacote | Validação automatizada | Remoção |
|---|---|---|
| `.deb` | O `dpkg-shlibdeps` calcula as dependências vinculadas. Testado em Ubuntu 22.04, 24.04 e 26.04 e em Debian 12 e 13. | `sudo apt remove vulkanterm` |
| `.pkg.tar.zst` | O `makepkg` monta o pacote em um contêiner Arch e o [pacman](https://man.archlinux.org/man/pacman.8.en) instala com `-U`. A receita local depende do binário compilado no workspace. | `sudo pacman -R vulkanterm` |
| `.rpm` | O [`rpm.sh`](../packaging/rpm.sh) gera um único pacote, sem assinatura. Testado em Fedora 43 e 44, openSUSE Leap 16 e Tumbleweed. | `sudo dnf remove vulkanterm` ou `sudo zypper remove vulkanterm` |
| `.tar.gz` | Para outras distribuições com glibc 2.35 ou mais recente. Testado no Void Linux. Não instala dependências. | Apagar os arquivos `vulkanterm` em `/usr/local` |
| [`flake.nix`](../flake.nix) | Compila o código no NixOS. Testado localmente com Weston e uma GPU Intel. Ainda fora do CI. | Remover da configuração ou do perfil |

O [`test.sh`](../packaging/test.sh) instala, executa e remove os pacotes em contêineres, em paralelo. O CI executa `--version` e `--list-themes` após cada instalação, verifica os avisos das dependências e testa a remoção. Os [testes gráficos](e2e.md) usam Weston e Sway separadamente. Ainda falta abrir pelo menu e testar os drivers reais nas distribuições de destino.

Os pacotes instalam o executável, o lançador, o ícone e os avisos de licença. O driver Vulkan depende da GPU e deve estar disponível no sistema. Sem Wayland acessível ou quando a inicialização do Vulkan falha, o programa sai com código 1 e explica o problema em inglês na saída de erro. Pelo menu, tenta também enviar uma notificação se a sessão oferecer D-Bus. Para diagnosticar, execute `vulkanterm` em um terminal. As opções de consulta funcionam sem ambiente gráfico.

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
| 3 | [Fedora COPR](https://docs.copr.fedorainfracloud.org/user_documentation.html) | Preparar SPEC e fontes Rust para build sem rede, reaproveitar o SPEC atual e testar com DNF. Após habilitar o projeto, usar `sudo dnf install vulkanterm`. | 1–3 dias |
| 4 | [nixpkgs](https://nixos.org/manual/nixpkgs/stable/#rust) | Enviar a receita do `flake.nix` ao repositório oficial para instalar sem flakes. | 0,5–1 dia |

O AUR distribui receitas. Para oferecer `sudo pacman -S vulkanterm` é preciso entrar nos repositórios oficiais ou manter um [repositório binário](https://wiki.archlinux.org/title/Pacman/Tips_and_tricks#Custom_local_repository) com banco de pacotes, assinaturas e configuração no cliente. Estimativa adicional de 1–2 dias para o repositório próprio. Priorizar o AUR enquanto houver poucos lançamentos.

Adiar Flatpak até validar o acesso ao [shell do sistema](https://docs.flatpak.org/en/latest/flatpak-command-reference.html#flatpak-spawn), PTY, diretório de trabalho, SSH e integração de comandos fora do sandbox. Isso afeta o comportamento central do terminal.
