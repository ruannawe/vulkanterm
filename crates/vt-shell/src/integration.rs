//! Session-local prompt hooks. No writes to the user's startup files.
use portable_pty::CommandBuilder;
use std::{ffi::OsStr, fs, io, path::Path};
use tempfile::TempDir;

pub fn prepare(shell: &OsStr, cmd: &mut CommandBuilder) -> io::Result<Option<TempDir>> {
    let name = Path::new(shell).file_name().and_then(OsStr::to_str);
    match name {
        Some("bash") => {
            let dir = tempfile::tempdir()?;
            let file = dir.path().join("bashrc");
            fs::write(&file, include_str!("hooks/bash"))?;
            cmd.arg("--rcfile");
            cmd.arg(file);
            Ok(Some(dir))
        }
        Some("zsh") => {
            let dir = tempfile::tempdir()?;
            if let Some(original) = std::env::var_os("ZDOTDIR") {
                cmd.env("VT_ORIGINAL_ZDOTDIR", original);
            } else {
                cmd.env_remove("VT_ORIGINAL_ZDOTDIR");
            }
            cmd.env("ZDOTDIR", dir.path());
            fs::write(dir.path().join(".zshenv"), include_str!("hooks/zshenv"))?;
            fs::write(dir.path().join(".zshrc"), include_str!("hooks/zshrc"))?;
            Ok(Some(dir))
        }
        Some("fish") => {
            cmd.arg("--init-command");
            cmd.arg(include_str!("hooks/fish"));
            Ok(None)
        }
        // Nushell supplies OSC 7/133 itself. Respect its user's integration switches.
        _ => Ok(None),
    }
}
