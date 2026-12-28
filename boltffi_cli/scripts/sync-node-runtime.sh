#!/usr/bin/env bash
# Copies the runtime modules that the Node.js targets put into every package from runtime/typescript/src to vendor/runtime-node.
# A packaged crate cannot reach a sibling directory, so the command embeds the copies. A test in src/pack/node/runtime.rs compares them.
set -euo pipefail

cli_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_dir="$cli_dir/../runtime/typescript/src"

for module in "$cli_dir"/vendor/runtime-node/*.ts; do
    cp "$source_dir/$(basename "$module")" "$module"
done
