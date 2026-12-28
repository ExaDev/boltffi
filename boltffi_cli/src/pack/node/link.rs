use std::path::{Path, PathBuf};

use crate::{
    build::CargoBuildProfile,
    cli::{CliError, Result},
    pack::{
        format_command_for_log,
        java::{
            link::{
                JniLinkerArgs, JvmBuildArtifacts, JvmNativeLinkInput, clang_style_jni_linker_args,
                msvc_style_jni_linker_args, resolve_jvm_native_link_input,
            },
            plan::JvmPackagingTarget,
        },
        print_verbose_detail,
    },
    reporter::Step,
    target::{JavaHostTarget, NativeHostPlatform},
};

/// The library of one host: the generated C file linked with the crate's static library.
pub struct NodeLibrary<'pack> {
    pub target: &'pack JvmPackagingTarget,
    pub artifacts: &'pack JvmBuildArtifacts,
    pub source: &'pack Path,
    pub node_api: bool,
}

/// A linked library and its place in the package.
pub struct LinkedLibrary {
    pub path: PathBuf,
    /// The directory below `native/`, as the runtime computes it.
    pub platform: String,
}

impl NodeLibrary<'_> {
    /// Links the library in a directory below `scratch`.
    pub fn link(&self, scratch: &Path, step: &Step) -> Result<LinkedLibrary> {
        let context = &self.target.cargo_context;
        let host = context.host_target;
        let platform = platform_name(host, &context.rust_target_triple);
        let directory = scratch.join(&platform);
        std::fs::create_dir_all(&directory).map_err(|source| CliError::CreateDirectoryFailed {
            path: directory.clone(),
            source,
        })?;
        let library = &context.library;
        let file = self.file_name(host, library.artifact_name());
        let path = directory.join(&file);
        let link_input = resolve_jvm_native_link_input(
            &context.artifact_directory(),
            host,
            library,
            self.artifacts.static_library_filename.as_deref(),
        )?;
        // The C file names every function that it calls. The rest would only make the library larger, and an archive that holds the import library of a Windows system library more than once does not link as a whole.
        let link_input = match link_input {
            JvmNativeLinkInput::Staticlib(path) => JvmNativeLinkInput::StaticlibParts(path),
            link_input => link_input,
        };
        let include = self
            .source
            .parent()
            .expect("the generated C file has a parent");
        let toolchain = &self.target.toolchain;
        let rustflag_linker_args = toolchain
            .jni_rustflag_linker_args()
            .iter()
            .cloned()
            .chain(install_name(host, &file))
            .collect::<Vec<_>>();
        let args = JniLinkerArgs {
            host_target: host,
            release: !matches!(context.build_profile, CargoBuildProfile::Debug),
            output_lib: &path,
            jni_glue: self.source,
            link_input: &link_input,
            jni_dir: include,
            jni_include_directories: None,
            rustflag_linker_args: &rustflag_linker_args,
            native_link_search_paths: &self.artifacts.native_link_search_paths,
            native_static_libraries: &self.artifacts.native_static_libraries,
            rpath_flag: None,
            emit_debug_info: false,
        };
        let mut command = toolchain.linker_command();
        // A compiler driver leaves its object files in the working directory.
        command
            .current_dir(&directory)
            .args(match toolchain.msvc_style_compiler() {
                Some(compiler) => [c_runtime(args.native_static_libraries).to_owned()]
                    .into_iter()
                    .chain(msvc_style_jni_linker_args(compiler, &args)?)
                    .collect(),
                None => clang_style_jni_linker_args(&args),
            });
        if step.is_verbose() {
            print_verbose_detail(&format_command_for_log(&command));
        }
        let status = command.status().map_err(|source| CliError::CommandFailed {
            command: format!("C compiler: {source}"),
            status: None,
        })?;
        if !status.success() {
            return Err(CliError::CommandFailed {
                command: format!("linking the Node.js library for {platform}"),
                status: status.code(),
            });
        }
        Ok(LinkedLibrary { path, platform })
    }

    fn file_name(&self, host: JavaHostTarget, artifact_name: &str) -> String {
        match (self.node_api, host.native_host_platform()) {
            (true, _) => format!("{artifact_name}.node"),
            (false, NativeHostPlatform::DarwinArm64 | NativeHostPlatform::DarwinX86_64) => {
                format!("{artifact_name}.dylib")
            }
            (false, NativeHostPlatform::LinuxX86_64 | NativeHostPlatform::LinuxAarch64) => {
                format!("{artifact_name}.so")
            }
            (false, NativeHostPlatform::WindowsX86_64 | NativeHostPlatform::WindowsAarch64) => {
                format!("{artifact_name}.dll")
            }
        }
    }
}

