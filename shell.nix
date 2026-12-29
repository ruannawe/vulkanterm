{ pkgs ? import <nixpkgs> {} }:

let
  runtimeLibs = with pkgs; [
    wayland
    vulkan-loader
    libxkbcommon
  ];
in
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [
    rustc
    cargo
    rustfmt
    clippy
    pkg-config
    glslang
    weston
    sway-unwrapped
    wl-clipboard
    wtype
    dbus
    vim
    vttest
    less
    tmux
    openssh
    ncurses
    bubblewrap
    ffmpeg
    bashInteractive
    zsh
    fish
    nushell
  ];

  buildInputs = runtimeLibs ++ (with pkgs; [
    vulkan-headers
  ]);

  VT_TEST_ZSH_HIGHLIGHT = "${pkgs.zsh-syntax-highlighting}/share/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh";
  VT_TEST_ZSH_AUTOSUGGESTIONS = "${pkgs.zsh-autosuggestions}/share/zsh/plugins/zsh-autosuggestions/zsh-autosuggestions.zsh";

  shellHook = ''
    export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export RUST_LOG="''${RUST_LOG:-debug}"
  '';
}
