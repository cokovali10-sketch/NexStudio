//! NEX scripting bridge for Nex Studio.
//!
//! Nex Studio treats AI and scripts as first-class citizens: every `.nex` file
//! in a project is linted by the real `nex` toolchain, and diagnostics flow into
//! the editor console (and later into the AI assistant's context).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::SystemTime;

static NEX_EXE_CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Locate the NEX CLI: `$NEX_BIN`, `nex` on `PATH`, then a nearby dev checkout.
pub fn nex_executable() -> Option<PathBuf> {
    NEX_EXE_CACHE.get_or_init(discover_nex_executable).clone()
}

fn discover_nex_executable() -> Option<PathBuf> {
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

    // Dev convenience: walk up from the working directory looking for a
    // neighbouring NEX checkout (e.g. D:\NEXproject\NEX or ./NEX).
    let exe_name = if cfg!(windows) { "nex.exe" } else { "nex" };
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().take(6).map(Path::to_path_buf));
    }
    if let Ok(exe_dir) = std::env::current_exe()
        && let Some(dir) = exe_dir.parent()
    {
        roots.extend(dir.ancestors().take(6).map(Path::to_path_buf));
    }
    for root in roots {
        for rel in [
            "NEXproject/NEX/target/debug",
            "NEXproject/NEX/target/release",
            "NEX/target/debug",
            "NEX/target/release",
        ] {
            let candidate = root.join(rel).join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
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
    let out = Command::new(exe).arg("lint").arg(path).output();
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

/// A parsed entity from a NEX scene generator's `NEXSCENE` output line.
#[derive(Clone, Debug, PartialEq)]
pub struct NexSceneEntity {
    pub name: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// A loaded NEX shared library exposing the `nex_main` FFI entry point.
///
/// This is the in-process FFI bridge: NEX is compiled with
/// `nex build --emit sharedlib`, producing a `.dll`/`.so`/`.dylib` that exports
/// `nex_main(argc, argv)`. The editor can load it and call into NEX-compiled
/// code without spawning a child process.
pub struct NexLibrary {
    lib: libloading::Library,
}

type NexMain = unsafe extern "C" fn(i32, *const *const u8) -> i32;

impl NexLibrary {
    /// Load a NEX shared library from `path`.
    ///
    /// # Safety
    /// The caller must ensure `path` points to a valid NEX shared library built
    /// with `--emit sharedlib` (exporting `nex_main`).
    pub unsafe fn load(path: &Path) -> Result<Self, String> {
        unsafe {
            let lib = libloading::Library::new(path)
                .map_err(|e| format!("failed to load NEX library: {e}"))?;
            Ok(Self { lib })
        }
    }

    /// Resolve the `nex_main` symbol. Returns `None` if not exported.
    pub fn nex_main(&self) -> Option<NexMain> {
        unsafe { self.lib.get::<NexMain>(b"nex_main\0").ok().map(|s| *s) }
    }
}

/// Parse `NEXSCENE <name> <kind> <x> <y> <z>` lines from script output.
pub fn parse_scene_output(output: &str) -> Vec<NexSceneEntity> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if !line.starts_with("NEXSCENE ") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 6 {
            continue;
        }
        let name = parts[1].to_string();
        let kind = parts[2].to_string();
        let x: f32 = parts[3].parse().unwrap_or(0.0);
        let y: f32 = parts[4].parse().unwrap_or(0.0);
        let z: f32 = parts[5].parse().unwrap_or(0.0);
        out.push(NexSceneEntity {
            name,
            kind,
            x,
            y,
            z,
        });
    }
    out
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

    #[test]
    fn parses_nexscene_lines() {
        let out = "NEXSCENE Hero cube 0 0 0\nNEXSCENE Ball sphere 2 1 0\nnoise\nentities: 2";
        let entities = parse_scene_output(out);
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].name, "Hero");
        assert_eq!(entities[0].kind, "cube");
        assert_eq!(entities[1].x, 2.0);
    }

    #[test]
    fn ignores_non_nexscene() {
        assert!(parse_scene_output("hello\nworld").is_empty());
    }

    #[test]
    fn loads_nex_shared_library_if_present() {
        // Optional: point NEX_TEST_LIB at a `nex build --emit sharedlib` output.
        let Ok(dll) = std::env::var("NEX_TEST_LIB") else {
            return;
        };
        let dll = Path::new(&dll);
        if !dll.exists() {
            // Not built / not configured — the FFI path is exercised manually.
            return;
        }
        let lib = unsafe { NexLibrary::load(dll) }.expect("load dll");
        assert!(lib.nex_main().is_some(), "nex_main symbol exported");
    }

    #[test]
    fn nex_executable_caches_discovery_result() {
        let first = nex_executable();
        let second = nex_executable();
        assert_eq!(first, second);
        assert_eq!(nex_available(), first.is_some());
    }

    #[test]
    fn diagnostic_report_default_and_formatting() {
        let default_report = DiagnosticReport::default();
        assert!(!default_report.ok);
        assert!(default_report.output.is_empty());

        let report = DiagnosticReport {
            ok: true,
            output: "all checks passed".to_string(),
        };
        let cloned = report.clone();
        assert_eq!(cloned.ok, report.ok);
        assert_eq!(cloned.output, report.output);
        let debug = format!("{report:?}");
        assert!(debug.contains("DiagnosticReport"));
        assert!(debug.contains("all checks passed"));
    }

    #[test]
    fn missing_toolchain_or_missing_target_returns_error_report() {
        let missing_file = Path::new("definitely-missing-script.nex");
        let missing_dir = Path::new("definitely-missing-project-dir");

        if nex_executable().is_none() {
            assert!(nex_version().is_none());
            let expected = "NEX toolchain not found (set NEX_BIN or add `nex` to PATH)";
            for report in [
                lint_file(missing_file),
                check_project(missing_dir),
                run_script(missing_file),
            ] {
                assert!(!report.ok);
                assert_eq!(report.output, expected);
            }
        } else {
            let report = lint_file(missing_file);
            assert!(!report.ok);
            assert!(!report.output.is_empty());
        }
    }
}
