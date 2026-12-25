//! `vt-ui` implements GPU-drawn overlays: Command Palette (`Ctrl+Shift+P`),
//! Find in Scrollback (`Ctrl+Shift+F`), and Command Block gutter markers (Phase 2).

/// Active overlay mode rendered above the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayMode {
    #[default]
    None,
    CommandPalette,
    FindInScrollback,
}
