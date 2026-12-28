#!/usr/bin/env bash
# Packs the demo and the fixture for one Node.js target and runs the suites against both packages.
# `--pack` and `--test` do only the one or the other, so that several Node.js versions can test one package.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"

usage() {
    printf 'Usage: %s <node-api|node-ffi> [--pack | --test]\n' "$0" >&2
    exit 2
}

target="${1:-}"
step="${2:---all}"
case "$target" in
    node-api | node-ffi) ;;
    *) usage ;;
esac

pack() {
    local directory="$1"
    shift
    (
        cd "$directory"
        cargo run -q --manifest-path "$repo_root/Cargo.toml" -p boltffi_cli -- "$@" \
            pack "$target" --experimental --deny-skipped --release
    )
}

if [[ "$step" == "--all" || "$step" == "--pack" ]]; then
    rm -rf "$script_dir/dist/$target"
    pack "$repo_root/examples/demo" --cargo-arg=--features --cargo-arg=async-initializers
    pack "$script_dir/fixture"
fi
if [[ "$step" == "--all" || "$step" == "--test" ]]; then
    node "$script_dir/test.mjs" "$script_dir/dist/$target" "$target"
fi
