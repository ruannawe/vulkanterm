//! A private, memory-only snapshot of the shell's in-process history.
//! The shell never sends history through terminal escape sequences.
use nix::sys::memfd::{memfd_create, MemFdCreateFlag};
use portable_pty::CommandBuilder;
use std::{
    ffi::OsStr,
    fs::File,
    os::{fd::AsRawFd, unix::fs::FileExt},
    path::{Path, PathBuf},
};

const LIMIT: usize = 256 * 1024;

/// Keys that insert the suggested text. → always does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Accept {
    Right,
    End,
    CtrlE,
    /// Alt+→ inserts only the next word.
    Word,
}

pub(super) struct History {
    file: File,
    // Accept keys the user's shell configuration left alone.
    keys: String,
    // None means the shell owns Right (e.g. an autosuggestion plugin),
    // distinct from a cooperating shell with no history yet.
    recent: Option<Vec<String>>,
}

impl History {
    pub fn new(shell: &OsStr, cmd: &mut CommandBuilder) -> Option<Self> {
        cmd.env_remove("VT_HISTORY_SNAPSHOT");
        if !matches!(Path::new(shell).file_name()?.to_str()?, "bash" | "zsh") {
            return None;
        }
        let file = File::from(memfd_create(c"vt-history", MemFdCreateFlag::MFD_CLOEXEC).ok()?);
        cmd.env(
            "VT_HISTORY_SNAPSHOT",
            format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd()),
        );
        Some(Self {
            file,
            keys: String::new(),
            recent: None,
        })
    }
    pub fn accepts(&self, key: Accept) -> bool {
        match key {
            Accept::Right => true,
            Accept::End => self.keys.contains('E'),
            Accept::CtrlE => self.keys.contains('e'),
            Accept::Word => self.keys.contains('w'),
        }
    }
    pub fn refresh(&mut self) {
        self.recent = None;
        let Ok(meta) = self.file.metadata() else {
            return;
        };
        if meta.len() == 0 || meta.len() > LIMIT as u64 {
            return;
        }
        let mut bytes = vec![0; meta.len() as usize];
        if self.file.read_exact_at(&mut bytes, 0).is_ok() {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Some((keys, lines)) =
                    text.strip_prefix("VT1").and_then(|t| t.split_once('\n'))
                {
                    self.keys = keys.to_owned();
                    self.recent = Some(parse(lines));
                }
            }
        }
    }
    pub fn suffix(&self, prefix: &str, cwd: impl Fn() -> Option<PathBuf>) -> Option<&str> {
        if prefix.is_empty() || prefix.starts_with(char::is_whitespace) {
            return None;
        }
        self.recent
            .as_ref()?
            .iter()
            .filter(|line| line.len() > prefix.len() && line.starts_with(prefix))
            .find(|line| !missing_directory(line, &cwd))
            .map(|line| &line[prefix.len()..])
            .or_else(|| crate::completion::suffix(prefix))
    }
}

/// `cd` to a folder that does not exist from here. Anything the shell would
/// expand is left alone.
fn missing_directory(line: &str, cwd: impl Fn() -> Option<PathBuf>) -> bool {
    let Some(target) = line.strip_prefix("cd ").map(str::trim_start) else {
        return false;
    };
    let target = target
        .split([' ', ';', '&', '|'])
        .next()
        .unwrap_or_default();
    if target.is_empty() || target.starts_with(['-', '~']) || target.contains(SPECIAL) {
        return false;
    }
    cwd().is_some_and(|dir| !dir.join(target).is_dir())
}
const SPECIAL: [char; 14] = [
    '\\', '\'', '"', '$', '`', '*', '?', '[', '{', '(', ')', '<', '>', '!',
];

// fc -lr prints newest first. A following unnumbered line makes the
// previous entry multiline, so discard that whole entry.
fn parse(text: &str) -> Vec<String> {
    let mut recent = Vec::new();
    let mut lines = text.split_terminator('\n').peekable();
    while let Some(line) = lines.next() {
        let Some(command) = entry(line) else { continue };
        if lines.peek().is_some_and(|next| entry(next).is_none())
            || command.is_empty()
            || command.starts_with(char::is_whitespace)
            || command.chars().any(char::is_control)
        {
            continue;
        }
        recent.push(command.to_owned());
        if recent.len() == 256 {
            break;
        }
    }
    recent
}
fn entry(line: &str) -> Option<&str> {
    let line = line.trim_start_matches(' ');
    let n = line.find(|c: char| !c.is_ascii_digit())?;
    if n == 0 {
        return None;
    }
    let rest = &line[n..];
    // Zsh marks commands imported from a concurrent session with '*'.
    rest.strip_prefix("\t ")
        .or_else(|| rest.strip_prefix("  "))
        .or_else(|| rest.strip_prefix("* "))
}

#[test]
fn history_filters_private_multiline_and_control_characters() {
    assert_eq!(
        parse("   6  echo ç\n5\t  hidden\n4\t echo first\nsecond\n3\t echo \x1b[0m\n   2* echo shared\n1\t echo ok\n"),
        ["echo ç", "echo shared","echo ok"]
    );
    assert_eq!(parse(&"1\t echo hi\n".repeat(300)).len(), 256);
}

#[test]
fn cd_is_only_suggested_where_the_folder_exists() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("info")).unwrap();
    let history = |lines: &[&str]| History {
        file: tempfile::tempfile().unwrap(),
        keys: String::new(),
        recent: Some(lines.iter().map(|l| l.to_string()).collect()),
    };
    let here = || Some(dir.path().to_owned());
    let recent = history(&["cd infra/", "cd info/ && ls"]);
    assert_eq!(recent.suffix("cd inf", here), Some("o/ && ls"));
    assert_eq!(recent.suffix("cd inf", || None), Some("ra/"));
    assert_eq!(history(&["cd infra"]).suffix("cd inf", here), None);
    for line in ["cd ~/infra", "cd $DIR/x", "cd 'a b'", "cd -", "echo infra"] {
        assert_eq!(history(&[line]).suffix(&line[..3], here), Some(&line[3..]));
    }
}

#[test]
fn catalog_requires_shell_opt_in_and_yields_to_history() {
    let file = tempfile::tempfile().unwrap();
    let mut history = History {
        file,
        keys: String::new(),
        recent: None,
    };
    history.refresh();
    assert_eq!(history.suffix("git st", || None), None);
    history.file.write_all_at(b"VT1\n", 0).unwrap();
    history.refresh();
    assert_eq!(history.suffix("git st", || None), Some("atus"));
    assert_eq!(history.suffix(" git st", || None), None);
    history
        .file
        .write_all_at(b"   7* git stash list\n", 4)
        .unwrap();
    history.refresh();
    assert_eq!(history.suffix("git st", || None), Some("ash list"));
    history.file.set_len(0).unwrap();
    history.refresh();
    assert_eq!(history.suffix("git st", || None), None);
}
