mod link;
mod package;
mod runtime;

use std::path::{Path, PathBuf};

use boltffi_backend::{core::CoverageMode, target::node::NodeHost};
use boltffi_bindgen::{generate::Generation, target::Target};

use crate::{
    build::BindingExpansion,
    cli::{CliError, Result},
    commands::{generate::bindings::print_coverage, pack::PackNodeOptions},
    config::{Config, TargetSection},
    pack::{
        java::{
            link::build_jvm_native_library,
            plan::{
                JvmPackagingTarget, ensure_native_pack_cargo_args_supported,
                resolve_native_packaging_targets,
            },
        },
        resolve_build_cargo_args,
    },
    reporter::Reporter,
    target::JavaHostTarget,
};

use self::{link::NodeLibrary, package::NodePackage};

/// How the package of one Node.js target loads its library.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NodeTarget {
    pub(crate) target: Target,
    pub(crate) section: TargetSection,
    /// The name of the target on the command line.
    pub(crate) command: &'static str,
    /// The runtime module that binds the library.
    loader: &'static str,
    /// The runtime modules this target needs besides the common ones.
    runtime: &'static [&'static str],
    /// Whether `node:ffi` can call the library.
    node_ffi: bool,
    /// Whether the library is a Node-API addon.
    node_api: bool,
    /// The Node.js versions the package runs on.
    engines: &'static str,
}

impl NodeTarget {
    /// A Node-API addon, which every maintained Node.js version loads.
    pub(crate) const NODE_API: Self = Self {
        target: Target::NodeApi,
        section: TargetSection::NodeApi,
        command: "node-api",
        loader: "node-api",
        runtime: &["node-api.ts"],
        node_ffi: false,
        node_api: true,
        engines: ">=22",
    };

    /// A shared library, which Node.js calls through `node:ffi`.
    pub(crate) const NODE_FFI: Self = Self {
        target: Target::NodeFfi,
        section: TargetSection::NodeFfi,
        command: "node-ffi",
        loader: "node-ffi",
        runtime: &["node-ffi.ts", "node-ffi-pump.ts"],
        node_ffi: true,
        node_api: false,
        engines: ">=26.1",
    };

    /// One library that `node:ffi` can call and that is a Node-API addon for every process without it.
    pub(crate) const NODE: Self = Self {
        target: Target::Node,
        section: TargetSection::Node,
        command: "node",
        loader: "node-auto",
        runtime: &[
            "node-api.ts",
            "node-auto.ts",
            "node-ffi.ts",
            "node-ffi-pump.ts",
        ],
        node_ffi: true,
        node_api: true,
        engines: ">=22",
    };

    pub(crate) const ALL: &'static [Self] = &[Self::NODE_API, Self::NODE_FFI, Self::NODE];

    fn host(self, config: &Config, artifact_name: &str) -> Result<NodeHost> {
        let host = NodeHost::new(config.node_module_name(self), self.loader, artifact_name)
            .map_err(|error| self.error(error))?;
        let host = match self.node_ffi {
            true => host.node_ffi(),
            false => host,
        };
        Ok(match self.node_api {
            true => host.node_api(),
            false => host,
        })
    }

    fn error(self, error: impl std::fmt::Display) -> CliError {
        CliError::CommandFailed {
            command: format!("generate {}: {error}", self.command),
            status: None,
        }
    }

    fn ensure_enabled(self, config: &Config, experimental: bool) -> Result<()> {
        let name = self.target.name();
        if !config.is_enabled(self.target) {
            return Err(CliError::CommandFailed {
                command: format!("targets.{name}.enabled = false"),
                status: None,
            });
        }
        if !config.should_process(self.target, experimental) {
            return Err(CliError::CommandFailed {
                command: format!(
                    "{name} is experimental, use --experimental flag or add \"{name}\" to [experimental]"
                ),
                status: None,
            });
        }
        Ok(())
    }
}

/// Writes the TypeScript module, its runtime, the C file and the C header to `directory`.
fn write_sources(
    config: &Config,
    node: NodeTarget,
    generation: Generation,
    artifact_name: &str,
    directory: &Path,
    deny_skipped: bool,
) -> Result<PathBuf> {
    let host = node.host(config, artifact_name)?;
    let source = directory.join(host.source_path());
    let output = generation
        .coverage_mode(CoverageMode::Partial)
        .node_host(host)
        .render(node.target)
        .map_err(|error| node.error(error))?;
    print_coverage(node.target.name(), &output, deny_skipped)?;
    Generation::write_output(output, directory).map_err(|error| node.error(error))?;
    runtime::write(directory, node.runtime)?;
    Ok(source)
}

