//! Static fallback for the input dock. Never run the tool or inspect its files.
mod catalog;

pub(super) fn suffix(line: &str) -> Option<&'static str> {
    if line.ends_with(char::is_whitespace) || line.contains(['\n', '\r']) {
        return None;
    }
    let mut tokens = line.split_ascii_whitespace();
    let tool = tokens.next()?;
    let first = tokens.next()?;
    let (parent, stem) = match tokens.next() {
        Some(last) => (Some(first), last),
        None => (None, first),
    };
    if tokens.next().is_some()
        || stem.len() < 2
        || (tool == "gh" && parent.is_none() && stem == "co")
    {
        return None;
    }
    let words = catalog::candidates(tool, parent)?.split_ascii_whitespace();
    // A short complete command such as "gh pr" outranks "gh project".
    if words.clone().any(|word| word == stem) {
        return None;
    }
    for word in words {
        if let Some(tail) = word.strip_prefix(stem) {
            if stem.len() >= 4 || !needs_long_prefix(word) {
                return Some(tail);
            }
        }
    }
    None
}

fn needs_long_prefix(word: &str) -> bool {
    matches!(
        word,
        "clean"
            | "cleanup"
            | "clear"
            | "delete"
            | "destroy"
            | "drain"
            | "drop"
            | "down"
            | "force-unlock"
            | "prune"
            | "remove"
            | "replace"
            | "reset"
            | "rm"
            | "rmi"
            | "revoke"
            | "uninstall"
            | "unpublish"
            | "yank"
    ) || word.starts_with("delete-")
        || word.starts_with("disable-")
        || word.starts_with("replace-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranked_commands_and_children() {
        for (line, tail) in [
            ("git st", "atus"),
            ("git stash po", "p"),
            ("brew ins", "tall"),
            ("docker compose bu", "ild"),
            ("npm ins", "tall"),
            ("gh pr che", "ckout"),
            ("cargo bu", "ild"),
            ("kubectl config dele", "te-context"),
            ("uv pip ins", "tall"),
            ("terraform dest", "roy"),
            ("tofu dest", "roy"),
        ] {
            assert_eq!(suffix(line), Some(tail), "{line}");
        }
    }
    #[test]
    fn no_rewriting_or_guessing_arguments() {
        for line in [
            "git",
            "git s",
            "git st ",
            "git status",
            "gh pr",
            "gh co",
            "echo git st",
            "git 'st",
            "git st\nfoo",
            "git stash pop x",
            "terraform des",
            "tofu des",
            "kubectl del",
            "docker image pru",
            "git worktree rem",
            "npm uni",
            "docker rm",
        ] {
            assert_eq!(suffix(line), None, "{line}");
        }
    }
}
