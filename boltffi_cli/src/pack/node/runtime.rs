use std::path::Path;

use crate::cli::{CliError, Result};

/// The runtime modules, which every package carries. `vendor/runtime-node` copies them from `runtime/typescript/src`, because a packaged crate cannot reach a sibling directory (see `scripts/sync-node-runtime.sh`).
const MODULES: &[(&str, &str)] = &[
    (
        "callback.ts",
        include_str!("../../../vendor/runtime-node/callback.ts"),
    ),
    (
        "handle.ts",
        include_str!("../../../vendor/runtime-node/handle.ts"),
    ),
    (
        "module.ts",
        include_str!("../../../vendor/runtime-node/module.ts"),
    ),
    (
        "native.ts",
        include_str!("../../../vendor/runtime-node/native.ts"),
    ),
    (
        "node-api.ts",
        include_str!("../../../vendor/runtime-node/node-api.ts"),
    ),
    (
        "node-auto.ts",
        include_str!("../../../vendor/runtime-node/node-auto.ts"),
    ),
    (
        "node-ffi-pump.ts",
        include_str!("../../../vendor/runtime-node/node-ffi-pump.ts"),
    ),
    (
        "node-ffi.ts",
        include_str!("../../../vendor/runtime-node/node-ffi.ts"),
    ),
    (
        "node-modules.d.ts",
        include_str!("../../../vendor/runtime-node/node-modules.d.ts"),
    ),
    (
        "node.ts",
        include_str!("../../../vendor/runtime-node/node.ts"),
    ),
    (
        "platform.ts",
        include_str!("../../../vendor/runtime-node/platform.ts"),
    ),
    (
        "stream.ts",
        include_str!("../../../vendor/runtime-node/stream.ts"),
    ),
    (
        "wasm-bindgen.ts",
        include_str!("../../../vendor/runtime-node/wasm-bindgen.ts"),
    ),
    (
        "wire.ts",
        include_str!("../../../vendor/runtime-node/wire.ts"),
    ),
];

/// The modules that only some targets load.
const LOADERS: &[&str] = &[
    "node-api.ts",
    "node-auto.ts",
    "node-ffi-pump.ts",
    "node-ffi.ts",
];

/// Writes the common runtime modules and the ones in `loaders` to `runtime/` below `directory`.
pub fn write(directory: &Path, loaders: &[&str]) -> Result<()> {
    let runtime = directory.join("runtime");
    std::fs::create_dir_all(&runtime).map_err(|source| CliError::CreateDirectoryFailed {
        path: runtime.clone(),
        source,
    })?;
    MODULES
        .iter()
        .filter(|(name, _)| !LOADERS.contains(name) || loaders.contains(name))
        .try_for_each(|(name, contents)| {
            let path = runtime.join(name);
            std::fs::write(&path, contents).map_err(|source| CliError::WriteFailed { path, source })
        })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::MODULES;

    /// `scripts/sync-node-runtime.sh` brings the copies up to date.
    #[test]
    fn vendored_modules_match_the_runtime_sources() {
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../runtime/typescript/src");
        MODULES.iter().for_each(|(name, vendored)| {
            let source = std::fs::read_to_string(sources.join(name)).expect("runtime source");
            assert_eq!(&source, vendored, "{name}");
        });
    }
}
