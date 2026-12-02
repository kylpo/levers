# levers

> Feature flags for your tools and agent skills

A small file format and CLI for encoding the *policy-level shape* of a software project — the answers to "do we wait for CI?", "must `main` be always-deployable?", "is `agent_auto_merge` allowed here?" — in a checked-in file that tools and humans can both read reliably.

```toml
# .levers.toml
lifecycle_stage = "pre_launch"
team_mode = "solo"
ci_gate = "gates_merge"
release_model = "continuous"
# ...
```

## Why

Tools and skills route behavior on project policy. Without a canonical encoding those answers get either hardcoded (defaults), re-derived from repo state each invocation, or re-asked of the user. Each option is worse than the others.

`.levers.toml` makes policy:

- **Explicit** — declared, not inferred.
- **Auditable** — git-diffable transitions, each flip's reason in the commit message that makes it.
- **Machine-readable** — strict enums; one parser, no fences, no LLMs.

## Install

```bash
git clone https://github.com/kylpo/levers ~/github/levers
bash ~/github/levers/install.sh
```

This builds a release binary with `cargo` and copies it to `~/.local/bin/levers`. Use `--prefix <dir>` to install elsewhere. After `git pull`, run `install.sh` again to pick up changes.

Or install straight from GitHub without a clone:

```bash
cargo install --locked --git https://github.com/kylpo/levers levers
```

