# Contributing

Thanks for helping. Small, focused pull requests are the easiest to review.

## Setup

Requires macOS 12+, Rust stable (1.95 or later) and the Xcode Command Line Tools.

```sh
git config core.hooksPath .githooks   # once, after cloning (the hooks need Node.js)
cargo run                             # debug build
cargo test                            # unit and UI tests
./build.sh                            # build/release/Limpia.app, ad-hoc signed
```

Two variables help while you work:

- `LIMPIA_HOME=/path/to/fake-home cargo run` runs a debug build on a fake home folder, so you can test cleaning without risking your own files. Release builds ignore it. In that mode simulators, Docker and the Trash are not touched.
- `mkdir -p shots && LIMPIA_SHOTS="$PWD/shots" cargo test --features shots` saves every UI test state as a PNG, so you can check the screens by eye.

## How changes get in

`main` is protected: nobody pushes to it directly. Every change goes through a pull request that the maintainer approves.

1. Open an issue describing the bug or idea and wait for a go-ahead.
2. Fork the repo and create a branch (`fix/short-name`, `feat/short-name`).
3. Open a pull request that links the issue (`Closes #123`). CI must pass.

## Before you open a PR

- Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
- Anything that deletes, moves or empties goes through `src/clean.rs` and nowhere else. Permanent deletion must be re-checked by `src/rules.rs` right before it happens (`rules::cleanable`), and moving to the Trash by `rules::protected`. A new kind of cleanable folder needs a proof file in `rules::ARTIFACTS` and a test that shows what is deleted and what is kept.
- UI strings are in Spanish. Identifiers are in English.
- The app makes no network requests. Do not add networking code or a dependency that does.
- Use [conventional commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `chore:`).
- Do not commit secrets, personal paths, or screenshots of your own disk. Screenshots for docs come from UI tests on a fake home.

## Security issues

Do not file them as issues. See [SECURITY.md](SECURITY.md).

## License

By contributing you agree your work is released under the [MIT license](LICENSE).
