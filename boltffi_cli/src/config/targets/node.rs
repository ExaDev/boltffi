use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::target::JavaHostTarget;

/// The configuration of one Node.js target, such as `[targets.node_api]`.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Directory that receives the npm package. Defaults to `dist/` and the name of the target.
    pub output: Option<PathBuf>,
    /// Name of the generated module. Defaults to the package name in snake case.
    pub module_name: Option<String>,
    /// Hosts the native library is built for. Defaults to the current one.
    pub host_targets: Option<Vec<JavaHostTarget>>,
    #[serde(default)]
    pub npm: NodeNpmConfig,
    /// Cargo arguments for every cargo invocation that builds this target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cargo_args: Vec<String>,
}

/// The fields of the generated `package.json`.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct NodeNpmConfig {
    /// Name of the npm package. Defaults to `package.name`.
    pub package_name: Option<String>,
    pub version: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
}
