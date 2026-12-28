//! Node.js host renderer.
//!
//! The declarations are those of the TypeScript target, rendered for the native surface: the same types, codecs and calls.
//! What differs is the layer below them. The library is loaded into the Node.js process, so [`NodeBridge`] gives it a C interface that JavaScript can call, and the module runs on a runtime that keeps the arguments in memory of its own.

mod module;

use std::path::PathBuf;

use boltffi_binding::{
    Bindings, CallbackDecl, ClassDecl, ConstantDecl, CustomTypeDecl, EnumDecl, FunctionDecl,
    Native, RecordDecl, StreamDecl,
};

use crate::{
    bridge::{
        c::CBridge,
        node::{NodeBridge, NodeBridgeContract},
    },
    core::{
        BindingCapability, BridgeCapability, BridgeLayer, CapabilityRequirements, Emitted,
        GeneratedOutput, HostCapabilities, RenderContext, RenderedDeclaration, Result, Target,
        contract::sealed, host,
    },
    target::typescript::{
        name_style::ModuleName,
        render::{Callback, Class, Constant, CustomType, Enumeration, Function, Record, Stream},
        syntax::Syntax,
    },
};

use module::Module;

/// Node.js host renderer.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct NodeHost {
    module: ModuleName,
    loader: String,
    library: String,
    node_ffi: bool,
    node_api: bool,
}

impl NodeHost {
    /// Creates a host that emits the module `module`.
    ///
    /// `loader` names the runtime module whose `load` function binds the library, and `library` is the library's file name without its extension.
    pub fn new(
        module: impl Into<String>,
        loader: impl Into<String>,
        library: impl Into<String>,
    ) -> Result<Self> {
        Ok(Self {
            module: ModuleName::parse(module)?,
            loader: loader.into(),
            library: library.into(),
            node_ffi: false,
            node_api: false,
        })
    }

    /// Lets `node:ffi` call the library.
    pub fn node_ffi(mut self) -> Self {
        self.node_ffi = true;
        self
    }

    /// Makes the library a Node-API addon.
    pub fn node_api(mut self) -> Self {
        self.node_api = true;
        self
    }

    /// Creates the backend target stack for this host.
    pub fn into_target(self) -> Result<Target<Self, BridgeLayer<CBridge, NodeBridge>>> {
        let bridge = self.bridge();
        Ok(Target::new(
            self,
            BridgeLayer::new(CBridge::default_header()?, bridge),
        ))
    }

    /// The path of the generated C file.
    pub fn source_path(&self) -> PathBuf {
        self.bridge().source_path()
    }

    fn bridge(&self) -> NodeBridge {
        let bridge = NodeBridge::new(self.module.to_string());
        let bridge = match self.node_ffi {
            true => bridge.node_ffi(),
            false => bridge,
        };
        match self.node_api {
            true => bridge.node_api(),
            false => bridge,
        }
    }
}

impl host::HostBackend for NodeHost {
    type Surface = Native;
    type Bridge = NodeBridgeContract;
    type Syntax = Syntax;

    fn name(&self) -> &'static str {
        "node"
    }

    fn binding_capabilities(&self) -> HostCapabilities {
        HostCapabilities::new()
            .stable(BindingCapability::Records)
            .stable(BindingCapability::Enums)
            .stable(BindingCapability::Functions)
            .stable(BindingCapability::Classes)
            .stable(BindingCapability::Callbacks)
            .stable(BindingCapability::Streams)
            .stable(BindingCapability::Constants)
            .stable(BindingCapability::CustomTypes)
    }

    fn bridge_capabilities(&self) -> CapabilityRequirements<BridgeCapability> {
        CapabilityRequirements::new().require(BridgeCapability::Node)
    }

    fn record(
        &self,
        decl: &RecordDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Record::from_declaration(decl, context)?.render()
    }

    fn enumeration(
        &self,
        decl: &EnumDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Enumeration::from_declaration(decl, context)?.render()
    }

    fn function(
        &self,
        decl: &FunctionDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Function::from_declaration(decl, context)?.render()
    }

    fn class(
        &self,
        decl: &ClassDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Class::from_declaration(decl, context)?.render()
    }

    fn callback(
        &self,
        decl: &CallbackDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Callback::from_declaration(decl, context)?.render()
    }

    fn stream(
        &self,
        decl: &StreamDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        Stream::from_declaration(decl, context)?.render()
    }

    fn constant(
        &self,
        decl: &ConstantDecl<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        if decl.owner().is_some() {
            return Ok(Emitted::primary(""));
        }
        Constant::from_declaration(decl, context)?.render()
    }

    fn custom_type(
        &self,
        decl: &CustomTypeDecl,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
    ) -> Result<Emitted> {
        CustomType::from_declaration(decl, context)?.render()
    }

    fn assemble<'decl>(
        &self,
        bindings: &Bindings<Native>,
        _bridge: &Self::Bridge,
        context: &RenderContext<Native>,
        declarations: Vec<RenderedDeclaration<'decl, Native>>,
    ) -> Result<GeneratedOutput> {
        Module::new(&self.module, &self.loader, &self.library).render(
            bindings,
            context,
            declarations,
        )
    }
}

