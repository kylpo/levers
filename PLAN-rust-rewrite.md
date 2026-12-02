# Plan: rewrite `levers` in Rust, with TOML config

**Written:** 2026-12-01, from `main` @ f139aa2 plus the uncommitted `.config/levers.yml` lookup change.
**Status:** phases 0–5 done; phase 6 done within this repo, with its after-merge steps listed under it.
**Delete this file** once the after-merge steps are done.

## Goal

Replace the Python `levers` script (one ~2,460-line file run through `uv run --script`, with `typer` and `ruamel.yaml`) with a Rust binary of the same name and commands. At the same time, levers' own files move from YAML to TOML. The rewrite uses no YAML for its own config, schema, templates or output, and has no `levers migrate` command: config files in other repos are rewritten by hand at cutover.

Why:
- Speed: `uv run` costs hundreds of milliseconds per call, and git hooks, CI and agents call `levers` constantly.
- Writes get simpler: `toml_edit` changes values in place and keeps comments and layout, so no YAML round-trip library is needed.
- TOML can't misread `on`/`off`/`no` as true/false, and numbers vs. text are explicit (`ci_retry = 1`, `ci_retry = "off"`).

## What stays the same

- The binary is named `levers` and keeps every command and option: `validate`, `list-enums`, `get`, `set`, `init`, `mode` (`set` / `clear` / `list`), `merge-strictest`, `detect-packages`, `audit`. The exceptions are the output formats listed below.
- Exit codes: 0 ok, 1 for findings and refusals, 2 for usage and input errors. `clap` uses 2 for usage errors, the same as `typer`.
- Behavior: role inference, required/forbidden keys per role, stage profiles, `depends_on` / `disabled_default`, mode overlay, strictest-wins merge, and the audit checks.
- **`levers get <key>` prints the raw value, as now.** This is the only form outside callers use:
  - pipeline: `src/effects/adapters/levers.ts` calls `get <key> --at <path>` and `init --no-interactive`;
  - swift-rules: `checks/shipped-migrations/check_shipped_migrations.py` calls `get lifecycle_stage --at <root> --repo-root <root>`.
- Error messages keep their wording where tests or callers match on it. One example: `no root .levers.yml at …` becomes `no root .levers.toml at …`; only the file name changes. (The reference tests check this by replacing `levers.yml` with `levers.toml` in expected output.)

## What changes

### File names and lookup

In any folder that can hold levers (the repo root or a package):

1. Use `<folder>/.config/levers.toml` if it exists,
2. else `<folder>/.levers.toml`.
3. If both exist, stop with an error naming both.

`.config/levers.toml` configures the folder that holds `.config`, so a package's role is the same in either place (as in the Python `.config/levers.yml` change).

When neither file exists but a `.levers.yml` or `.config/levers.yml` does, the "not found" error says so: `found <path>; levers now reads TOML — rewrite it as levers.toml`. The binary only checks whether the old file exists; it never reads it.

`init` writes `.levers.toml` unless the folder already uses `.config/levers.toml`. `init --at .config/levers.toml` starts one there.

### File format

As in the GameNight conversion, reviewed and accepted:

- `key = "value"` for text and `key = 1` for numbers. `on`/`off` are quoted.
- `mode = ""` means no active mode, since TOML has no empty value. `mode clear` writes `""`, and leaving the key out also means no mode.
- Plain lever keys come first; the `[modes.<name>]` and `[modes.<name>.overrides]` tables come at the end of the file. (In TOML every key after a `[table]` header belongs to that table.)
- Comments and section headers (`# --- Project context ---`) carry over unchanged.

### Schema and templates

- `schema.yml` becomes `schema.toml`. Mixed-type value lists such as `values = ["off", 1, 2, 3, "until_fixed"]` are valid in TOML 1.0.
- `templates/{single,root,package}.yml` become `.toml`.
- Both are built into the binary with `include_str!`, which removes today's step of following the install symlink to find them. A `build.rs` check fails the build if the schema doesn't parse or is inconsistent (categories, scopes, strictness lists that are subsets of `values`, stage-profile keys that exist).

### Output formats

