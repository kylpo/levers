# Contributing

Thanks for your interest in levers. This file covers the dev side: how to run the code from a clone, run the tests, and where to look when changing the schema.

## Prerequisites

- Rust (stable), with `cargo` on `PATH`. [rustup](https://rustup.rs) is the easy way to get it.
- `git`, which `levers audit` and the tests run.

## Running the CLI from a clone

```bash
git clone https://github.com/kylpo/levers
cd levers
cargo run -- --help
cargo run -- get ci_gate --at path/to/repo
```

`bash install.sh` builds a release binary and copies it to `~/.local/bin/levers` (or `--prefix <dir>`). Run it again after pulling changes.

## Running the tests

```bash
cargo test                                   # everything
cargo test --test reference -- --nocapture   # the reference cases, with a pass/skip count
cargo test --test cli                        # end-to-end behavior new in the Rust version
cargo test --bin levers doc::                # one module's unit tests
```

Before sending a change, also run:

```bash
cargo fmt --check
cargo clippy --all-targets
```

The tests come in three kinds:

- **Unit tests** beside the code, in `src/`: the schema, value parsing, file lookup, comment-preserving writes, output formatting, and the interactive editor's model and drawing.
- **`tests/reference.rs`** replays `tests/reference/*.json`: 159 cases recorded from the earlier Python `levers`, each a repo built from setup steps, one command, and its exit code and output. `tests/reference/README.md` describes the format. A case whose behavior changes on purpose goes in `EXPECTED_DIFFERENCES`, with a test in `tests/cli.rs` for the new behavior.
- **`tests/cli.rs`** runs the binary end to end for behavior the reference doesn't cover: TOML output, exact file contents after writes, the old-YAML hint, workflow parsing in `audit`.

## Repo layout

- `src/main.rs` — the command line (`clap`).
- `src/cmd/` — one module per command.
- `src/schema.rs`, `src/value.rs` — the schema types. `build.rs` includes both to reject an inconsistent schema at build time.
- `src/discovery.rs` — finding levers files: `.config/levers.toml` before `.levers.toml`, the repo root, packages.
- `src/doc.rs` — reading levers files, and writing keys with `toml_edit` so comments and layout survive.
- `src/resolve.rs` — the effective view: root + package merge, stage profile, mode overlay, disabled defaults.
- `src/output.rs` — values and views as text, TOML and JSON.
- `src/tui/` — the interactive editor: `model.rs` and `render.rs` are pure; `mod.rs` owns the terminal.
- `schema.toml` — the single source of truth for keys, scopes, allowed values and strictness orderings. Built into the binary.
- `templates/` — `single.toml`, `root.toml`, `package.toml`, written by `levers init` for each role. Built into the binary.
- `docs/` — spec, reference (lever rationale), drift checks.
- `examples/` — drop-in hooks, GitHub Actions, and Claude Code wiring.
- `tests/` — the reference cases and the end-to-end tests.

## Changing the schema

`schema.toml` is the single source of truth. When you add, rename, or change a lever:

1. Edit `schema.toml`. Keep `scope`, `values`, and (if present) `strictness` consistent: strictness must list exactly the lever's values. `cargo build` fails on an inconsistent schema and names the problem.
2. Update the relevant template(s) in `templates/` so `init` still writes a valid file. `tests/cli.rs` validates every template in its role.
3. Update `docs/spec.md` (schema table) and `docs/reference.md` (rationale) to match.
4. If the lever has an observable repo signal, add or update its check in `docs/drift.md` and in `src/cmd/audit.rs`.
5. Run `cargo test`. A schema change can move recorded outputs (`list-enums`, `get --format json`); update those cases in `tests/reference/*.json` by hand, and say so in the commit.

## Style

- Match the surrounding code.
- Comments explain *why*, not *what*. The schema and enum names already say *what*.
- Writes keep comments and key order: change values through `doc::set_top_level`, never by re-serializing a file. Tests compare whole files to guard this.

## Submitting changes

- Open a PR against `main`.
- Include a short rationale for schema changes — what policy gap the new value covers, or why an existing value is being renamed/removed.
- Make sure `cargo test`, `cargo fmt --check` and `cargo clippy --all-targets` are clean locally.
