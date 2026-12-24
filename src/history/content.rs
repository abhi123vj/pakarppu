//! Recognises what an entry contains, only to decide how it is shown and
//! filtered. A wrong guess never affects the stored content.

use super::EntryKind;

/// What an entry looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Text,
    Link,
    /// Text that is a path. Copied files are `Files`.
    Path,
    /// Source code or a terminal command.
    Code,
    Files,
    Image,
}

/// Which entries to list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Text,
    Images,
    Links,
    Files,
    Code,
}

impl Filter {
    pub fn accepts(self, content: Content) -> bool {
        match self {
            Self::All => true,
            Self::Text => content == Content::Text,
            Self::Images => content == Content::Image,
            Self::Links => content == Content::Link,
            Self::Files => matches!(content, Content::Files | Content::Path),
            Self::Code => content == Content::Code,
        }
    }
}

/// `preview` is the start of the text, without surrounding space.
pub(super) fn classify(kind: EntryKind, preview: &str) -> Content {
    match kind {
        EntryKind::Image => Content::Image,
        EntryKind::Files => Content::Files,
        EntryKind::Text if link_host(preview).is_some() => Content::Link,
        EntryKind::Text if is_path(preview) => Content::Path,
        EntryKind::Text if is_command(preview) || is_code(preview) => Content::Code,
        EntryKind::Text => Content::Text,
    }
}

/// The host of a web address, or `None` for any other text.
pub fn link_host(text: &str) -> Option<&str> {
    if text.contains(char::is_whitespace) {
        return None;
    }
    let scheme = |s: &str| {
        text.get(..s.len())
            .filter(|start| start.eq_ignore_ascii_case(s))
            .map(|_| &text[s.len()..])
    };
    let rest = scheme("https://").or_else(|| scheme("http://"));
    let rest = rest.or_else(|| scheme("www.").map(|_| text))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // Leaves out a user name or password in the address.
    let host = authority.rsplit('@').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    host.starts_with(|c: char| c.is_alphanumeric() || c == '[')
        .then_some(host)
}

fn is_path(text: &str) -> bool {
    const ROOTS: [&str; 19] = [
        "bin", "boot", "dev", "etc", "home", "lib", "media", "mnt", "opt", "proc", "root", "run",
        "sbin", "snap", "srv", "sys", "tmp", "usr", "var",
    ];
    if text.contains('\n') {
        return false;
    }
    let is_root = |rest: &str| ROOTS.contains(&rest.split('/').next().unwrap_or_default());
    let starts = match text.strip_prefix('/') {
        Some(rest) => is_root(rest),
        None => text.starts_with("~/") || text.starts_with("file:///"),
    };
    // With spaces it could be a sentence or command that starts with a path.
    let name = text.rsplit('/').next().unwrap_or_default();
    let has_extension = name.rsplit_once('.').is_some_and(|(_, extension)| {
        (1..=5).contains(&extension.len()) && extension.chars().all(char::is_alphanumeric)
    });
    let is_sentence = text.contains(" -") || text.contains(" /");
    starts && (!text.contains(char::is_whitespace) || (has_extension && !is_sentence))
}

fn is_command(text: &str) -> bool {
    /// Rarely the first word of a sentence.
    const COMMANDS: [&str; 45] = [
        "sudo",
        "apt",
        "apt-get",
        "git",
        "cargo",
        "rustup",
        "npm",
        "npx",
        "yarn",
        "pnpm",
        "docker",
        "kubectl",
        "podman",
        "pip",
        "pip3",
        "python",
        "python3",
        "node",
        "systemctl",
        "journalctl",
        "ssh",
        "scp",
        "rsync",
        "curl",
        "wget",
        "chmod",
        "chown",
        "mkdir",
        "rmdir",
        "rm",
        "cp",
        "mv",
        "ls",
        "cd",
        "grep",
        "sed",
        "awk",
        "tar",
        "unzip",
        "dpkg",
        "flatpak",
        "gsettings",
        "ffmpeg",
        "psql",
        "gh",
    ];
    /// Also ordinary words, so these need something that only a shell uses.
    const WORDS: [&str; 16] = [
        "make", "find", "cat", "echo", "export", "touch", "kill", "sort", "head", "tail", "man",
        "go", "source", "snap", "less", "watch",
    ];
    const PROSE: [&str; 12] = [
        "is", "are", "was", "and", "or", "the", "a", "has", "can", "will", "does", "for",
    ];
    let line = text.lines().next().unwrap_or_default();
    if let Some(command) = line.strip_prefix("$ ") {
        return !command.starts_with(|c: char| c.is_ascii_digit());
    }
    let mut words = line.split_whitespace();
    let (Some(first), second) = (words.next(), words.next()) else {
        return false;
    };
    if first.starts_with("./") && first.len() > 2 {
        return true;
    }
    let Some(second) = second else { return false };
    let shell_syntax = [
        " -", " | ", " && ", " > ", " $", " ./", " /", " ~/", "=", " *",
    ]
    .iter()
    .any(|s| line.contains(s));
    let is_sentence = PROSE.contains(&second) || line.ends_with(['.', '?', '!', ',']);
    (COMMANDS.contains(&first) && (shell_syntax || !is_sentence))
        || (WORDS.contains(&first) && shell_syntax)
}