- `get` / `merge-strictest`: the default full view becomes TOML, and the provenance header stays as `#` comment lines. `--format json` stays. `--format yaml` is removed.
- `list-enums --format`: `text` (default), `toml` and `json`. `yaml` is removed.
- A single `get <key>` prints the raw value: unchanged.

## Design

### Crates

| Need | Crate |
|---|---|
| Command line | `clap` (derive) |
| Reading and editing TOML with comments kept | `toml_edit` |
| Typed read of the built-in schema | `toml` + `serde` |
| JSON output, keys in order | `serde_json` (`preserve_order`) + `indexmap` |
| Raw terminal input for the editor | `crossterm` (keep the current hand-drawn screen; no `ratatui`) |
| Tests | `assert_cmd`, `predicates`, `tempfile`, `insta` (snapshots) |

Git: keep running the `git` command (`git -C <repo> …`) as today, rather than adding `git2` or `gix`.

### Module layout

```
Cargo.toml
build.rs              # check schema.toml at build time
schema.toml
templates/{single,root,package}.toml
src/main.rs           # clap command tree
src/schema.rs         # Schema: required/forbidden per role, stage profiles, depends_on, strictness
src/value.rs          # lever value: text or whole number; compared against the schema's enum
src/discovery.rs      # levers_file_in (.config first, both = error, old-YAML hint), package walk, repo root
src/doc.rs            # load a file into a toml_edit document + plain view; write one key in schema order
src/resolve.rs        # root+package merge, stage profile, disabled defaults, mode overlay
src/output.rs         # TOML/JSON output for get and merge-strictest; error formatting
src/audit.rs          # drift checks, workflow scanning, git signals
src/git.rs
src/tui/{keys,render,session}.rs
src/cmd/{validate,list_enums,get,set,init,mode,merge,detect,audit}.rs
tests/                # integration tests run the binary (assert_cmd)
```

### Writing in schema order

`set` on an existing key changes the value in place and keeps the key's comments. A new key goes right after the last key in the file that comes earlier in schema order (`_set_preserving_schema_order` today). The plain lever keys always render above the `[modes.*]` tables.

Check early whether `toml_edit` can insert at a position. If it can't, rebuild the root table's key/value order, moving each key's attached comments with it.

## Phases

Branch: `rust-rewrite`. Each phase ends with the Rust tests passing.

**0. Reference results (in Python) — done**
- Done: the `.config/levers.yml` lookup change is committed on `main` (a6327ba), and `TICKET-levers-in-config.md` is deleted.
- Done: `tests/reference/` holds 159 recorded cases across all commands. Its README describes the case format and how the Rust tests replay it.
- Record reference output from the Python version, in a format-neutral form so the Rust tests can assert the same results from TOML files:
  - `get --format json` full view: single repo, monorepo root, a package, a nested path, with a mode active, with stage defaults filled;
  - `merge-strictest --format json`;
  - `list-enums` (text);
  - the messages `validate` prints for each kind of error;
  - the warnings `audit` prints for each check;
  - `detect-packages`.

  Saved under `tests/reference/` as declarative cases (setup steps + command + result), so the Rust tests can rebuild each repo from TOML templates.

**1. Skeleton — done**
- Done: the Cargo project and the full `clap` command tree, with every command and option. Commands not yet ported exit 2 with "not implemented yet".
- Done: `schema.toml` and `templates/{single,root,package}.toml`, converted by script and checked to hold the same data, in the same key order, as the YAML originals. `build.rs` fails the build when the schema doesn't parse or is inconsistent (unknown category, strictness that isn't exactly the lever's values, a bad `depends_on`, a stage profile naming an unknown lever or value).
- Done: `src/schema.rs` and `src/value.rs` with unit tests.
- Done, ahead of Phase 2: `list-enums`, since it needs only the schema. `--format toml` prints `key = [values]` under `# Category` lines; `--format json` prints `{key: [values]}`.
- Done: `tests/reference.rs` replays `tests/reference/` against the binary. A case runs once every command it uses is listed in its `PORTED` constant; add each command there as it's ported. `LEVERS_REFERENCE_ALL=1 cargo test --test reference -- --nocapture` runs every case, to show what's left.

