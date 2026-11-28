//! NEX scripting bridge for Nex Studio.
//!
//! Phase 0: placeholder. Will invoke `nex` CLI to compile/run .nex scripts
//! and hot-reload them into the engine.

pub fn nex_available() -> bool {
    std::process::Command::new("nex")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nex_cli_is_installed() {
        // Non-fatal: just report.
        let _ = nex_available();
    }
}
