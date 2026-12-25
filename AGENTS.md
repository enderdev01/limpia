# Agent instructions

## Commands
- `cargo test`: unit and UI tests (egui_kittest, in `src/app.rs`). `LIMPIA_SHOTS=<existing dir>` with `--features shots` saves each UI state as a PNG.
- `cargo clippy --all-targets -- -D warnings` and `cargo fmt`: lint and format.
- `./build.sh [release|debug]`: builds `build/<config>/Limpia.app`, ad-hoc signed.
- `LIMPIA_HOME=<fake home> cargo run`: debug builds only. Runs on a fake home folder and skips simulators, Docker and the Trash.
  Never test cleaning against the real home folder.

## Rules
- Only `src/clean.rs` deletes, moves or empties anything, and every permanent deletion is re-checked by `src/rules.rs`.
- UI strings and code comments in Spanish, identifiers in English.
- No network requests, no new networking dependencies.

## Branches
Work only on `feat/`, `fix/` or `hotfix/` branches. Never commit or push to `main`.

## Commits
Conventional commits. No AI attribution trailers (`Co-Authored-By`, "Generated with").
