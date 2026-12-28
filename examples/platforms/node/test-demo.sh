#!/usr/bin/env bash
# Packs the demo and the fixture for one Node.js target and runs the suites against both packages.
# `--pack` and `--test` do only the one or the other, so that several Node.js versions can test one package.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"

usage() {
    printf 'Usage: %s <node-api|node-ffi> [--pack | --test]\n' "$0" >&2
    printf '       %s node [--pack | [--test] <node-api|node-ffi>]\n' "$0" >&2
    printf 'The target node takes the name of the loader that the running Node.js has to choose.\n' >&2
    exit 2
}

target="${1:-}"
shift || usage
step="--all"
case "${1:-}" in
    --pack | --test)
        step="$1"
        shift
        ;;
esac
case "$target" in
    node-api | node-ffi) loader="$target" ;;
    node) loader="${1:-}" ;;
    *) usage ;;
esac
case "$step:$loader" in
    --pack:* | *:node-api | *:node-ffi) ;;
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
    node "$script_dir/test.mjs" "$script_dir/dist/$target" "$loader"
fi
