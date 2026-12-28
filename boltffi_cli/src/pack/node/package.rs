use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use tempfile::TempDir;
use walkdir::WalkDir;

use crate::{
    cli::{CliError, Result},
    config::Config,
};

use super::{NodeTarget, link::LinkedLibrary};

/// An npm package under construction. Nothing reaches the output directory before every step has succeeded.
pub struct NodePackage {
    sources: PathBuf,
    scratch: PathBuf,
    contents: PathBuf,
    /// Removes the directories above when the package goes away.
    _staging: TempDir,
}

#[derive(Serialize)]
struct Manifest<'manifest> {
    name: &'manifest str,
    version: String,
    #[serde(rename = "type")]
    module_type: &'static str,
    main: String,
    types: String,
    exports: BTreeMap<&'static str, Entry>,
    files: Vec<String>,
    engines: BTreeMap<&'static str, &'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository: Option<String>,
}

#[derive(Serialize)]
struct Entry {
    types: String,
    default: String,
}

impl NodePackage {
    pub fn new() -> Result<Self> {
        let staging = tempfile::Builder::new()
            .prefix("boltffi-node-")
            .tempdir()
            .map_err(|source| CliError::CreateDirectoryFailed {
                path: std::env::temp_dir(),
                source,
            })?;
        let package = Self {
            sources: staging.path().join("sources"),
            scratch: staging.path().join("scratch"),
            contents: staging.path().join("package"),
            _staging: staging,
        };
        [package.sources(), package.contents(), package.scratch()]
            .into_iter()
            .try_for_each(create_directory)?;
        Ok(package)
    }

    /// The directory of the generated sources.
    pub fn sources(&self) -> &Path {
        &self.sources
    }

    /// The directory for files that no package contains.
    pub fn scratch(&self) -> &Path {
        &self.scratch
    }

    fn contents(&self) -> &Path {
        &self.contents
    }

    /// Compiles the generated module and its runtime to JavaScript and declarations. `runtime` names the modules a target adds, because no import leads to the one a worker runs.
    pub fn compile_typescript(&self, module: &str, runtime: &[&str]) -> Result<()> {
        let project = self.sources().join("tsconfig.json");
        let files = [
            format!("{module}.ts"),
            "runtime/node-modules.d.ts".to_owned(),
        ]
        .into_iter()
        .chain(runtime.iter().map(|name| format!("runtime/{name}")))
        .collect::<Vec<_>>();
        let settings = serde_json::json!({
            "compilerOptions": {
                "target": "ES2021",
                "lib": ["ES2021", "DOM"],
                "module": "ES2020",
                "moduleResolution": "bundler",
                "types": [],
                "declaration": true,
                "strictBindCallApply": true,
                "strictNullChecks": true,
                "noImplicitAny": true,
                "noImplicitOverride": true,
                "noEmitOnError": true,
                "skipLibCheck": true,
                "rootDir": ".",
                "outDir": "../package",
            },
            "files": files,
        });
        write(&project, settings.to_string())?;
        let mut command = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "npx", "tsc"]);
            command
        } else {
            Command::new("tsc")
        };
        let output = command
            .current_dir(self.sources())
            .args(["--project", "tsconfig.json"])
            .output()
            .map_err(|source| CliError::CommandFailed {
                command: format!("tsc: {source}; install it with `npm install -g typescript`"),
                status: None,
            })?;
        if output.status.success() {
            return Ok(());
        }
        Err(CliError::CommandFailed {
            command: format!(
                "tsc failed: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            status: output.status.code(),
        })
    }

    /// Puts a linked library where the runtime of its platform looks for it.
    pub fn add_library(&self, library: &LinkedLibrary) -> Result<()> {
        let file = library
            .path
            .file_name()
            .expect("a linked library has a file name");
        let destination = self
            .contents()
            .join("native")
            .join(&library.platform)
            .join(file);
        copy(&library.path, &destination)
    }

    pub fn write_manifest(&self, config: &Config, node: NodeTarget) -> Result<()> {
        let module = config.node_module_name(node);
        let npm = config.node_npm(node);
        let manifest = Manifest {
            name: npm
                .and_then(|npm| npm.package_name.as_deref())
                .unwrap_or(&config.package.name),
            version: npm
                .and_then(|npm| npm.version.clone())
                .or_else(|| config.package_version())
                .unwrap_or_else(|| "0.1.0".to_owned()),
            module_type: "module",
            main: format!("./{module}.js"),
            types: format!("./{module}.d.ts"),
            exports: BTreeMap::from([
                (
                    ".",
                    Entry {
                        types: format!("./{module}.d.ts"),
                        default: format!("./{module}.js"),
                    },
                ),
                (
                    "./runtime",
                    Entry {
                        types: "./runtime/node.d.ts".to_owned(),
                        default: "./runtime/node.js".to_owned(),
                    },
                ),
            ]),
            files: [
                format!("{module}.js"),
                format!("{module}.d.ts"),
                format!("{module}_abi.js"),
                format!("{module}_abi.d.ts"),
                "runtime".to_owned(),
                "native".to_owned(),
            ]
            .into(),
            engines: BTreeMap::from([("node", node.engines)]),
            license: npm
                .and_then(|npm| npm.license.clone())
                .or_else(|| config.package_license()),
            repository: npm
                .and_then(|npm| npm.repository.clone())
                .or_else(|| config.package_repository()),
        };
        let contents =
            serde_json::to_string_pretty(&manifest).map_err(|source| CliError::CommandFailed {
                command: format!("serialize package.json: {source}"),
                status: None,
            })?;
        write(&self.contents().join("package.json"), contents + "\n")
    }

    /// Copies the package to `output`. Libraries of other platforms that are there already stay, so hosts can add theirs one after another.
    pub fn publish(&self, output: &Path) -> Result<()> {
        let contents = self.contents();
        WalkDir::new(contents).into_iter().try_for_each(|entry| {
            let entry = entry.map_err(|error| CliError::CommandFailed {
                command: format!("read the staged npm package: {error}"),
                status: None,
            })?;
            if !entry.file_type().is_file() {
                return Ok(());
            }
            let relative = entry
                .path()
                .strip_prefix(contents)
                .expect("an entry is below the directory it was found in");
            copy(entry.path(), &output.join(relative))
        })
    }
}

fn create_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|source| CliError::CreateDirectoryFailed {
        path: path.to_owned(),
        source,
    })
}

fn write(path: &Path, contents: String) -> Result<()> {
    fs::write(path, contents).map_err(|source| CliError::WriteFailed {
        path: path.to_owned(),
        source,
    })
}

/// Replaces `to` instead of writing into it, because a process may have the old library loaded.
fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        create_directory(parent)?;
    }
    if to.is_file() {
        fs::remove_file(to).map_err(|source| CliError::WriteFailed {
            path: to.to_owned(),
            source,
        })?;
    }
    fs::copy(from, to)
        .map(drop)
        .map_err(|source| CliError::CopyFailed {
            from: from.to_owned(),
            to: to.to_owned(),
            source,
        })
}
