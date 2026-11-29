//! NEX scripting bridge for Nex Studio.
//!
//! Nex Studio treats AI and scripts as first-class citizens: every `.nex` file
//! in a project is linted by the real `nex` toolchain, and diagnostics flow into
//! the editor console (and later into the AI assistant's context).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Locate the NEX CLI: `$NEX_BIN`, then `nex` on `PATH`, then the dev build.
pub fn nex_executable() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEX_BIN") {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }

    if Command::new("nex")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("nex"));
    }

    let dev = PathBuf::from(r"D:\NEXproject\NEX\target\debug\nex.exe");
    dev.is_file().then_some(dev)
}

pub fn nex_available() -> bool {
    nex_executable().is_some()
}

/// Full `--version` output, or `None` when the toolchain is missing.
pub fn nex_version() -> Option<String> {
    let exe = nex_executable()?;
    let out = Command::new(exe).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Clone, Debug, Default)]
pub struct DiagnosticReport {
    pub ok: bool,
    pub output: String,
}

/// Lint a single NEX source file with `nex lint`.
pub fn lint_file(path: &Path) -> DiagnosticReport {
    let Some(exe) = nex_executable() else {
        return DiagnosticReport {
            ok: false,
            output: "NEX toolchain not found (set NEX_BIN or add `nex` to PATH)".to_string(),
        };
    };
    let out = Command::new(exe)
        .arg("lint")
        .arg(path)
        .output();
    match out {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).to_string();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            DiagnosticReport {
                ok: o.status.success(),
                output: text.trim().to_string(),
            }
        }
        Err(e) => DiagnosticReport {
            ok: false,
            output: format!("failed to run nex lint: {e}"),
        },
    }
}

/// `nex check` for a whole project directory.
pub fn check_project(dir: &Path) -> DiagnosticReport {
    let Some(exe) = nex_executable() else {
        return DiagnosticReport {
            ok: false,
            output: "NEX toolchain not found".to_string(),
        };
    };
    match Command::new(exe).arg("check").arg(dir).output() {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).to_string();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            DiagnosticReport {
                ok: o.status.success(),
                output: text.trim().to_string(),
            }
        }
        Err(e) => DiagnosticReport {
            ok: false,
            output: format!("failed to run nex check: {e}"),
        },
    }
}

/// Run a NEX script with `nex run` and capture its output.
///
/// This is the Phase 1 play-mode primitive: the editor launches the script as a
/// child process and streams stdout/stderr into the console. Full in-process
/// hot-reload (calling `on_update(dt)` every frame) needs a NEX runtime FFI and
/// lands in a later phase.
pub fn run_script(path: &Path) -> DiagnosticReport {
    let Some(exe) = nex_executable() else {
        return DiagnosticReport {
            ok: false,
            output: "NEX toolchain not found".to_string(),
        };
    };
    match Command::new(exe).arg("run").arg(path).output() {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).to_string();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            DiagnosticReport {
                ok: o.status.success(),
                output: text.trim().to_string(),
            }
        }
        Err(e) => DiagnosticReport {
            ok: false,
            output: format!("failed to run nex run: {e}"),
        },
    }
}

/// Watches one script for changes and re-lints it on demand (hot reload).
#[derive(Debug, Default)]
pub struct ScriptWatcher {
    pub path: Option<PathBuf>,
    last_modified: Option<SystemTime>,
    pub last: Option<DiagnosticReport>,
}

impl ScriptWatcher {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
            last_modified: None,
            last: None,
        }
    }

    pub fn set_path(&mut self, path: impl Into<PathBuf>) {
        self.path = Some(path.into());
        self.last_modified = None;
        self.last = None;
    }

    /// Returns `Some(report)` when the file changed since the previous poll.
    pub fn poll(&mut self) -> Option<DiagnosticReport> {
        let path = self.path.clone()?;
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        if self.last_modified == Some(modified) {
            return None;
        }
        self.last_modified = Some(modified);
        let report = lint_file(&path);
        self.last = Some(report.clone());
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_toolchain_presence() {
        // Non-fatal: just report.
        let _ = nex_available();
        let _ = nex_version();
    }

    #[test]
    fn watcher_reports_missing_file_as_none() {
        let mut w = ScriptWatcher::new("definitely-not-here.nex");
        assert!(w.poll().is_none());
    }
}
