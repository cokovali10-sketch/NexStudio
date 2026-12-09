# Contributing to Nex Studio

Thanks for your interest in Nex Studio — an open-source game engine and editor
built in Rust with the NEX scripting language.

## Getting started

```bash
git clone https://github.com/cokovali10-sketch/NexStudio
cd NexStudio
cargo build --workspace
cargo run -p nex-editor
```

### Prerequisites

- Rust 1.88+ stable (edition 2024; `rust-toolchain.toml` pins stable +
  rustfmt/clippy)
- A C++ toolchain for the `native` crate:
  - Windows: clang (e.g. llvm-mingw) — set `NEX_NATIVE_CXX` to its path
  - Linux: `clang`
- The [NEX](https://github.com/cokovali10-sketch/NEX) toolchain for scripting
  features (optional; the editor degrades gracefully without it)

## Development workflow

1. Fork and create a feature branch.
2. Make your change; keep commits focused.
3. Run the checks before pushing (this is the exact CI gate):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo run -p nex-editor -- --smoke 3   # headless smoke if you touched rendering
```

4. Open a pull request (template included) describing the change and motivation.
   For viewport/UI changes, attach a screenshot — the smoke flags
   (`--edit`, `--subsurf`, `--symmetrize`, `--spin`, `--boolean`, `--measure`)
   produce reproducible ones.

## Code style

- `cargo fmt` for formatting, `cargo clippy` for lints.
- Prefer small, testable functions; add unit tests for new logic.
- Public engine APIs live in `engine/src/lib.rs` re-exports.
- No `unsafe` without a documented safety comment.

## Architecture

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the crate layout and
data flow.

## License

By contributing you agree your contributions are licensed under the MIT
License (see [LICENSE](LICENSE)).