Requirements: a Rust toolchain ([rustup](https://rustup.rs)) to build, and `git` on `PATH` for `levers audit`. The binary carries its schema and templates; nothing else is needed at runtime.

## Quickstart

```bash
# Bootstrap a new project
cd my-project
levers init                                  # interactive editor seeded from the template
levers init --no-interactive                 # or write the template verbatim
levers validate                              # confirm the schema is satisfied

# Read / write
levers get ci_gate                           # → none
levers set                                   # interactive editor over the whole file
levers set ci_gate gates_merge               # or set one key directly (preserves comments)
levers get ci_gate                           # → gates_merge

# Listing the schema (for prompts, interviews, scripting)
levers list-enums                            # all keys, grouped by category
levers list-enums --key ci_gate              # one key
levers list-enums --role root --format json  # filter + machine-readable (or --format toml)

# Drift detection
levers audit                                 # warn on declared-vs-observed mismatch
levers audit --strict                        # exit 1 on any warning (for CI)
```

The interactive editor (`levers init`, `levers set` with no args) binds: ↑/↓ to select a row, ←/→ to cycle the selected lever through its enum, ENTER to save, ESC, `q` or Ctrl-C to cancel. Comments and ordering survive round-trips. When stdin isn't a TTY, `init` falls back to writing the template verbatim and `set` requires `<key> <value>`.

## Monorepos

A monorepo has a root `.levers.toml` plus one `.levers.toml` per package. Any of these folders can keep the file at `.config/levers.toml` instead; levers prefers that path and treats a folder holding both as an error. Start one there with `levers init --at .config/levers.toml`. Every operational lever is repo-wide and lives at root (`team_mode`, `branch_strategy`, `ci_gate`, …); only package-scoped levers (`lifecycle_stage`, `release_model`) live in each package. (The `either` scope — a root default with optional per-package override — is still supported but currently unused.)

```bash
levers init --role root                       # root file (repo-wide policy)
levers init --role package --at apps/mobile   # per-package file (one per deliverable)

# Effective value(s) at any path (root + nearest-ancestor package, merged)
levers get ci_gate --at apps/mobile/src       # single raw value
levers get --at apps/mobile/src               # all keys, TOML with provenance header (--format json for JSON)

# Cross-package change set
levers detect-packages apps/mobile/x.swift packages/shared/y.swift
# apps/mobile
# packages/shared

# Cross-package merge for unattended automation (strictest value wins per lever)
levers merge-strictest apps/mobile packages/shared --keys ci_gate,agent_auto_merge
```

Full mechanics in [docs/spec.md](./docs/spec.md).

## Concepts

The lever set is small (~27 keys) and chosen to cover policy that **can't be reliably inferred from the repo**. Each key has a strict enum of allowed values, a *scope* (`repo`, `package`, or `either`), and for the values that admit a "strictest" answer, a strictness ordering used for cross-package merges.

- **Project context** — `repo_layout`, `lifecycle_stage`, `team_mode`, `review_cadence`
- **Planning & intake** — `planning_horizon`, `bug_intake`, `ac_validation`
- **Testing & QA** — `test_automation`, `test_coverage`, `manual_qa_capture`, `verification_strategy`
- **Verification** — `ac_graders`
- **Automation** — `code_review`, `code_review_concurrency`, `ci_gate`, `ci_retry`
- **Version control & PRs** — `branch_strategy`, `pr_merge_method`, `risk_classification`, `ticket_claim`, `workspace_isolation`
- **Release & versioning** — `release_model`, `release_cadence`, `versioning`, `changelog_style`
- **Agent behavior** — `agent_breadcrumb_commits`, `agent_breadcrumb_comments`, `agent_auto_merge`, `agent_retro`
- **Documentation** — `doc_sync`

Schema tables with every enum value: [docs/spec.md § Schema](./docs/spec.md#schema). The full tradeoff space behind each lever (when to pick which value, and why): [docs/reference.md](./docs/reference.md).

## Drift detection

`levers audit` compares declared values against observable repo signals (git authors, tags, GitHub workflows) and emits warnings when they disagree. Drift is a human-attention signal, not a blocker — exit code is 0 even on warnings unless `--strict` is set.

```
⚠ drift (apps/mobile): declared `release_model: continuous` but
  `release_cadence: milestone` — these contradict.
```

The check list: [docs/drift.md](./docs/drift.md). Drop-in git hooks and a GitHub Actions workflow that wire `audit` into pre-commit / pre-push / CI: [examples/](./examples/).

## FAQ

<details>
<summary>When is <code>levers merge-strictest</code> used?</summary>

Rare, specialized — it's the cross-cutting fallback when a change set spans multiple packages **and** the consumer can't process per-package.

Concrete shape:

- A PR touches files in `apps/mobile` and `packages/shared`. The auto-merge gate has to make **one** decision for the whole PR — it can't merge mobile but block shared.
- The gate calls `levers merge-strictest apps/mobile packages/shared --keys agent_auto_merge` and gets the strictest value across the two (`off` beats `low_risk_only` beats `on`).
- Same shape for unattended CI gates, batch operations, anything that produces a single yes/no over a multi-package diff.

The spec calls per-package splitting the preferred path — let each package decide for its own files. `merge-strictest` is the safety valve when splitting isn't possible.

So it's:

- Not a daily human command — humans run `levers get`.
- Called by CI/hooks/agents on cross-package change sets.
- Errors loudly on levers without a strictness order (forces the human to split or pick).

</details>

## Moving from `.levers.yml`

Earlier versions of levers read YAML. This version reads only TOML, and says so when it finds an old `.levers.yml` or `.config/levers.yml`. Rewrite the file as `.levers.toml` (or `.config/levers.toml`) by hand:

- `key: value` becomes `key = "value"`; whole numbers stay bare (`ac_graders = 1`).
- An empty `mode:` becomes `mode = ""`.
- The `modes:` block becomes `[modes.<name>]` and `[modes.<name>.overrides]` tables, and moves to the end of the file: in TOML every key after a table header belongs to that table.
- Comments carry over unchanged.

The templates in [templates/](./templates/) show the result. Check it with `levers validate`, and compare `levers get --format json` before and after.

## Documentation

- [docs/spec.md](./docs/spec.md) — levers file format, schema, monorepo resolution, validation, FAQ.
- [docs/reference.md](./docs/reference.md) — full pipeline-lever tradeoff space (the *rationale* behind every lever).
- [docs/drift.md](./docs/drift.md) — what `levers audit` checks, when each check fires, what to do about it.
- [schema.toml](./schema.toml) — single source of truth for keys, scopes, allowed values, and strictness orderings. Built into the binary.

## License

MIT. See [LICENSE](./LICENSE).
