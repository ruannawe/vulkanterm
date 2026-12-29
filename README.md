# VulkanTerm

A native Wayland terminal for Linux, written in Rust and rendered with Vulkan.

![VulkanTerm on Wayland showing split panes, a search through the output of seq 100000, and a live theme preview](docs/visual/vulkanterm.gif)

## Install

VulkanTerm needs a **Wayland** desktop, a working Vulkan driver and a monospace font. X11 alone is unsupported.

Download the [latest release](https://github.com/ruannawe/vulkanterm/releases/latest) for Linux x86-64. Save the package for your distribution in an empty folder, open a terminal there and run the corresponding command.

| Distribution | Download v0.1.12 | Install |
|---|---|---|
| Ubuntu 22.04+, Debian 12+ | [.deb](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/vulkanterm_0.1.12-15_amd64.deb) | `sudo apt install ./vulkanterm_0.1.12-15_amd64.deb` |
| Fedora 43+ | [.rpm](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/vulkanterm-0.1.12-15.x86_64.rpm) | `sudo dnf install ./vulkanterm-0.1.12-15.x86_64.rpm` |
| openSUSE Leap 16, Tumbleweed | [.rpm](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/vulkanterm-0.1.12-15.x86_64.rpm) | `sudo zypper install --allow-unsigned-rpm ./vulkanterm-0.1.12-15.x86_64.rpm` |
| Arch Linux | [.pkg.tar.zst](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/vulkanterm-0.1.12-15-x86_64.pkg.tar.zst) | `sudo pacman -U ./vulkanterm-0.1.12-15-x86_64.pkg.tar.zst` |
| NixOS | None | `nix run github:ruannawe/vulkanterm` |
| Other (glibc 2.35+) | [.tar.gz](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/vulkanterm-0.1.12-15-linux-x86_64.tar.gz) | `sudo tar -xzf vulkanterm-0.1.12-15-linux-x86_64.tar.gz -C /usr/local --strip-components=1` |

NixOS needs [flakes enabled](https://wiki.nixos.org/wiki/Flakes). The `.tar.gz` needs the Wayland client library, libxkbcommon and the Vulkan loader from your distribution.

To verify the download before installing, save [SHA256SUMS](https://github.com/ruannawe/vulkanterm/releases/download/v0.1.12/SHA256SUMS) in the same folder and run `sha256sum --ignore-missing -c SHA256SUMS`.

Open **VulkanTerm** from the application menu or run `vulkanterm`. To update, install a newer build the same way. These packages do not add a software repository. See the [distribution plan](docs/packaging.md) for tested environments and planned update channels.

## Features

- **Terminal.** Run your shell with 10,000 lines of scrollback by default. Search with **Ctrl+Shift+F** or select text across wrapped lines.
- **Tabs and split panes.** Open a [tab](docs/visual/tabs.png) with **Ctrl+Shift+T**. [Split the current pane](docs/visual/panes.png) to the right with **Ctrl+Shift+D** or down with **Ctrl+Shift+E**. A new tab starts in your home folder and a split starts in the current one. Each pane has its own shell, scrollback, and status bar.
- **Command palette.** Press **Ctrl+Shift+P** to [find commands](docs/visual/palette.png), switch themes, or manage panes.
- **Themes.** Preview colors and materials with the arrow keys in the theme picker. Press **Enter** to save your choice.
- **Shell integration.** Bash, Zsh, and Fish support a docked prompt and navigation between commands. Nushell uses its native integration. Bash and Zsh also support [command suggestions](#command-suggestions).
- **Wayland input.** Compose text with an input method or dead keys. Use **Ctrl+click** to open HTTP and HTTPS links.

## Performance

VulkanTerm 0.1.4 compared with kitty 0.47.0, both tested on the same laptop:

| Component | Test machine |
|---|---|
| Processor | Intel Core Ultra 7 255U, 12 cores and 14 threads |
| Graphics | Intel Graphics (Arrow Lake-U), integrated in the processor |
| Graphics driver | Mesa 26.1.4 |
| Memory | 16 GB |
| System | NixOS 26.05, Linux 7.1.3 |

**Time, memory and CPU use: lower is better ↓**

| Measurement | VulkanTerm | kitty |
|---|---|---|
| Start until text appears | **102 ms** | 210 ms |
| Program output until the frame is submitted | **2.2 ms** | 4.2 ms |
| Memory after opening | **23 MB** | 56 MB |
| Memory with 10,000 lines of history | **67 MB** | 99 MB |
| CPU during a full-screen animation | **18%** | 23% |

**Processing speed: higher is better ↑**

| Content | VulkanTerm | kitty |
|---|---|---|
| Plain text | **125 MB/s** | 95 MB/s |
| Unicode text | **222 MB/s** | 91 MB/s |
| Colors and screen commands | **162 MB/s** | 50 MB/s |
| Long escape sequences | 313 MB/s | 272 MB/s |

Values are medians and bold marks the better result. Long escape sequences are a tie because the measured ranges overlap.

The speed results come from kitty's own `kitten __benchmark__` with drawing suppressed. The tests ran in a compositor without a display, so they leave out keyboard and monitor delay. Results vary with hardware, drivers and settings, and kitty has features that VulkanTerm lacks, such as inline images. See the [method, ranges and limits](docs/benchmark.md) or run `scripts/bench.sh` yourself.

## Settings

Click the gear or press **Ctrl+,**. Tab changes sections, ↑ and ↓ select an option, ← and → save changes, and Esc closes the panel.

Under [Motion](docs/visual/preferences.png), choose **Keypress** for typing, **Erase** for Backspace and **Cursor motion** for navigation. Click a preset or cycle with ← and →. **Speed** scales the animation durations. Set **Reduce motion** to **On** to disable animations. **System** checks the desktop preference at startup.

The settings panel and your editor share `~/.config/vulkanterm/settings.toml`. If you set `XDG_CONFIG_HOME`, the file lives at `$XDG_CONFIG_HOME/vulkanterm/settings.toml`. The file is optional.

VulkanTerm uses Metalterm's key names for shared options. Supported values and defaults can differ. The [settings comparison](docs/metalterm-config.md) lists the differences.

```toml
[typography]
family = "monospace"
font_size = 14.0

[shell]
scrollback = 10000
input_dock = true

[motion]
feed_lift = "smooth"

[scroll]
smooth = true

[appearance]
theme = "metalterm"
```

See the [full example](docs/settings.example.toml) and run `vulkanterm --list-themes` for available palettes. Saving reloads the file. If validation fails during a reload, the last valid configuration stays active. Initial dimensions apply to new windows and shell changes apply to new sessions. Reducing scrollback discards the oldest lines.

### Upgrading from config.toml

VulkanTerm reads `config.toml` until `settings.toml` exists. The first change saved through Settings or the theme picker creates `settings.toml` from your current file and leaves the original intact. If both files exist, edit only `settings.toml`.

Older keys still work. When both names are present, the new name takes precedence.

| Previous key | Current key |
|---|---|
| `font.family` | `typography.family` |
| `font.size` | `typography.font_size` |
| `motion.buffer_lift` | `motion.feed_lift` |
| `motion.smooth_scrolling` | `scroll.smooth` |

## Requirements

You'll need a Wayland session, a Vulkan driver, and a monospace font. To build from source, install Rust, Cargo, `pkg-config`, the Wayland and `libxkbcommon` development files, and `glslangValidator` from glslang.

## Build and run

```sh
git clone https://github.com/ruannawe/vulkanterm.git
cd vulkanterm
cargo run --locked --release -p vulkanterm
```

To install the release build for your user, run `sh packaging/install.sh` from the repository root after building. Make sure `~/.local/bin` is on your PATH.

The terminal starts `shell.command` if configured, otherwise `$SHELL` or `/bin/sh`. Use `--working-directory DIR` to choose a starting directory. Run `vulkanterm --help` for the other options.

## Test

```sh
cargo test --locked --release --workspace
```

The default suite runs without a Wayland compositor. With Nix, `nix-shell --run scripts/test.sh` runs every check, including the graphical tests, in parallel. See the [test guide](docs/e2e.md) for end-to-end tests with Weston and Sway.

## Shell integration

Bash, Zsh, and Fish have built-in session integrations. Nushell uses its native integration. With a compatible prompt, the input dock keeps a single line of input near the bottom of the pane. When Bash or Zsh asks for a continuation line (for example, after an unclosed quote), the command stays on the terminal grid. Selecting across lines preserves newlines and indentation and skips the secondary prompt. The dock returns after execution or Ctrl+C. Turn off **Shell → Input dock** to keep your usual prompt layout.

With Zsh, you can reload your prompt with `source ~/.zshrc`. VulkanTerm refreshes the input dock after the theme runs and checks which keys are still available for suggestions. The [reload test](docs/e2e.md#recarga-do-zsh) uses `zsh-syntax-highlighting`.

### Command suggestions

In Bash and Zsh, start typing a previous command in the input dock. The most recent matching command appears in dim text after the cursor. Press **→**, **End** or **Ctrl+E** to insert the suggested ending, or **Alt+→** to insert only its next word, then **Enter** to run it. **Tab** asks your shell for completions, as usual. Pressing Enter directly runs only what you typed. A `cd` command is suggested only if the folder exists from where you are.

When history has no match, the dock can complete subcommands such as `git st` → `git status` and `docker compose bu` → `docker compose build`. The [built-in list](crates/vt-shell/src/completion/catalog.rs) covers Git, Homebrew, Docker, npm, GitHub CLI, Cargo, kubectl, uv, Terraform and OpenTofu. It runs locally without invoking those tools. The rankings and command names come from [MetalTerm](https://github.com/pioner92/metalterm/blob/6a4306a33ab287d359da516ded21c34d30b21791/crates/mt-core/src/completion.rs) under the [MIT license](crates/vt-shell/src/completion/LICENSE).

Each pane uses up to 256 recent entries from its own shell. When the shell imports shared history, suggestions pick up those entries at the next prompt. The shell controls which commands it remembers and whether they persist between sessions. VulkanTerm keeps the suggestions in memory and leaves your startup files alone. Suggestions require bracketed paste, the default right-arrow bindings and enough space for the whole line. Existing providers such as `zsh-autosuggestions` take priority.

### Using SSH

VulkanTerm sets `TERM=xterm-256color`. OpenSSH sends this value when it requests a remote PTY. Run `tput colors` on the remote host to check its terminfo entry. If the host reports an unknown terminal and has the basic `xterm` entry, reconnect with `TERM=xterm ssh user@host`. This limits colors for that connection and leaves your local settings intact.

## Keyboard and mouse

| Shortcut | Action |
| --- | --- |
| Ctrl+, | Open [Settings](docs/visual/preferences.png) |
| Ctrl+Shift+P | Open the [command palette](docs/visual/palette.png). Search for **Themes** to preview a theme with the arrow keys |
| Ctrl+Shift+F | [Find](docs/visual/search.png) selected text or enter a query. Enter and Shift+Enter move between matches |
| Alt+C / R / W in Find | Toggle case sensitivity, regular expressions, or whole words |
| Ctrl+Shift+A / J | Select all retained text in the focused pane or scroll to the nearest edge of the selection |
| Ctrl+Shift+K | Clear the primary screen and scrollback, keeping the cursor line |
| Ctrl+Shift+C / V | Copy or paste. Without a selection, programs that support it receive Ctrl+Shift+C |
| Shift+Page Up / Page Down | Scroll through history. Shift+Home / End jumps to the top or bottom |
| Ctrl+Shift+↑ / ↓ | Jump between prompts with OSC 133 integration |
| Ctrl+Shift+N / T | Open a window or tab |
| Ctrl+Page Up / Page Down | Switch tabs. Add Shift to reorder them or use Alt+1 through Alt+9 to pick a tab |
| Ctrl+Shift+B / R | Toggle the single-tab bar or rename the tab |
| Ctrl+Shift+D / E | Split right or down. The palette also offers left and up |
| Ctrl+Shift+Tab / Z | Cycle through panes or toggle pane zoom |
| Ctrl+Alt+Arrow keys | Focus a neighboring pane |
| Ctrl++ / Ctrl+- / Ctrl+0 | Increase, decrease or reset the text size of the window. Shift is optional for + and -. To keep a size, set **Text size** in Settings |
| Ctrl+Shift+G | Equalize splits. Drag a divider to resize and press Esc to cancel |
| Ctrl+Shift+W | Close the focused pane. If prompted, press Enter to confirm or Esc to cancel |

The tab bar appears when you open a second tab. Window controls follow the decoration mode negotiated with the Wayland compositor.

Right-click a pane to open its [context menu](docs/visual/context.png). Copy, paste, split in any direction, or clear the buffer. Use ↑ and ↓ to navigate, Enter to choose, and Esc to dismiss. When an application captures the mouse, use Shift+right-click for the terminal menu.

Drag to select, double-click a word, or triple-click a line. Keep dragging after a double or triple click to extend by whole words or lines. Paths and addresses such as `user@host:/tmp/a-b` stay together. Drag past the top or bottom edge, or scroll while dragging, to select across multiple screens. Selected text is ready to paste with the middle button. Press Ctrl+Shift+C to copy it to the clipboard, even if the program has redrawn the screen since. On the main grid, selections follow text as it wraps on resize. If the selected text changes or leaves the retained history, the highlight clears. Shift+click and Shift+Arrow extend a selection from its original anchor. In a single-line input dock with shell integration, Shift+Left and Shift+Right follow the cursor reported by the shell. Hold Shift to select when a terminal application captures the mouse. Ctrl+click opens HTTP(S) links with `xdg-open`.

In full-screen programs such as `less`, scrolling sends arrow keys unless the program captures the mouse or disables alternate scrolling. In the shell, scrolling moves through the terminal history.

On Wayland compositors with `text-input-v3`, the terminal, Find, command palette, and tab rename field show an underlined preview while you compose text. The shell receives only confirmed text. VulkanTerm shares the contents of these three editable fields with the input method and keeps the terminal grid private. Dead keys use the system XKB compose table even without the Wayland extension.

Ctrl+C and Ctrl+D reach the running program. With a non-Latin keyboard layout, Ctrl shortcuts use the physical US key positions. Applications using Kitty key disambiguation still receive the layout character. Ctrl+D at an empty prompt can exit the shell. Paste accepts up to 1 MiB of UTF-8 text and converts line breaks and tabs to spaces unless the application enables bracketed paste.

### Kitty keyboard protocol

Applications can enable the Kitty keyboard protocol to distinguish Ctrl+Enter from Enter and Escape from the start of an escape sequence. VulkanTerm supports disambiguation (1), alternate keys (4) and associated text (16). Each pane keeps separate settings for its main and alternate screens. Shell input stays unchanged until a program opts in.

### Desktop notifications

Programs can send desktop notifications with OSC 9, OSC 777 or the [Kitty notification protocol](https://sw.kovidgoyal.net/kitty/desktop-notifications/) (OSC 99). To try it:

```sh
printf '\033]777;notify;Build finished;No warnings\033\\'
```

VulkanTerm talks to the notification service of your desktop over D-Bus, so it needs no helper program. Clicking a notification returns to the tab and pane that sent it, if the compositor allows it. OSC 99 also supports updates, buttons, urgency, expiry and notifications shown only while you are looking elsewhere. Images sent by programs are ignored. Programs can also ask to be told when their pane gains or loses keyboard focus (DECSET 1004).

Claude Code sends notifications only to terminals it recognizes. To turn them on in VulkanTerm, open `/config` in Claude Code and set **Local notifications** to Kitty.

### Copying from programs

Programs can copy text with OSC 52, including over SSH, but can never read the clipboard. Set `osc52 = "off"` under `[clipboard]` in the settings file to block it.

In Claude Code, drag to select and press Ctrl+Shift+C. In its full-screen mode, Claude Code handles the mouse and copies on release. Hold Shift while dragging to use VulkanTerm's selection instead.

### Synchronized output

Programs can group screen updates with DECSET 2026. Each pane keeps its previous contents visible while the program draws. Cursor and mode queries still reflect the live state. If the program leaves the update open, VulkanTerm releases it after 150 ms. No configuration is required.

### Terminal colors

Programs can query all 256 palette entries with OSC 4 and change the first 16 ANSI colors. OSC 10, 11 and 12 set or query the default text, background and grid cursor colors. Changes are local to each pane. OSC 104 restores the ANSI palette or selected entries. OSC 110, 111 and 112 restore the corresponding colors from the current theme.

## Layout

The [Wayland app](crates/vt-app) coordinates the [Vulkan renderer](crates/vt-gpu), [glyph atlas](crates/vt-atlas), [PTY and terminal grid](crates/vt-shell), and [UI state](crates/vt-ui). Set `RUST_LOG=debug` for diagnostic logs.

The [test guide](docs/e2e.md), [comparison with kitty](docs/benchmark.md), [design notes](docs/design-ux.md), [settings comparison](docs/metalterm-config.md), and [Vulkan backend notes](docs/vulkan-backend.md) are in Portuguese.

## Why I built it

The first thing I noticed after using [Metalterm](https://github.com/pioner92/metalterm) on my Mac for a while was a habit I'd lost. I used to pause before hitting Enter on a command that might dump thousands of lines into my terminal. Would it freeze? Should I pipe it to `less` first?

With Metalterm, I just hit Enter.

It was fast, fluid, and beautiful. Watching all that output fly by while I was still in control made me feel a little like Tom Cruise in *Minority Report*. It felt like the hardware and software were working in perfect sync.

I wanted that feeling on Linux, too. That's why I started VulkanTerm.

VulkanTerm is an independent project in active development. The goal is to bring that experience to Wayland. There's still work to do on text selection, font rendering, and compatibility with full-screen terminal applications. See the [parity backlog](docs/backlog.md) for the current gaps.

## Credits

Thank you to [Alex Shumihin and Metalterm](https://github.com/pioner92/metalterm) for the inspiration and the [color palettes and animation formulas](crates/vt-app/METALTERM-LICENSE). VulkanTerm uses its own material shader and locally modified versions of [vt100](vendor/vt100/LOCAL.md) for reflow and navigation and of [smithay-client-toolkit](vendor/smithay-client-toolkit/LOCAL.md) for accents.

## License

The workspace is licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. See also the [Metalterm](crates/vt-app/METALTERM-LICENSE), [vt100](vendor/vt100/LICENSE) and [smithay-client-toolkit](vendor/smithay-client-toolkit/LICENSE) license notices.