/// Writes the sources of `node` without building anything but the metadata.
pub(crate) fn generate_node(
    config: &Config,
    node: NodeTarget,
    output: Option<PathBuf>,
    experimental: bool,
    cargo_args: &[String],
    deny_skipped: bool,
) -> Result<()> {
    node.ensure_enabled(config, experimental)?;
    let expansion = BindingExpansion::resolve(config, cargo_args)?;
    let directory = output.unwrap_or_else(|| config.node_output(node));
    write_sources(
        config,
        node,
        expansion.generation(),
        expansion.artifact_name(),
        &directory,
        deny_skipped,
    )
    .map(drop)
}

pub(crate) fn pack_node(
    config: &Config,
    node: NodeTarget,
    options: PackNodeOptions,
    reporter: &Reporter,
) -> Result<()> {
    node.ensure_enabled(config, options.experimental)?;
    let command = format!("pack {}", node.command);
    if options.execution.no_build || !options.execution.regenerate {
        return Err(CliError::CommandFailed {
            command: format!(
                "{command} builds the library and its bindings together; remove --no-build and --regenerate false"
            ),
            status: None,
        });
    }

    reporter.section("⬢", &format!("Packing {}", node.command));
    let release = options.execution.release;
    let cargo_args = resolve_build_cargo_args(config, node.section, &options.execution.cargo_args);
    ensure_native_pack_cargo_args_supported(
        &cargo_args,
        &command,
        &format!("targets.{}.host_targets", node.target.name()),
    )?;
    let expansion = BindingExpansion::resolve(config, &cargo_args)?;
    if !expansion.selected_library().builds_staticlib() {
        return Err(CliError::CommandFailed {
            command: format!(
                "{command} requires the selected Rust library target to build a staticlib"
            ),
            status: None,
        });
    }
    let hosts = config
        .node_host_targets(node)
        .map_err(|command| CliError::CommandFailed {
            command,
            status: None,
        })?;
    let packaging_targets = resolve_native_packaging_targets(
        config,
        &cargo_args,
        release,
        crate::build::resolve_build_profile(release, &cargo_args),
        &hosts,
        false,
        Some(&expansion),
    )?;
    let first = packaging_targets
        .first()
        .ok_or_else(|| CliError::CommandFailed {
            command: format!(
                "targets.{}.host_targets must be non-empty",
                node.target.name()
            ),
            status: None,
        })?;

    let package = NodePackage::new()?;
    let step = reporter.step("Generating TypeScript and C sources");
    let source = write_sources(
        config,
        node,
        host_generation(&expansion, first),
        expansion.artifact_name(),
        package.sources(),
        options.execution.deny_skipped,
    )?;
    step.finish_success();

    let step = reporter.step("Compiling TypeScript");
    package.compile_typescript(&config.node_module_name(node), node.runtime)?;
    step.finish_success();

    packaging_targets.iter().try_for_each(|target| {
        let host = target.cargo_context.host_target;
        let step = reporter.step(&format!("Building Rust library for {}", host_name(host)));
        let artifacts = build_jvm_native_library(target, release, Some(&expansion), &step)?;
        step.finish_success();

        let step = reporter.step(&format!("Linking library for {}", host_name(host)));
        let library = NodeLibrary {
            target,
            artifacts: &artifacts,
            source: &source,
            node_api: node.node_api,
        }
        .link(package.scratch(), &step)?;
        package.add_library(&library)?;
        step.finish_success();
        Ok::<_, CliError>(())
    })?;

    let step = reporter.step("Writing npm package");
    let output = config.node_output(node);
    package.write_manifest(config, node)?;
    package.publish(&output)?;
    step.finish_success_with(&output.display().to_string());
    reporter.finish();
    Ok(())
}

/// The generation that reads the bindings of the library as the first host compiles it.
fn host_generation(expansion: &BindingExpansion, target: &JvmPackagingTarget) -> Generation {
    let context = &target.cargo_context;
    expansion
        .generation()
        .triple(context.rust_target_triple.clone())
        .cargo_args(
            context
                .release
                .then(|| "--release".to_owned())
                .into_iter()
                .chain(context.cargo_command_args.iter().cloned()),
        )
        .cargo_environment(target.toolchain.cargo_environment())
        .cargo_toolchain_selector(context.toolchain_selector.clone())
}

fn host_name(host: JavaHostTarget) -> &'static str {
    host.canonical_name()
}
