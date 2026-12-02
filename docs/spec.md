# `.levers.toml` — format specification

Defines the format, schema, and ownership of `.levers.toml` — a per-project living config that declares the policy-level shape of a development pipeline in a form both humans and tools can read reliably.

Companion reference: [reference.md](./reference.md) enumerates the full tradeoff space behind each lever. This spec is the *encoding* — `reference.md` is the *rationale*.

## Purpose

Tools and skills route behavior based on project policy: "do migration planning apply?", "wait for CI before merge?", "must `main` be always-deployable?". Encoding those answers in a checked-in file gets you:

1. Consistent, unambiguous answers without re-asking.
2. Lever transitions become explicit, git-diffable events.
3. One place to reason about "how does this project actually work?"

## What it is not

- **Not a product description** — that's `PRODUCT.md`.
- **Not a how-to guide for agents** — that's `CLAUDE.md`.
- **Not a decision log** — `.levers.toml` captures the *current value*; the *why* of a lever choice goes in the commit message that flips it.
- **Not aspirational** — declare what is true today, not what will be true after the next milestone. Update on transition, not before.
- **Not a superset of [reference.md](./reference.md)** — only includes levers that route tool behavior and can't be inferred. Observable levers (greenfield/brownfield, contributor count) stay inferred by the consumers that care.

## Format: flat TOML

```toml
# .levers.toml
lifecycle_stage = "pre_launch"
team_mode = "solo"
ci_gate = "gates_merge"
ac_graders = 1
# ...
```

