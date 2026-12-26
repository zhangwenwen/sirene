# Repository Guidelines

## Project Structure & Module Organization

Sirene is a Rust 2024 Cargo workspace. Keep parsing, diagram models, layout, and rendering in `crates/sirene-core/src/`. Put GPUI editor interactions in `crates/sirene-gui/src/` and CLI or language server changes in `crates/sirene/src/`. The `wasm/` crate serves the browser build, and `xtask/` handles packaging.

Use `examples/` for sample diagrams, `assets/` for the application icon, and `crates/sirene-core/fonts/` for embedded fonts. Document new behavior in `spec/` before or alongside implementation. Update `docs/src/` for user-facing changes.

## Build, Test, and Development Commands

Use the development toolchain pinned in `rust-toolchain.toml`. Linux GUI dependencies are listed in `.github/workflows/ci.yml`.

- `cargo build --workspace --locked` builds the workspace using the committed lockfile.
- `cargo run -p sirene -- examples/login.mmd` opens a sample in the editor.
- `cargo run -p sirene --no-default-features -- check examples/login.mmd` validates the sample without building the GUI.
- `cargo test --workspace --locked` runs the workspace tests.
- `bash scripts/ci.sh` runs formatting checks, Clippy, tests, feature checks, and coverage. Install `cargo-llvm-cov` first.

## Coding Style & Naming Conventions

Use four-space indentation and run `cargo fmt --all`. Use `snake_case` for files, modules, functions, and tests, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Workspace lints forbid unsafe Rust. Resolve warnings with `cargo clippy --workspace --all-targets --locked -- -D warnings`.

## Testing Guidelines

Place Rust unit tests beside the implementation and integration tests in each crate’s `tests/` directory. Use `#[gpui::test]` in `crates/sirene-gui/src/window_tests/` for editor interactions. Name tests after observable behavior, such as `blocks_are_edited_in_place`. Run focused tests with `cargo test -p sirene-gui --lib markdown`. CI requires at least 95% workspace line coverage.

## Commit & Pull Request Guidelines

Follow recent history with short, imperative subjects such as `add diagram navigation shortcuts`. Keep each change focused. In the pull request, explain the behavior change, link relevant issues, and list checks run. Include a sample diagram or before-and-after screenshots for visual changes.
