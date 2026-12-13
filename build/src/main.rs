//! `nex-build` — cook + package a Nex Studio game from the command line.
//!
//! ```text
//! nex-build <project.nexproj> [--out DIR] [--player PATH] [--no-player]
//! ```
//!
//! Cooking bakes every referenced glTF asset into a `.nexmesh` binary with
//! its LOD chain and rewrites the project (`game.nexproj` in the output
//! dir) to reference the cooked files. Unless `--no-player` is given, the
//! `nex-player` binary (next to this exe, in `target/release|debug`, or via
//! `--player`) is copied alongside, plus a `BUILD.txt` report.

use nex_engine::{CookReport, cook_project};
use std::path::{Path, PathBuf};

const USAGE: &str = "\
nex-build — cook and package a Nex Studio game

Usage:
  nex-build <project.nexproj> [options]

Options:
  --out DIR      Output directory (default: <project-dir>/dist-cooked/<stem>)
  --player PATH  nex-player binary to copy in (default: auto-detect)
  --no-player    Cook only, do not copy nex-player
  -h, --help     Show this help
";

#[derive(Debug, Default)]
struct BuildArgs {
    project: Option<PathBuf>,
    out: Option<PathBuf>,
    player: Option<PathBuf>,
    no_player: bool,
}

fn parse_args<I: Iterator<Item = String>>(mut iter: I) -> Result<BuildArgs, String> {
    let mut args = BuildArgs::default();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--no-player" => args.no_player = true,
            "--out" => {
                args.out = Some(PathBuf::from(iter.next().ok_or("--out needs a directory")?));
            }
            "--player" => {
                args.player = Some(PathBuf::from(iter.next().ok_or("--player needs a path")?));
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option '{other}'"));
            }
            other => {
                if args.project.is_some() {
                    return Err(format!("unexpected extra argument '{other}'"));
                }
                args.project = Some(PathBuf::from(other));
            }
        }
    }
    if args.project.is_none() {
        return Err("no project given".to_string());
    }
    Ok(args)
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true;
    for c in name.chars() {
        if c.is_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        "nex-game".to_string()
    } else {
        slug
    }
}

fn find_player(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    let exe_name = if cfg!(windows) {
        "nex-player.exe"
    } else {
        "nex-player"
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join(exe_name));
    }
    for profile in ["release", "debug"] {
        candidates.push(PathBuf::from("target").join(profile).join(exe_name));
    }
    candidates.into_iter().find(|p| p.exists())
}

fn write_build_txt(
    out_dir: &Path,
    report: &CookReport,
    player: Option<&Path>,
) -> Result<(), String> {
    let mut text = String::from(
        "Nex Studio cooked game\n======================\n\nRun:\n  ./nex-player game.nexproj\n\n",
    );
    text.push_str(&format!(
        "Entities: {}\nAssets cooked: {}/{}\nLOD levels baked: {}\n",
        report.entities, report.assets_cooked, report.assets_total, report.lod_levels
    ));
    if !report.missing_assets.is_empty() {
        text.push_str("\nMissing/failed assets (kept original paths):\n");
        for m in &report.missing_assets {
            text.push_str(&format!("  - {m}\n"));
        }
    }
    for w in &report.warnings {
        text.push_str(&format!("\nwarning: {w}\n"));
    }
    match player {
        Some(p) => text.push_str(&format!("\nPlayer binary: {}\n", p.display())),
        None => text.push_str(
            "\nNo nex-player binary was copied. Build it with:\n  cargo build -p nex-player --release\n",
        ),
    }
    std::fs::write(out_dir.join("BUILD.txt"), text)
        .map_err(|e| format!("cannot write BUILD.txt: {e}"))
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return;
    }
    let args = match parse_args(argv.into_iter()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("nex-build: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let project = args.project.clone().expect("checked in parse_args");
    let out_dir = args.out.clone().unwrap_or_else(|| {
        let stem = project
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "nex-game".to_string());
        let base = project
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("dist-cooked").join(slugify(&stem))
    });

    let report = match cook_project(&project, &out_dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("nex-build: cook failed: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "nex-build: cooked {}/{} assets ({} LOD levels) -> {}",
        report.assets_cooked,
        report.assets_total,
        report.lod_levels,
        out_dir.display()
    );
    for m in &report.missing_assets {
        eprintln!("nex-build: warning: asset not cooked: {m}");
    }
    for w in &report.warnings {
        eprintln!("nex-build: warning: {w}");
    }

    let mut player_copy: Option<PathBuf> = None;
    if !args.no_player {
        match find_player(args.player.as_deref()) {
            Some(player) => {
                let name = player
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "nex-player".to_string());
                let dest = out_dir.join(&name);
                match std::fs::copy(&player, &dest) {
                    Ok(_) => {
                        println!("nex-build: copied player -> {}", dest.display());
                        player_copy = Some(dest);
                    }
                    Err(e) => {
                        eprintln!("nex-build: warning: cannot copy player binary: {e}");
                    }
                }
            }
            None => {
                eprintln!(
                    "nex-build: warning: nex-player binary not found (build it with: cargo build -p nex-player --release)"
                );
            }
        }
    }
    if let Err(e) = write_build_txt(&out_dir, &report, player_copy.as_deref()) {
        eprintln!("nex-build: warning: {e}");
    }
    println!(
        "nex-build: done. Run: ./nex-player {}",
        nex_engine::COOKED_PROJECT_NAME
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_project_and_flags() {
        let a = parse_args(
            ["game.nexproj", "--out", "dist", "--no-player"]
                .iter()
                .map(|s| s.to_string()),
        )
        .unwrap();
        assert_eq!(a.project, Some(PathBuf::from("game.nexproj")));
        assert_eq!(a.out, Some(PathBuf::from("dist")));
        assert!(a.no_player);
    }

    #[test]
    fn parse_rejects_unknown_missing_and_duplicate() {
        assert!(parse_args(["--bogus".to_string()].into_iter()).is_err());
        assert!(parse_args(["--out".to_string()].into_iter()).is_err());
        assert!(
            parse_args(["a.nexproj".to_string(), "b.nexproj".to_string()].into_iter()).is_err()
        );
        assert!(parse_args(std::iter::empty()).is_err());
    }

    #[test]
    fn slugify_handles_names() {
        assert_eq!(slugify("My Cool Game!"), "my-cool-game");
        assert_eq!(slugify("  "), "nex-game");
    }
}