One key per declared lever; the value is a strict enum value. Text values are quoted; levers whose values are whole numbers (`ac_graders`, the numeric steps of `ci_retry`) take them bare, and the type must match: `ac_graders = "1"` fails validation. No nesting apart from the `[modes]` tables (see [Modes](#modes)), no prose body — rationale belongs in the commit message. The file is TOML so any TOML parser reads it without custom code.

Comments and key order are preserved when written via `levers set` / `levers init` / `levers mode` (which edit the file in place with `toml_edit`), so users can keep notes above keys without the tool stomping them. A lever the file doesn't have yet is written beside its neighbours in schema order.

Earlier versions used YAML (`.levers.yml`). levers no longer reads it, and says so when it finds one; see the README for rewriting a file by hand.

## Location

`.levers.toml` lives at the repo root. In a monorepo, the root file is still there, plus one `.levers.toml` per package directory (`apps/mobile/.levers.toml`, `packages/shared/.levers.toml`, etc.).

Any of those folders may keep the file at `.config/levers.toml` instead, beside its other per-tool settings. Wherever levers looks for a folder's file, it uses `<folder>/.config/levers.toml` if that exists, else `<folder>/.levers.toml`. The `.config/levers.toml` file configures the folder that holds `.config`, not `.config` itself, so a package's role is the same in either place. A folder holding both files is an error naming both: keep one. `levers init` writes `.levers.toml` unless the folder already uses `.config/levers.toml`; `levers init --at .config/levers.toml` starts one there.

Everywhere else this spec says `.levers.toml`, read "the folder's levers file, in either place."

## Ownership

**Human-maintained. Tools should not write to it without explicit instruction.** This is deliberate: a tool that routes on `.levers.toml` values shouldn't also be able to flip them silently. Same rule as `CLAUDE.md`.

`levers set` / `levers init` are explicit, user-invoked writes — fine. Anything else (a skill auto-mutating values based on observed state) is not.

Update triggers:

- **Project bootstrap** — `levers init` walks the user through the lever set and writes the initial file.
- **Lifecycle transitions** — launch day, team growth from 1 to 3, compliance event, platform pivot.
- **Deliberate pipeline reshape** — user explicitly changes how they want the pipeline to run.

Every lever flip says why in the commit message that makes it. Without that rationale trail, future-you won't know whether the flip was intentional or accidental.

## Schema

All keys required for their role (single / root / package) unless noted. Values are strict enums — unknown values fail validation. A project that doesn't have a confident answer should pick the closest enum and say why in the commit message that sets it.

Source of truth: [`schema.toml`](../schema.toml), built into the `levers` binary. The tables below are kept in sync by hand; if they drift, `schema.toml` wins.

Every lever has a **scope** attribute — one of `repo`, `package`, or `either`:

- **`repo`** — declared only at the root `.levers.toml`. These describe how humans and tools operate on the whole repo (team shape, collaboration rules, branch model). Declaring a `repo`-scoped key at a package fails validation.
- **`package`** — declared only at per-package `.levers.toml` files in monorepos. These describe properties that vary per deliverable (lifecycle stage, release model, versioning). Declaring a `package`-scoped key at root fails validation. In a single-repo setup, the repo *is* the only package, and `package`-scoped keys are declared at the root file (validated under `--role single`).
- **`either`** — may be declared at root with a project-wide default, and optionally overridden per-package. A supported scope for levers that often apply repo-wide but sometimes need local override. **No lever currently uses `either`** — per-package overrides were judged not worth the overhead. The mechanism remains available for reintroducing an overridable lever later.

See [Monorepo layout](#monorepo-layout) for how these resolve via `levers get`.

### Project context

| Key | Scope | Values |
|---|---|---|
| `repo_layout` | `repo` | `single` \| `monorepo` |
| `lifecycle_stage` | `package` | `prototype` \| `pre_launch` \| `post_launch` \| `mature` |
| `team_mode` | `repo` | `solo` \| `small_team` \| `large_team` |
| `review_cadence` | `repo` | `sync` \| `async` |

### Planning & intake

| Key | Scope | Values |
|---|---|---|
| `planning_horizon` | `repo` | `big_bang` \| `phased` \| `just_in_time` |
| `bug_intake` | `repo` | `manual` \| `funneled` |
| `ac_validation` | `repo` | `off` \| `on` |

### Testing & QA

| Key | Scope | Values |
|---|---|---|
| `test_automation` | `package` | `off` \| `on` |
| `test_coverage` | `package` | `off` \| `on` (enabled only when `test_automation = "on"`; otherwise reads as `off`) |
| `manual_qa_capture` | `repo` | `off` \| `on` |
| `verification_strategy` | `repo` | `none` \| `per_ticket` \| `per_feature` \| `per_epic` |

### Verification

| Key | Scope | Values |
|---|---|---|
| `ac_graders` | `repo` | `1` \| `2` \| `3` \| `4` \| `5` |

### Automation

| Key | Scope | Values |
|---|---|---|
| `code_review` | `repo` | `none` \| `advisory` \| `apply` |
| `code_review_concurrency` | `repo` | `series` \| `parallel` |
| `ci_gate` | `repo` | `none` \| `advisory` \| `gates_merge` |
| `ci_retry` | `repo` | `off` \| `1` \| `2` \| `3` \| `until_fixed` (enabled only when `ci_gate = "gates_merge"`; otherwise reads as `off`) |

### Version control & PRs

| Key | Scope | Values |
|---|---|---|
| `branch_strategy` | `repo` | `trunk_based` \| `gitflow` \| `feature_branches_plus_trunk` |
| `pr_merge_method` | `repo` | `merge` \| `squash` \| `rebase` |
| `risk_classification` | `repo` | `off` \| `on` |
| `ticket_claim` | `repo` | `comment` \| `empty_pr` |
| `workspace_isolation` | `repo` | `worktree` \| `branch` \| `none` |

### Release & versioning

| Key | Scope | Values |
|---|---|---|
| `release_model` | `package` | `continuous` \| `batched_timeline` \| `batched_feature_scoped` \| `release_branch` |
| `release_cadence` | `package` | `on_demand` \| `weekly` \| `biweekly` \| `monthly` \| `milestone` |
| `versioning` | `package` | `semver` \| `calver` \| `adhoc` |
| `changelog_style` | `package` | `commit_log` \| `curated` |

### Agent behavior

| Key | Scope | Values |
|---|---|---|
| `agent_breadcrumb_commits` | `repo` | `off` \| `on` |
| `agent_breadcrumb_comments` | `repo` | `off` \| `on` |
| `agent_auto_merge` | `repo` | `off` \| `low_risk_only` \| `on` |
| `agent_retro` | `repo` | `off` \| `on` |

### Documentation

| Key | Scope | Values |
|---|---|---|
| `doc_sync` | `repo` | `none` \| `advisory` \| `apply` |

### Scope summary

| Scope | Keys |
|---|---|
| `repo` | `repo_layout`, `team_mode`, `review_cadence`, `planning_horizon`, `bug_intake`, `ac_validation`, `manual_qa_capture`, `verification_strategy`, `ac_graders`, `code_review`, `code_review_concurrency`, `ci_gate`, `ci_retry`, `branch_strategy`, `pr_merge_method`, `risk_classification`, `ticket_claim`, `workspace_isolation`, `agent_breadcrumb_commits`, `agent_breadcrumb_comments`, `agent_auto_merge`, `agent_retro`, `doc_sync` |
| `package` | `lifecycle_stage`, `release_model`, `release_cadence`, `versioning`, `changelog_style`, `test_automation`, `test_coverage` |
| `either` | _(none — supported but unused; see scope notes above)_ |

## Monorepo layout

A monorepo has a root `.levers.toml` plus one `.levers.toml` per package. A single-repo setup carries everything in the root file (`repo` + `package` + `either`).

**Validator roles:**

- `levers validate --role root` — requires all `repo`-scoped keys; rejects `package`-scoped keys; accepts `either` with defaults.
- `levers validate --role package` — requires all `package`-scoped keys; rejects `repo`-scoped keys; accepts `either` as overrides.
- `levers validate --role single` (default) — requires all `repo` + all `package` keys in one file; `either` keys carry defaults.

**Effective values at a path** — consumer tools call:

```bash
levers get <key> --at <path>             # single raw value (no fences)
levers get --at <path>                   # full merged view, TOML with provenance header
levers get --at <path> --format json     # the same view as JSON, keys sorted
levers get --at <path> --keys k1,k2      # narrow to a key list
```

Which:

1. Loads the root levers file (`.config/levers.toml` or `.levers.toml` — see [Location](#location)).
2. Finds the nearest-ancestor package levers file (stopping at repo root; excluding root itself).
3. Merges: start with root; overlay package. `either` values override; `package` keys live only in the package file; `repo` keys only at root.
4. Overlays the active **mode** (if any — see [Modes](#modes)).
5. Narrows to the requested key list (if any) and emits TOML, JSON, or a single raw value.

Consumers never traverse or merge themselves. The key list passed to `levers get` serves as an auditable declaration of which levers drive the consumer's behavior.

Reads are always inheritance-aware. Writes (`levers set`) are file-local: writes are explicit about *which* file changes; reads always return the value a consumer at that path would see.

**Cross-package changes** — when a ticket or commit touches files in multiple packages, use `levers detect-packages <paths...>` to enumerate the affected packages. Prefer per-package splitting; when a merged view is unavoidable (e.g., unattended automation), `levers merge-strictest <paths...>` returns the strictest value per lever per the rules below.

**Single-repo fallback** — on a repo that has no per-package `.levers.toml` files, `levers get` returns the root values unchanged. Adoption is package-by-package — a half-configured monorepo still works.

### Strictest-wins merge

When `levers merge-strictest` is called with paths spanning multiple packages, each lever's value is chosen by the rule below. The orderings reflect "which answer is safest if applied to the whole change set." For ties, the leftmost value in the table wins.

| Lever | Strictness order (strictest → loosest) |
|---|---|
| `agent_auto_merge` | `off` → `low_risk_only` → `on` |
| `agent_breadcrumb_commits` | `on` → `off` |
| `agent_breadcrumb_comments` | `on` → `off` |
| `agent_retro` | `on` → `off` |
| `ac_validation` | `on` → `off` |
| `ac_graders` | `5` → `4` → `3` → `2` → `1` |
| `ci_gate` | `gates_merge` → `advisory` → `none` |
| `ci_retry` | `off` → `1` → `2` → `3` → `until_fixed` |
| `test_automation` | `on` → `off` |
| `test_coverage` | `on` → `off` |
| `verification_strategy` | `per_ticket` → `per_feature` → `per_epic` → `none` |
| `lifecycle_stage` | `mature` → `post_launch` → `pre_launch` → `prototype` |
| `manual_qa_capture` | `on` → `off` |
| `release_model` | `release_branch` → `batched_timeline` → `batched_feature_scoped` → `continuous` |
| `planning_horizon` | `big_bang` → `phased` → `just_in_time` |
| `doc_sync` | `apply` → `advisory` → `none` |
| `code_review` | `apply` → `advisory` → `none` |
| `code_review_concurrency` | `series` → `parallel` |
| `pr_merge_method` | `merge` → `rebase` → `squash` |

Levers not in the table (e.g., `versioning`, `release_cadence`) are not meaningfully comparable for strictness — `levers merge-strictest` fails with an error if asked to merge them across packages with diverging values, forcing the human to pick or split.

When all paths agree on a value, the strictness check is bypassed even for levers without a strictness order.

## Modes

A **mode** is a named, temporary overlay on `.levers.toml`. Activating one shifts the values `levers get` returns without editing the underlying lever lines; clearing it restores the declared truth. Use case: flip into `prototype` for a throwaway spike, then clear when done.

### Storage

Two reserved top-level keys in the root `.levers.toml`:

```toml
# .levers.toml
mode = "prototype"       # active mode name; "" or absent = no mode

# ...declared lever values, as usual...
lifecycle_stage = "pre_launch"

# Mode definitions (project-owned data). Tables come after the plain keys:
# in TOML, every key after a [table] header belongs to that table.
[modes.prototype]
label = "Prototype"
description = "Throwaway / spike work — testing & review off."

[modes.prototype.overrides]
ci_gate = "none"
code_review = "none"
doc_sync = "none"
# ...
```

Both keys are **root-only** — declaring them in a per-package `.levers.toml` fails validation. (Modes are a session-wide overlay; a per-package mode would create resolution ambiguity.) The flat-value rule for lever entries still applies; `mode` and `[modes]` are reserved schema-level keys, not lever values.

### Built-in vs project-owned

There is no built-in mode registry. Modes are project data: `levers init` seeds `prototype` / `greenfield` / `brownfield` into the new file, and from that point on the project owns the block — rename, edit, delete, or add modes freely. The tool only validates *shape*:

- Required fields: `overrides`.
- Optional fields: `label`, `description`. Unknown fields are validation errors.
- Every override key must be a known non-reserved lever; every override value must be in that lever's enum.

Source of truth for the shape lives in [`schema.toml`](../schema.toml) under `[mode_schema]`.

### Resolution

`levers get` applies the overlay between the package merge and the disabled-default pass: root → package → **mode overlay** → `disabled_defaults`. The reserved `mode` / `modes` keys are stripped from the emitted view (they're plumbing, not levers). The provenance header gains a `# Mode:` line; `--no-mode` bypasses the overlay for inspection.

For the single-value form, `levers get <key>` emits a one-line **stderr** note when a mode is masking the declared value (so piped stdout stays clean):

```bash
$ levers get ci_gate
none
note: ci_gate=none from mode 'prototype' (declared: gates_merge)
```

### CLI

```bash
levers mode                       # show active mode + overrides applied
levers mode set <name>            # activate (writes `mode = "<name>"` to root)
levers mode clear                 # deactivate (writes `mode = ""`)
levers mode list                  # enumerate modes defined in this project
levers get [...] --no-mode        # bypass the overlay
```

`levers set` (no args, interactive TUI) gains a mode row at the top of the editor; ←/→ cycles through `(none)` plus each defined mode; affected lever rows show the overlay value live as you cycle.

### Migration

Projects predating modes won't have `[modes]` tables. Copy the default tables from [`templates/single.toml`](../templates/single.toml) (or [`templates/root.toml`](../templates/root.toml) for monorepo root files) to the end of your `.levers.toml`. There is no automated migration command.

## Templates

Three starters depending on the repo shape, built into the binary:

- [`templates/single.toml`](../templates/single.toml) — **single-repo projects.** All keys in one file. `levers init` (default `--role single`) copies this.
- [`templates/root.toml`](../templates/root.toml) — **monorepo root.** All `repo` keys (every operational lever). `levers init --role root` copies this.
- [`templates/package.toml`](../templates/package.toml) — **per-package in a monorepo.** `package` keys only (lifecycle, release, versioning). `levers init --role package --at <path>` copies this once per detected package.

## Drift detection

Some levers are partially observable from the repo — `levers audit` compares declared vs observed state and surfaces inconsistencies. Failing the check doesn't block work; it flags a stale declaration for human attention.

See [drift.md](./drift.md) for the full check list. Run on demand:

```bash
levers audit                  # root + every nested package
levers audit --root           # only the root file
levers audit --package <dir>  # only that package
levers audit --strict         # exit non-zero on any warning (for CI)
```

## Validation

```bash
levers validate                                  # default role=single
levers validate --role root                      # monorepo root
levers validate --role package apps/mobile/.levers.toml
```

- Parses the TOML (fails on malformed input).
- Checks every required key is present for the role.
- Checks every value is in the allowed enum.
- Checks no forbidden-for-role keys appear (e.g., `package`-scoped keys in `--role root`).
- Emits actionable error messages.

The allowed-enum data lives in [`schema.toml`](../schema.toml) — canonical source of truth for both `validate` and `list-enums`.

## Listing the schema

`levers list-enums` reads the built-in schema and emits the allowed enum values, grouped by category, with scope annotations. Useful when interviewing a user about lever choices or scripting a prompt.

```bash
levers list-enums                       # all keys, grouped by category
levers list-enums --key ci_gate         # one key
levers list-enums --role root           # filter to keys valid at root
levers list-enums --format toml         # `key = ["v1", "v2"]` lines
levers list-enums --format json         # `{"key": ["v1", "v2"]}`
```

The self-consistency guarantee — every value emitted for every key validates under `levers validate` — is a hard property of the schema-driven design (same source).

---

## FAQ

### Why does the active mode live in `.levers.toml` instead of a sidecar file?

Two reasons. **Single source of truth** — every per-project knob this tool reads lives in one file, which keeps the discovery story (one file, one schema, one validator) clean. **Visibility** — a mode flip is a normal git-tracked diff, which is exactly the same surface that lifts mode policy out of "invisible local state" and into "we deliberately are in prototype mode right now." A `~/.leversrc`-style user-global file was considered and rejected for the inverse reason: it would silently let one teammate's checkout behave differently from another's, which is precisely the failure mode `.levers.toml` exists to prevent.

### Why a separate `.levers.toml` instead of folding into `CLAUDE.md`?

`CLAUDE.md` is auto-loaded by Claude Code at session start, which is convenient. But it's also explicitly "agent conventions, kept small — no product detail." Project policy levers aren't agent conventions; folding them in blows past the discipline that keeps `CLAUDE.md` useful.

The decisive points:

- **Parseability.** `.levers.toml` validates cleanly with a static enum list. Lever values embedded in free-form `CLAUDE.md` prose would require LLM parsing — no reliable `validate`, no reliable drift detection.
- **Invisible dependencies.** A tool that reads `.levers.toml` declares that dependency explicitly. A tool that "reads `CLAUDE.md` because it's always loaded" has an implicit dependency that's harder to audit and change.
- **Mixed update cadences.** Coding conventions are stable; lever values flip on lifecycle transitions. One file with two cadences muddies git history and the rationale its commit messages carry.
- **Accidental flips.** A human editing `CLAUDE.md` for a convention tweak can inadvertently touch a lever line. Separate files isolate the risk.

`CLAUDE.md` can carry a one-line pointer ("Policy levers are in `.levers.toml`") so agents discover the dependency without bloating `CLAUDE.md` or losing the validator.

### Why isn't this just prose in a doc?

`.levers.toml` captures the *current value* of each lever; the *why* of a choice — its context, options and consequences — goes in the commit message that flips it. Deriving the current state from prose or history would mean scanning for the latest statement per lever — fragile and slow.

### Why strict enums instead of free-form strings?

Strict enums let a tool branch on values (`case`-friendly), catch typos at validation time, and produce useful error messages. Free-form strings push interpretation into each consumer, leading to inconsistent handling (`"pre_launch"` vs `"pre-launch"` vs `"Pre-Launch"`).

The cost of enum rigidity — real projects that don't fit — is handled by the commit message that sets the closest value, where the exception is explained. Widen the enum only when a third project hits the same wall.

### What happens when an enum doesn't fit a project?

Pick the closest value and explain the deviation in the commit message that sets it. The validator's enum list is the "paved road"; the commit message is the escape valve.

### Does every project need `.levers.toml`?

Yes, any project that consumer tools touch should have one. The defaults are chosen so that a solo greenfield prototype can accept them wholesale without meaningful thought — the file exists to lock in the assumptions, not to force decisions that aren't needed yet. Projects that opt out of the tooling entirely don't need it.

### Can a tool write to `.levers.toml`?

Only via explicit user invocation (`levers set`, `levers init`). Same rule as `CLAUDE.md`: a tool that routes on lever values shouldn't also flip them autonomously — the resulting feedback loop ("tool decides to change policy so its own behavior changes") is dangerous. Tools surface drift via `levers audit`; humans decide what to update.

### What if I have a prose body in an old `LEVERS.md` file?

Migrate the format by hand: the keys/values move to `.levers.toml`, and the rationale prose goes in the migration commit's message (one paragraph per non-default choice). The new format deliberately drops the prose body — the rationale belongs in git history, beside the change it explains, not duplicated in the file.