fn is_code(text: &str) -> bool {
    const STARTS: [&str; 30] = [
        "fn ",
        "pub ",
        "let ",
        "const ",
        "use ",
        "impl ",
        "struct ",
        "enum ",
        "def ",
        "class ",
        "import ",
        "from ",
        "function ",
        "var ",
        "return ",
        "if (",
        "for (",
        "while (",
        "#include",
        "#!/",
        "package ",
        "async ",
        "static ",
        "void ",
        "int ",
        "@",
        "<?",
        "<!",
        "//",
        "/*",
    ];
    const TOKENS: [&str; 12] = [
        "=>", "->", "::", "();", ") {", "){", "==", "!=", "&&", "||", "</", "+=",
    ];
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let ends = lines
        .iter()
        .filter(|l| l.ends_with([';', '{', '}']) || l.ends_with("),") || l.ends_with("):"))
        .count();
    let starts = lines
        .iter()
        .filter(|l| STARTS.iter().any(|s| l.starts_with(s)))
        .count();
    let tokens = TOKENS.iter().filter(|t| text.contains(**t)).count();
    let json = (text.starts_with('{') || text.starts_with('[')) && text.contains("\":");
    let upper = text.get(..7).map(str::to_ascii_uppercase);
    let sql = upper.is_some_and(|s| s == "SELECT ") && text.to_ascii_uppercase().contains(" FROM ");
    // One sign alone is common in prose, for example a line starting "use ".
    json || sql || ends.min(2) + starts.min(2) + tokens.min(2) >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Content {
        classify(EntryKind::Text, value)
    }

    #[test]
    fn links_are_recognised_as_a_whole_only() {
        for link in [
            "https://gtk-rs.org/book/?a=1#top",
            "HTTP://EXAMPLE.com",
            "www.a.org",
        ] {
            assert_eq!(text(link), Content::Link, "{link}");
        }
        for other in ["see https://a.org", "https://", "http is old", "wwwhat"] {
            assert_eq!(text(other), Content::Text, "{other}");
        }
        assert_eq!(
            link_host("https://user:pw@www.a.org:80/x"),
            Some("a.org:80")
        );
        assert_eq!(link_host("é"), None);
    }

    #[test]
    fn paths_are_not_confused_with_sentences() {
        for path in [
            "/etc/hosts",
            "~/Documents/",
            "/home/me/My Report.pdf",
            "/usr",
        ] {
            assert_eq!(text(path), Content::Path, "{path}");
        }
        for other in ["/help", "/ or not", "/etc/hosts is a file", "and/or"] {
            assert_eq!(text(other), Content::Text, "{other}");
        }
    }

    #[test]
    fn code_and_commands_are_told_from_prose() {
        for code in [
            "cargo clippy",
            "sudo apt install gimp",
            "find . -name x",
            "$ whoami",
            "./run.sh",
            "fn main() {\n    let app = 1;\n}",
            "def f(x):\n    return x",
            "{\"a\": 1}",
            "select * from users",
            "<p>hi</p>\n<!-- x -->",
        ] {
            assert_eq!(text(code), Content::Code, "{code}");
        }
        for prose in [
            "Meeting moved to Thursday at 14:30; bring the draft.",
            "make sure to call",
            "find the time",
            "git is a tool",
            "use the other door",
            "from me to you\nwith love",
            "$ 100",
            "alpha note",
        ] {
            assert_eq!(text(prose), Content::Text, "{prose}");
        }
    }

    #[test]
    fn filters_split_the_types() {
        assert!(Filter::All.accepts(Content::Image));
        assert!(Filter::Files.accepts(Content::Path) && Filter::Files.accepts(Content::Files));
        assert!(!Filter::Text.accepts(Content::Code));
    }
}