/// The directory name that `platformName` in the runtime computes on `host`.
fn platform_name(host: JavaHostTarget, rust_target_triple: &str) -> String {
    let name = match host.native_host_platform() {
        NativeHostPlatform::DarwinArm64 => "darwin-arm64",
        NativeHostPlatform::DarwinX86_64 => "darwin-x64",
        NativeHostPlatform::LinuxX86_64 => "linux-x64",
        NativeHostPlatform::LinuxAarch64 => "linux-arm64",
        NativeHostPlatform::WindowsX86_64 => "win32-x64",
        NativeHostPlatform::WindowsAarch64 => "win32-arm64",
    };
    match rust_target_triple.contains("musl") {
        true => format!("{name}-musl"),
        false => name.to_owned(),
    }
}

/// Keeps the path of the build directory out of a macOS library, which records its output path otherwise.
fn install_name(host: JavaHostTarget, file: &str) -> Option<String> {
    matches!(
        host.native_host_platform(),
        NativeHostPlatform::DarwinArm64 | NativeHostPlatform::DarwinX86_64
    )
    .then(|| format!("-Wl,-install_name,@rpath/{file}"))
}

/// The compiler flag for the C runtime that Rust links on Windows, because a library must not mix the static and the shared one.
fn c_runtime(native_static_libraries: &[String]) -> &'static str {
    match native_static_libraries
        .iter()
        .any(|library| library.to_ascii_lowercase().contains("libcmt"))
    {
        true => "/MT",
        false => "/MD",
    }
}

#[cfg(test)]
mod tests {
    use super::{c_runtime, install_name, platform_name};
    use crate::target::JavaHostTarget;

    #[test]
    fn platform_directories_follow_the_names_node_uses() {
        let names = [
            (JavaHostTarget::DarwinArm64, "aarch64-apple-darwin"),
            (JavaHostTarget::DarwinX86_64, "x86_64-apple-darwin"),
            (JavaHostTarget::LinuxX86_64, "x86_64-unknown-linux-gnu"),
            (JavaHostTarget::LinuxX86_64, "x86_64-unknown-linux-musl"),
            (JavaHostTarget::LinuxAarch64, "aarch64-unknown-linux-gnu"),
            (JavaHostTarget::WindowsX86_64, "x86_64-pc-windows-msvc"),
            (JavaHostTarget::WindowsAarch64, "aarch64-pc-windows-msvc"),
        ]
        .map(|(host, triple)| platform_name(host, triple));

        assert_eq!(
            names,
            [
                "darwin-arm64",
                "darwin-x64",
                "linux-x64",
                "linux-x64-musl",
                "linux-arm64",
                "win32-x64",
                "win32-arm64",
            ]
        );
    }

    #[test]
    fn only_macos_libraries_need_an_install_name() {
        assert_eq!(
            install_name(JavaHostTarget::DarwinArm64, "demo.node").as_deref(),
            Some("-Wl,-install_name,@rpath/demo.node")
        );
        assert_eq!(install_name(JavaHostTarget::LinuxX86_64, "demo.node"), None);
    }

    #[test]
    fn the_c_file_uses_the_c_runtime_of_the_crate() {
        let shared = ["kernel32.lib".to_owned(), "/defaultlib:msvcrt".to_owned()];
        let fixed = ["kernel32.lib".to_owned(), "/defaultlib:libcmt".to_owned()];

        assert_eq!(c_runtime(&shared), "/MD");
        assert_eq!(c_runtime(&fixed), "/MT");
    }
}
