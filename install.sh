#!/usr/bin/env bash
# install.sh — build the `levers` binary and put it on PATH.
#
# Usage:
#   bash install.sh                    # installs into ~/.local/bin
#   bash install.sh --prefix <dir>     # installs into <dir>
#   bash install.sh --force            # overwrite a file at the target that isn't levers
#
# Builds a release binary with cargo and copies it to <prefix>/levers.
# After `git pull`, run it again to pick up changes.

set -euo pipefail

PREFIX="${HOME}/.local/bin"
FORCE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)
            if [[ -z "${2:-}" ]]; then
                echo "error: --prefix requires a directory" >&2
                exit 2
            fi
            PREFIX="$2"; shift 2 ;;
        --force)
            FORCE=1; shift ;;
        -h|--help)
            sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            exit 2 ;;
    esac
done

REPO_DIR="$(cd "$(dirname "$0")" && pwd)"
TARGET="${PREFIX}/levers"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: \`cargo\` not found on PATH — install Rust: https://rustup.rs" >&2
    exit 2
fi

cargo build --release --locked --manifest-path "${REPO_DIR}/Cargo.toml"
BUILT="${REPO_DIR}/target/release/levers"

mkdir -p "$PREFIX"

# Replace an earlier install (a levers binary, or the old script's symlink)
# without asking; anything else needs --force.
if [[ -e "$TARGET" || -L "$TARGET" ]]; then
    if [[ -L "$TARGET" ]]; then
        echo "info: replacing symlink $TARGET (was → $(readlink "$TARGET"))"
    elif "$TARGET" --version 2>/dev/null | grep -q '^levers '; then
        :
    elif [[ "$FORCE" -eq 1 ]]; then
        echo "info: --force given; replacing $TARGET"
    else
        echo "error: $TARGET exists and isn't levers. Pass --force to overwrite." >&2
        exit 1
    fi
    rm -f "$TARGET"
fi

cp "$BUILT" "$TARGET"
chmod 755 "$TARGET"
echo "ok: installed $("$TARGET" --version) at $TARGET"

case ":$PATH:" in
    *":$PREFIX:"*) ;;
    *)
        echo "note: $PREFIX is not on your PATH. Add to your shell rc:"
        echo "      export PATH=\"$PREFIX:\$PATH\""
        ;;
esac
