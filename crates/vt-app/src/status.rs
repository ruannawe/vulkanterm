//! One background worker for repository inspection. Only inspect the local
//! child process's cwd. Never interpret OSC 7 text as a filesystem path.
use crate::AppState;
use smithay_client_toolkit::reexports::calloop::{channel, LoopHandle};
use std::{path::Path, process::Command, sync::mpsc};

fn summary(text: &str) -> String {
    let (mut branch, mut changed, mut new, mut ahead, mut stash) = ("", 0, 0, "0", "0");
    for line in text.lines() {
        if let Some(s) = line.strip_prefix("# branch.head ") {
            branch = s
        } else if let Some(s) = line.strip_prefix("# branch.ab +") {
            ahead = s.split_whitespace().next().unwrap_or("0")
        } else if let Some(s) = line.strip_prefix("# stash ") {
            stash = s
        } else if line.starts_with("? ") {
            new += 1
        } else if line.starts_with(['1', '2', 'u']) {
            changed += 1
        }
    }
    if branch.is_empty() {
        return String::new();
    }
    let name: String = branch
        .chars()
        .filter(|c| !c.is_control())
        .take(36)
        .collect();
    format!("git {name}  ~{changed} ?{new} ↑{ahead} stash {stash}")
}

fn inspect(dir: &Path) -> String {
    if !dir.ancestors().any(|a| a.join(".git").exists()) {
        return String::new();
    }
    let output = Command::new("git")
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "--branch",
            "--show-stash",
            "--ignore-submodules=all",
        ])
        .output();
    match output {
        Ok(out) if out.status.success() => summary(&String::from_utf8_lossy(&out.stdout)),
        _ => String::new(),
    }
}

type Job = (usize, u64, std::path::PathBuf);
pub struct Worker(mpsc::SyncSender<Job>);
impl Worker {
    pub fn new(handle: LoopHandle<'static, AppState>) -> std::io::Result<Self> {
        let (jobs, rx) = mpsc::sync_channel::<Job>(32);
        let (tx, results) = channel::channel::<(usize, u64, String)>();
        handle
            .insert_source(results, |ev, _, app| {
                if let channel::Event::Msg((id, generation, text)) = ev {
                    let pane = if app.ws.id() == id {
                        &mut app.active
                    } else if let Some(p) = app.ws.hidden.get_mut(&id) {
                        p
                    } else {
                        return;
                    };
                    if pane.generation != generation || !app.shell.git_status {
                        return;
                    }
                    #[cfg(feature = "e2e")]
                    if app.probe.is_some() {
                        eprintln!("repo {id} {text}")
                    }
                    pane.repo = text;
                    app.invalidate_grid();
                }
            })
            .map_err(|e| std::io::Error::other(e.error))?;
        std::thread::Builder::new()
            .name("git-status".into())
            .spawn(move || {
                while let Ok((id, generation, path)) = rx.recv() {
                    if tx.send((id, generation, inspect(&path))).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self(jobs))
    }
    pub fn request(&self, id: usize, generation: u64, s: &vt_shell::Session) {
        if let Some(path) = s.cwd() {
            let _ = self.0.try_send((id, generation, path));
        }
    }
}
#[test]
fn reads_porcelain() {
    assert_eq!(
        summary("# branch.head main\n# branch.ab +3 -1\n# stash 2\n1 .M file\n? file2\n"),
        "git main  ~1 ?1 ↑3 stash 2"
    );
    assert_eq!(summary(""), "");
}
