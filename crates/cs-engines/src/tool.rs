//! Shared external executable discovery.
//!
//! GUI launches often have a narrower `PATH` than an interactive shell. These
//! helpers keep the adapters usable when an optional tool is installed in a
//! common user location such as `~/.local/bin`, while preserving explicit
//! environment-variable overrides.

use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};

/// Resolve a tool by name or path.
///
/// An explicit override environment variable is authoritative: an absolute or
/// relative path must exist and be executable, while a bare name is searched
/// like a normal command. Without a usable override, the search covers `PATH`,
/// `XDG_BIN_HOME`, `$HOME/.local/bin`, `$HOME/bin` and common system locations.
pub fn resolve_tool(program: &str, override_env: Option<&str>) -> Result<PathBuf, String> {
    if let Some(variable) = override_env
        && let Some(value) = env::var_os(variable)
    {
        let requested = PathBuf::from(value);
        if is_executable(&requested) {
            return Ok(requested);
        }
        if requested.components().count() > 1 || requested.is_absolute() {
            return Err(format!(
                "{variable} is set to `{}`, but that is not an executable file",
                requested.display()
            ));
        }
        return resolve_tool(&requested.to_string_lossy(), None);
    }

    let requested = Path::new(program);
    if requested.components().count() > 1 || requested.is_absolute() {
        if is_executable(requested) {
            return Ok(requested.to_path_buf());
        }
        return Err(format!(
            "`{}` is not an executable file",
            requested.display()
        ));
    }

    let mut candidates = Vec::new();
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            candidates.push(directory.join(program));
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/bin").join(program));
        candidates.push(home.join("bin").join(program));
    }
    if let Some(bin_home) = env::var_os("XDG_BIN_HOME") {
        candidates.push(PathBuf::from(bin_home).join(program));
    }
    for directory in [
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/opt/homebrew/bin",
        "/opt/local/bin",
    ] {
        candidates.push(Path::new(directory).join(program));
    }

    let mut seen = BTreeSet::new();
    for candidate in candidates {
        if seen.insert(candidate.clone()) && is_executable(&candidate) {
            return Ok(candidate);
        }
    }
    Err(format!(
        "could not find `{program}` in PATH or common local tool locations"
    ))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_missing_tool_name() {
        let error = resolve_tool("circuitscope_definitely_missing_tool", None).unwrap_err();
        assert!(error.contains("could not find"));
    }

    #[cfg(unix)]
    #[test]
    fn resolves_an_absolute_executable_path() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fake-tool");
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        let resolved = resolve_tool(path.to_str().unwrap(), None).unwrap();
        assert_eq!(resolved, path);
    }
}