**2. Read-only commands — done**
- Done: `discovery.rs`, `doc.rs` (reading), `resolve.rs`, `output.rs`.
- Done: `validate` (one file, and the whole-tree walk with role inference), `get`, `merge-strictest`, `detect-packages`, and `mode` / `mode list`.
- Done: all 76 reference cases that use only these commands pass. The other `get` and `mode` cases run `levers set` or `mode set` in their setup, so the stage-profile and mode-overlay paths are first checked against Python in Phase 3.
- Done: `tests/cli.rs` covers what the reference can't: the TOML full view and its header, `--keys` order, the old-YAML hint, a text value for a numeric lever, TOML syntax errors, `list-enums --format toml|json`, and `--format yaml` being gone.
- Note: the full TOML view lists levers in schema order, then any keys the schema doesn't know; with `--keys`, in that list's order. JSON stays sorted by key, as in Python.

**3. Writing — done**
- Done: `doc.rs` writes top-level keys with `toml_edit`. An existing key keeps its comments and position. A new lever goes after the last lever before it in schema order; with none, it goes just above the file's first lever and takes over that lever's section comment. `mode` goes first. Plain keys always stay above the `[modes.*]` tables. Unit tests compare whole files.
- Done: `set <key> <value>`, `mode set` / `mode clear`, `init --no-interactive` (with `--at .config/levers.toml`, `--force`, the both-files refusal, and the package-role checks). Templates are built in.
- Done: a write that changes nothing leaves the file byte-for-byte alone. `tests/cli.rs` checks that `set` changes exactly one line of a real template, a new lever lands beside its schema neighbours, and `mode set` then `mode clear` restores the file.
- Done: 132 of 159 reference cases pass, including the stage-profile and mode-overlay `get` cases. The rest are `audit` (Phase 5) and the one known difference.

**4. Interactive editor — done**
- Done: `src/tui/` — `model.rs` (rows, cycling values, `depends_on` gating, the mode strip, the changes to save), `render.rs` (body, help block, status bar, with and without color), and `mod.rs` (the `crossterm` raw-mode session, restored on every exit path, and the `init` / `set` entry points). The model and drawing are pure and unit-tested.
- Done: checked by driving the binary through a pseudo-terminal with real key sequences: save, cancel with Esc and with `q`, `init` with a tweak, the mode overlay, and that the terminal is restored. Saving changes only the touched lines.
- Improvement over Python: the body scrolls to keep the focused row on screen. Python cut the body to the terminal's height, so rows below it couldn't be seen. A terminal that reports no size gets 80×24, as in Python.
- Not done: `insta` snapshots. Plain string assertions on the uncolored render cover the same ground without a new dependency.

**5. `audit` — done**
- Done: `src/cmd/audit.rs` — root and package checks, stage/override mismatch, the `ci_gate` workflow checks, the breadcrumb + pre-commit hook check, and the git author and tag signals. `git` is run as a command, as before.
- Decision taken (open decision 1): the workflow check parses `.github/workflows/*.yml` with `saphyr`, read-only. It is the only YAML levers reads, and only GitHub's files. `tests/cli.rs` covers a multi-line `if:` (which line matching would miss) and an unparseable workflow. Swapping to text matching would change only `workflow_gated_by_lever`.
- Done: 158 of 159 reference cases pass; the one skipped is the known difference, which `tests/cli.rs` covers. With every command ported, the harness no longer tracks which commands are ported, and the crate-wide `allow(dead_code)` is gone.

**6. Switch over — in-repo part done; the rest waits for merge**

