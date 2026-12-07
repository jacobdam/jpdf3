#!/usr/bin/env bash
# Tests the Cargo source check this proposal adds to codex-review.sh before its networked
# `cargo fetch` (audit 0004 AS.3, #193), by running the whole script with codex and cargo stubbed
# (ops/protected-tests/codex-review-isolation/wired.sh).
#   ops/protected-tests/codex-fetch-sources/test.sh <codex-review.sh>   (or cargo xtask protected-tests)
# Run from the repository root. Works in a `mktemp -d` directory (wired.sh says why), removed at exit.
set -u
[[ $# -eq 1 && -f "$1" ]] || { echo "usage: $0 <path to patched codex-review.sh>" >&2; exit 2; }
REPO="$(pwd -P)"
[[ -f "$REPO/rust-toolchain.toml" ]] || { echo "run from the repository root" >&2; exit 2; }
. "$REPO/ops/protected-tests/codex-review-isolation/wired.sh" || exit 2
wired_init "$1" || { echo "wired_init failed" >&2; exit 2; }
trap wired_cleanup EXIT
pass=0; failn=0
ok() { if "$@"; then pass=$((pass+1)); else failn=$((failn+1)); echo "FAIL: $*"; fi; }
REFUSED="$(printf 'unavailable\ta Cargo source other than crates.io (or no Cargo.lock)')"

# accepted <name> [cmd...]: the fixture changed by cmd runs, and the fetch runs with git's
# transports refused through git's CLI.
accepted() {
  local n="$1"; shift
  wired_repo "$n" "$@" || return 1
  wired_run "$n" ok
  [[ "$(wired_status "$n")" == "$(printf 'ok\t')" && "$(cat "$FH/cargo.calls")" == "fetch --locked -q" ]] \
    && grep -qx GIT_ALLOW_PROTOCOL=jpdf-none "$FH/cargo.env" \
    && grep -qx CARGO_NET_GIT_FETCH_WITH_CLI=true "$FH/cargo.env" \
    && ! grep -q '^GIT_ALLOW_PROTOCOL=' "$FH/codex.env"
}
# refused <name> [cmd...]: the fixture changed by cmd is refused before cargo or codex runs.
refused() {
  local n="$1"; shift
  wired_repo "$n" "$@" || return 1
  wired_run "$n" ok
  [[ "$(wired_status "$n")" == "$REFUSED" && ! -e "$FH/cargo.calls" && ! -e "$FH/codex.argv" ]]
}
BS="$(printf '\134')"   # a backslash, built here so no tool turns the escape into its character
put() { mkdir -p "$(dirname "$1")" && printf '%s\n' "$2" >> "$1"; }   # put <file> <line>: append
lock() { sed -i '' "$1" Cargo.lock; }                                  # lock <sed script>

# Accepted: the fixture as it is; this repository's own manifests and lockfile, every one of them.
ok accepted plain
copy_repo() {
  local f
  while IFS= read -r f; do mkdir -p "$(dirname "$f")" && cat "$REPO/$f" > "$f" || return 1
  done < <(git -C "$REPO" ls-files | grep -E '(^|/)Cargo\.(toml|lock)$')
}
ok accepted ours copy_repo
# A word that only contains a key, a URL in a value that isn't a source, a version with build metadata.
ok accepted words put Cargo.toml 'repository = "https://github.com/x/y"'
ok accepted meta lock 's/^version = "1.0.0"$/version = "1.0.0+wasi-0.2"/'

# Refused, Cargo.lock: a git source, another registry, a sparse index, no lockfile, an escape, an
# inline table, a spaced or quoted source key, a URL outside a source line.
ok refused lgit lock 's|^source = .*|source = "git+https://example.invalid/a.git#0000"|'
ok refused lreg lock 's|crates.io-index"$|crates.io-index2"|'
ok refused lsparse lock 's|^source = .*|source = "sparse+https://example.invalid/"|'
ok refused lnone rm Cargo.lock
ok refused lesc put Cargo.lock "name = \"${BS}u0061\""
ok refused linline put Cargo.lock 'package = [{ name = "b", version = "1.0.0" }]'
ok refused lspaced lock 's|^source = |source  = |'
ok refused lquoted lock 's|^source = |"source" = |'
ok refused lurl put Cargo.lock 'dependencies = ["b 1.0.0 (git+https://example.invalid/b.git)"]'
ok refused lnourl lock 's|^source = .*|source = "x"|'   # a source with no URL: the key rule alone

# Refused, a manifest anywhere in the export: git, registry and registry-index keys in each form
# a line can hold them, an escape, a multi-line string, a lower-case file name.
ok refused mgit put Cargo.toml 'b = { git = "https://example.invalid/b.git" }'
ok refused mtable put crates/b/Cargo.toml 'git = "https://example.invalid/b.git"'
ok refused mdotted put Cargo.toml 'b.git = "https://example.invalid/b.git"'
ok refused mquoted put Cargo.toml '"git" = "https://example.invalid/b.git"'
ok refused msingle put Cargo.toml "b = {version='1',registry-index='sparse+https://example.invalid/'}"
ok refused mreg put Cargo.toml 'b = { version = "1", registry = "other" }'
ok refused mbrace put Cargo.toml 'b={git="https://example.invalid/b.git"}'   # a key right after {
ok refused mnewline put Cargo.toml '  git = "https://example.invalid/b.git" }'
ok refused mesc put Cargo.toml "b = { \"${BS}u0067it\" = \"https://example.invalid/b.git\" }"
ok refused mmulti put Cargo.toml 'description = """x'
ok refused mlower put fuzz/cargo.toml 'b = { git = "https://example.invalid/b.git" }'

# Refused, a manifest outside the export: a path dependency, a member or a workspace root out of
# it (relative, absolute, from ~), and a root manifest that isn't a workspace root. Accepted: a
# path out of a member's directory that stays inside the export, and .. in a word that isn't a path
# but stays inside.
ok refused pup put crates/b/Cargo.toml 'c = { path = "../../../c" }'
ok refused pabs put Cargo.toml "c = { path = \"$FX/c\" }"
ok refused phome put Cargo.toml 'c = { path = "~/c" }'
ok refused pmember put Cargo.toml 'exclude = ["x", "../c"]'
ok refused psingle put crates/b/Cargo.toml "workspace = '../../..'"
ok refused pnoroot sed -i '' 's/^\[workspace\]$/[package]/' Cargo.toml
ok accepted pin put crates/b/Cargo.toml 'c = { path = "../../tools/c" }'
ok accepted pword put Cargo.toml 'description = "a..b"'

echo "pass=$pass fail=$failn"; (( failn == 0 ))
