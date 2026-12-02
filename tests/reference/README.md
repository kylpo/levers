# Reference results from the Python `levers`

These files record what the Python `levers` does, so the Rust rewrite can be checked against it (see `PLAN-rust-rewrite.md`, Phase 0). Each `<group>.json` holds cases for one command. A case builds a fresh repo, runs one command, and records the result.

`record.py` writes them; `record.py --check` re-runs every case and fails if anything differs. Both use the Python `levers` at the repo root, or `$LEVERS_BIN`. Delete `record.py` with the Python script at switch-over; the JSON files stay as the Rust tests' fixtures.

## A case

```json
{
  "name": "monorepo package override",
  "git": true,
  "setup": [ …steps… ],
  "cwd": "apps/mobile",
  "args": ["get", "--at", "apps/mobile", "--format", "json"],
  "exit": 0,
  "stdout_json": { … },
  "stderr": ""
}
```

- `git`: run `git init` in the new repo before setup. When `false` the folder is not a git repo.
- `cwd`: where the command runs, relative to the repo (created if missing).
- `stdout` holds the text output; `stdout_json` replaces it when the command was given `--format json` and succeeded. Compare `stdout_json` as parsed JSON, key order included.
- `stdin` is not a terminal (`/dev/null`).

## Setup steps, in order

| Step | Meaning |
|---|---|
| `{"template": "single"\|"root"\|"package", "at": DIR}` | Copy that template into `DIR`'s levers file (`DIR/.levers.yml`; in Rust, `DIR/.levers.toml`). |
| `{"levers": [ARGS…]}` | Run `levers ARGS…` in the repo root; it must exit 0. |
| `{"file_set": {"at": DIR, "key": K, "value": V}}` | Write `V` into `DIR`'s levers file without validation. `K` may be dotted (`modes.prototype.overrides.ci_gate`); missing tables are created, and a non-table in the way is replaced by one. `V` is text or a whole number; text stays text even when it looks like a number (`"2"`). |
| `{"file_del": {"at": DIR, "key": K}}` | Remove key `K` (dotted) from `DIR`'s levers file. |
| `{"move_to_config": DIR}` | Move `DIR`'s levers file into `DIR/.config/` (`levers.yml`; in Rust, `levers.toml`). |
| `{"copy_to_config": DIR}` | Copy it there, leaving both files. |
| `{"mkdir": PATH}` | Create a folder. |
| `{"write": {"path": PATH, "content": TEXT}}` | Write any other file, such as a GitHub workflow. |
| `{"pre_commit_hook": true}` | Install an executable `.git/hooks/pre-commit`. |
| `{"git": [ARGS…], "env": {…}}` | Run `git ARGS…` in the repo; `env` (optional) adds variables, such as old commit dates. |

Every git command and every `levers` run uses `GIT_CONFIG_NOSYSTEM=1` and the author and committer `Test User <test@example.com>`, unless a step's `env` overrides them.

## Normalized text

- The repo's temporary path appears as `<repo>`; the levers checkout's path as `<levers>`.
- A tag's age in `audit` appears as `(<N>d old)`.

## Replaying against the Rust binary

- **File names:** replace `levers.yml` with `levers.toml` in every `args` entry and in the expected `stdout` and `stderr` before comparing. That turns `.levers.yml` into `.levers.toml` and `.config/levers.yml` into `.config/levers.toml`, in both the commands and the messages.
- **Expected differences:** the `mode` case "no modes block" points at `<levers>/templates/single.yml`. The Rust binary builds its templates in, so that hint will change; update the case when it does.
- **Not recorded:** the default YAML full view of `get` and `merge-strictest` (Rust prints TOML there), `--format yaml`, `--help` text, the interactive editor, and file contents after a write. Those get their own Rust tests.
