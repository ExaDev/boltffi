use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use boltffi_binding::{CallbackId, Native};

use crate::{
    bridge::c::{
        CBridgeContract, Callback, ClosureCall, Function, HeaderInclude, Identifier, Parameter,
        ParameterKind,
    },
    core::{
        BridgeCapabilities, BridgeCapability, BridgeContract, Error, FilePath, GeneratedFile,
        GeneratedOutput, Result, bridge, contract::sealed,
    },
};

use super::{
    export::Export,
    names::CallbackNames,
    slot::{CallbackTable, ClosureTable, Slot},
    template,
};

/// Bridge that gives JavaScript a C interface without structs.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub struct NodeBridge {
    module: String,
    node_ffi: bool,
    node_api: bool,
}

/// What the Node.js bridge exposes: the functions JavaScript calls, and the ones it implements.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NodeBridgeContract {
    capabilities: BridgeCapabilities,
    c_header: HeaderInclude,
    exports: Vec<Export>,
    slots: Vec<Slot>,
    callbacks: Vec<CallbackTable>,
    closures: Vec<ClosureTable>,
}

/// The C functions that turn JavaScript handles into callback handles, by callback trait.
pub(super) struct CallbackHandles(BTreeMap<CallbackId, String>);

impl CallbackHandles {
    fn new(callbacks: &[Callback]) -> Self {
        Self(
            callbacks
                .iter()
                .map(|callback| {
                    (
                        callback.id(),
                        CallbackNames::new(callback.register().name()).handle(),
                    )
                })
                .collect(),
        )
    }

    pub(super) fn name(&self, id: CallbackId) -> Result<String> {
        self.0.get(&id).cloned().ok_or(Error::BrokenBridgeContract {
            bridge: "node",
            invariant: "callback parameter without a callback declaration",
        })
    }
}

impl NodeBridge {
    /// Creates a bridge whose files are named after the module `module`.
    pub fn new(module: impl Into<String>) -> Self {
        Self {
            module: module.into(),
            node_ffi: false,
            node_api: false,
        }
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

    /// The path of the C file.
    pub fn source_path(&self) -> PathBuf {
        PathBuf::from(format!("{}_native.c", self.module))
    }

    /// The path of the TypeScript file that lists the C functions.
    pub fn abi_path(&self) -> PathBuf {
        PathBuf::from(format!("{}_abi.ts", self.module))
    }
}

impl bridge::BridgeBackend for NodeBridge {
    type Surface = Native;
    type Input = CBridgeContract;
    type Contract = NodeBridgeContract;

    fn build_contract(&self, input: &Self::Input) -> Result<Self::Contract> {
        NodeBridgeContract::new(&FilePath::new(self.source_path())?, input)
    }

    fn render_bridge(
        &self,
        _input: &Self::Input,
        contract: &Self::Contract,
    ) -> Result<GeneratedOutput> {
        Ok(GeneratedOutput::new(
            vec![
                GeneratedFile::new(
                    FilePath::new(self.source_path())?,
                    template::source(contract, self.node_ffi, self.node_api)?,
                ),
                GeneratedFile::new(
                    FilePath::new(self.abi_path())?,
                    template::abi(contract, self.node_ffi)?,
                ),
            ],
            Vec::new(),
        ))
    }
}

impl sealed::BridgeBackend for NodeBridge {}

impl NodeBridgeContract {
    fn new(source: &FilePath, c_bridge: &CBridgeContract) -> Result<Self> {
        let handles = CallbackHandles::new(c_bridge.callbacks());
        let subscriptions = c_bridge
            .streams()
            .iter()
            .map(|stream| stream.subscribe().name())
            .collect::<BTreeSet<_>>();
        let support = c_bridge.support();
        let functions = [support.buffer_free()?, support.buffer_from_bytes()?]
            .into_iter()
            .chain(c_bridge.functions())
            .map(|function| {
                let export = Export::function(function, &handles)?;
                Ok(match subscriptions.contains(function.name()) {
                    true => export.returning_handle(),
                    false => export,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut slots = Vec::new();
        let callbacks = c_bridge
            .callbacks()
            .iter()
            .map(|callback| CallbackTable::new(callback, &mut slots))
            .collect::<Result<Vec<_>>>()?;
        let closures = Self::incoming_closures(c_bridge)
            .into_iter()
            .map(|closure| ClosureTable::new(closure, &mut slots))
            .collect::<Result<Vec<_>>>()?;
        let methods = c_bridge
            .callbacks()
            .iter()
            .map(|callback| Self::callback_exports(callback, &handles))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            capabilities: c_bridge
                .capabilities()
                .clone()
                .stable(BridgeCapability::Node),
            c_header: HeaderInclude::from_files(source, c_bridge.header_path())?,
            exports: functions
                .into_iter()
                .chain(methods.into_iter().flatten())
                .collect(),
            slots,
            callbacks,
            closures,
        })
    }

    /// The header with the declarations of the C ABI.
    pub fn c_header(&self) -> &HeaderInclude {
        &self.c_header
    }

    /// The functions JavaScript calls.
    pub fn exports(&self) -> &[Export] {
        &self.exports
    }

    /// The functions JavaScript implements.
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub(super) fn callbacks(&self) -> &[CallbackTable] {
        &self.callbacks
    }

    pub(super) fn closures(&self) -> &[ClosureTable] {
        &self.closures
    }

    /// The closures JavaScript passes to Rust, one per signature.
    fn incoming_closures(c_bridge: &CBridgeContract) -> Vec<&ClosureCall> {
        let methods = c_bridge.callbacks().iter().flat_map(Callback::methods);
        c_bridge
            .functions()
            .iter()
            .flat_map(Function::params)
            .chain(methods.flat_map(|method| method.params()))
            .filter_map(|parameter| match parameter.kind() {
                ParameterKind::Closure { call, .. } => Some(call.as_ref()),
                _ => None,
            })
            .fold(Vec::new(), |mut closures: Vec<&ClosureCall>, closure| {
                if !closures
                    .iter()
                    .any(|known| known.signature() == closure.signature())
                {
                    closures.push(closure);
                }
                closures
            })
    }

    /// The functions that JavaScript reaches one callback trait through, besides its table.
    fn callback_exports(callback: &Callback, handles: &CallbackHandles) -> Result<Vec<Export>> {
        let names = CallbackNames::new(callback.register().name());
        let vtable = Identifier::parse(callback.vtable().name())?;
        std::iter::once(Export::local_free(names.local("free"), &vtable))
            .chain(callback.methods().iter().map(|method| {
                let slot = method.name().as_str();
                match method.completion().map(Parameter::kind) {
                    Some(ParameterKind::CallbackCompletion { payload }) => {
                        Export::complete(names.complete(slot), payload.as_ref())
                    }
                    _ => Export::local(names.local(slot), &vtable, method, handles),
                }
            }))
            .collect()
    }
}

impl BridgeContract for NodeBridgeContract {
    type Surface = Native;

    fn capabilities(&self) -> &BridgeCapabilities {
        &self.capabilities
    }
}

impl sealed::BridgeContract for NodeBridgeContract {}
