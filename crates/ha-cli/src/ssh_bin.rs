//! Resolve `ssh` / `scp` when Cursor launches MCP with a stripped PATH.

#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

pub fn ssh() -> Command {
    Command::new(resolve("ssh"))
}

pub fn scp() -> Command {
    Command::new(resolve("scp"))
}

fn resolve(tool: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let exe = format!("{tool}.exe");
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let openssh = PathBuf::from(root)
            .join("System32")
            .join("OpenSSH")
            .join(&exe);
        if openssh.is_file() {
            return openssh;
        }
        let git = Path::new(r"C:\Program Files\Git\usr\bin").join(&exe);
        if git.is_file() {
            return git;
        }
    }
    PathBuf::from(tool)
}

/// Keep host selectors separate from command-line options and remote paths.
pub fn validate_host(host: &str) -> anyhow::Result<()> {
    if host.is_empty()
        || host.starts_with('-')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        anyhow::bail!("SSH host must be a hostname, IPv4 address, or configured alias");
    }
    Ok(())
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_returns_a_name() {
        let p = resolve("ssh");
        assert!(!p.as_os_str().is_empty());
    }
}
