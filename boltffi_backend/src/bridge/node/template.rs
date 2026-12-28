use askama::Template as AskamaTemplate;

use crate::{bridge::c::Literal, core::Result};

use super::{
    Export, NodeBridgeContract, Slot,
    slot::{CallbackTable, ClosureTable},
};

#[derive(AskamaTemplate)]
#[template(path = "bridge/node/native.c", escape = "none")]
struct Source<'contract> {
    c_header: Literal,
    exports: &'contract [Export],
    slots: &'contract [Slot],
    callbacks: &'contract [CallbackTable],
    closures: &'contract [ClosureTable],
    node_ffi: bool,
    node_api: bool,
}

#[derive(AskamaTemplate)]
#[template(path = "bridge/node/abi.ts", escape = "none")]
struct Abi<'contract> {
    exports: &'contract [Export],
    slots: &'contract [Slot],
    node_ffi: bool,
}

/// Renders the C file.
pub fn source(contract: &NodeBridgeContract, node_ffi: bool, node_api: bool) -> Result<String> {
    Ok(Source {
        c_header: Literal::string(contract.c_header().as_str()),
        exports: contract.exports(),
        slots: contract.slots(),
        callbacks: contract.callbacks(),
        closures: contract.closures(),
        node_ffi,
        node_api,
    }
    .render()?)
}

/// Renders the TypeScript file that describes the C file to the JavaScript runtime.
pub fn abi(contract: &NodeBridgeContract, node_ffi: bool) -> Result<String> {
    Ok(Abi {
        exports: contract.exports(),
        slots: contract.slots(),
        node_ffi,
    }
    .render()?)
}