Done on this branch:
- Deleted the Python script, `tests/*.py`, `tests/reference/record.py`, `schema.yml`, `templates/*.yml` and `.python-version`. The recorded cases stay as fixtures; `tests/reference/README.md` says how to maintain them by hand now.
- `install.sh` builds a release binary with cargo and copies it to `~/.local/bin/levers` (or `--prefix`). It replaces an earlier install (a levers binary, or the old script's symlink) and refuses any other file without `--force`. Tested in a temporary prefix for all four cases.
- Docs: `README.md` (install, TOML examples, a "Moving from `.levers.yml`" section), `CONTRIBUTING.md` (rewritten for Rust), `docs/spec.md` (format, location, modes, templates, validation, listing), `docs/drift.md`, `docs/reference.md`, `examples/README.md`.
- Examples: both git hooks look for `.levers.toml` or `.config/levers.toml`. The GitHub Actions workflow installs levers with `cargo install --git` and caches the binary. The Claude Code hooks match the TOML names, and now also catch a path ahead of the name (`apps/mobile/.levers.toml`), which the YAML pattern let through; both patterns were tested against sample commands and paths.
- `levers` with no arguments prints help, as the Python version did.

**Hazard:** the installed `levers` (`~/.local/bin/levers`) is a symlink to the Python script in this clone. While this branch is checked out here, or once `main` has the merge, that script is gone and `levers` fails everywhere until step 2. To review the branch without that, use a separate worktree (`git worktree add ../levers-rust rust-rewrite`).

After merge, in this order (each touches something outside this repo):
1. Before pulling the merge into this clone, save each repo's current view with the old levers: `levers get --format json --at <dir>` for the root and each package. That is the before-picture to compare against.
2. Pull, then install the binary: `bash install.sh` (it replaces the old symlink). From then on `levers` reads only TOML.
3. In the same sitting, rewrite each repo's levers file by hand as `.levers.toml` (or `.config/levers.toml` where the repo keeps tool settings there), following the GameNight conversion and the README's "Moving from `.levers.yml`" section. Check each with `levers validate`, and compare `levers get --format json` with the saved view.
   - `~/work/cronstruct/GameNight`, `~/work/cronstruct/DidYou`
   - `~/github/skills`, `~/github/thunderdome`
   - `~/work/tron` (root), plus `Clippy`, `Beacon`, `Wispy`, `Skeleton`, `MAIFocus`, `VibeMode`, `Packages/UI`, `Packages/Core`
   - `~/work/applan/artifacts/gamenight-pilot-app`, `~/work/applan/artifacts/reference-gamenight`
   - Leave `~/work/applan-reference-snapshots/*` alone; those are frozen copies.
4. Update your own Claude Code hooks (the ones that block reading `.levers.yml`) to the patterns in `examples/claude-code/settings.json`.
5. Update the pipeline and swift-rules tickets (their checks for whether the file exists) to the TOML names, and the `CLAUDE.md` pointers in other repos that name `.levers.yml`.
6. Any repo running the old `levers-audit.yml` workflow needs the new one from `examples/github-actions/`; the old one installs the Python script, which no longer exists.

## Decisions taken

1. **The `audit` check on GitHub workflows:** a read-only YAML parser (`saphyr`), used only for `.github/workflows/*.yml`, as recommended. It is the only YAML levers reads. Text matching instead would change only `workflow_gated_by_lever` in `src/cmd/audit.rs`.
2. **Distribution:** `install.sh` builds with cargo and copies the binary; `cargo install --git` also works (README). No prebuilt release binaries yet.
3. **Rust edition:** 2024, built and tested with Rust 1.92.

## Found along the way, not changed

- `docs/spec.md`'s schema tables and the README's "Concepts" list are missing `req_graders`, `spec_graders`, `settle_up` and `polish_parity_retry`, and the spec's resolution steps leave out the stage profile (root → package → stage profile → mode → disabled defaults). This drift predates the rewrite.
- The `validate` message "is not defined in `modes:`" is a YAML-ism kept so the recorded case matches. Changing it means editing that case.

## Risks

- **Exact output.** The TOML full view and the JSON output must match the Python results; the `tests/reference/` fixtures check this.
- **Help text will look different.** `typer`'s formatted `--help` won't match `clap`'s. No caller parses it.
- **Manual rewrite errors.** Each rewritten config is checked with `validate` and a before/after comparison of `get --format json`.
- **Rollout order.** Once installed, the Rust binary can't read the old `.levers.yml` files. Rewrite each repo's config in the same sitting as installing the binary, or keep the Python `levers` on PATH under another name until every repo is converted.