impl sealed::HostBackend for NodeHost {}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use boltffi_ast::{PackageInfo, SourceContract};
    use boltffi_binding::{Native, Wasm32, lower};

    use crate::{core::GeneratedOutput, target::typescript::TypeScriptHost};

    use super::NodeHost;

    fn source(text: &str) -> SourceContract {
        let file = syn::parse_str(text).expect("valid source");
        let source = boltffi_test_source::scan_file(file, PackageInfo::new("demo", None))
            .expect("source scans");
        boltffi_testing::compiled(source)
    }

    fn file(output: &GeneratedOutput, path: &str) -> String {
        output
            .files()
            .iter()
            .find(|file| file.path().as_path() == Path::new(path))
            .map(|file| file.contents().to_owned())
            .expect("generated file")
    }

    fn node(source: &SourceContract) -> String {
        let bindings = lower::<Native>(source).expect("source lowers");
        let output = NodeHost::new("demo", "node-api", "demo")
            .and_then(NodeHost::into_target)
            .and_then(|target| target.render(&bindings))
            .expect("Node.js module renders");
        file(&output, "demo.ts")
    }

    fn typescript(source: &SourceContract) -> String {
        let bindings = lower::<Wasm32>(source).expect("source lowers");
        let output = TypeScriptHost::new("demo")
            .expect("module name")
            .into_target()
            .render(&bindings)
            .expect("TypeScript module renders");
        file(&output, "demo_node.ts")
    }

    /// The lines that declare something to the importer of a module.
    fn declarations(module: &str) -> Vec<String> {
        module
            .lines()
            .filter(|line| line.starts_with("export ") && !line.contains("__boltffi"))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn declares_what_the_typescript_target_declares() {
        [
            include_str!("../../../tests/fixtures/source/exports/fallible_returns.rs"),
            include_str!("../../../tests/fixtures/source/exports/class_handles_and_methods.rs"),
            include_str!("../../../tests/fixtures/source/exports/nullable_primitive_functions.rs"),
            include_str!("../../../tests/fixtures/source/exports/map_functions.rs"),
            include_str!("../../../tests/fixtures/source/exports/async_class_methods.rs"),
            include_str!(
                "../../../tests/fixtures/source/exports/multi_argument_closure_parameter.rs"
            ),
            include_str!("../../../tests/fixtures/source/callback/callback_record_return.rs"),
            include_str!("../../../tests/fixtures/source/callback/async_callback_string_return.rs"),
            include_str!("../../../tests/fixtures/source/stream/protocol_functions.rs"),
            include_str!("../../../tests/fixtures/source/constant/literals_and_accessors.rs"),
        ]
        .map(source)
        .iter()
        .for_each(|source| {
            assert_eq!(
                declarations(&node(source)),
                declarations(&typescript(source))
            );
        });
    }

    #[test]
    fn structs_have_their_64_bit_layout() {
        let module = node(&source(
            r#"
            #[export]
            pub fn divide(left: i32, right: i32) -> Result<i32, String> { Ok(left / right) }

            #[export]
            pub fn find(limit: Option<i64>) -> Option<i64> { limit }
            "#,
        ));

        // The outcome, the success at 4 and the error buffer at 8.
        assert!(module.contains("_module.reserveReturn(40)"));
        assert!(module.contains("_module.takeWireString((__boltffiReturn + 8))"));
        assert!(
            module.contains(r#"const __boltffi_limit_lent = _module.lendOption(limit, "i64");"#)
        );
        assert!(module.contains(r#"return _module.readOption(__boltffiReturn, "i64");"#));
    }

    #[test]
    fn a_future_reports_a_panic_through_its_completion() {
        let module = node(&source("#[export] pub async fn answer() -> u32 { 42 }"));

        assert!(module.contains("_module.completeAsync((__boltffiStatus) =>"));
        assert!(module.contains(
            "(__boltffiReturned) => (_exports.boltffi_async_function_4demo6answer_panic_message as Function)(__boltffiReturned, __boltffiAwaitedFuture)"
        ));
    }
}
