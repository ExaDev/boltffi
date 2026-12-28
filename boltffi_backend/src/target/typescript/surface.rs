//! What the generated TypeScript has to know about the ABI below it.

use boltffi_binding::{
    CallbackDecl, CanonicalName, Closure, ClosureRegistration, HandleTarget, Native, NativeSymbol,
    Signature, SurfaceLower, Wasm32, native, wasm32,
};

use crate::bridge::node;

use super::{
    render::Layout,
    syntax::{ArgumentList, Expression, Identifier},
};

/// Where the bytes of an encoded value or of a vector sit when they cross.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Placement {
    /// Memory the caller lends for reading.
    Span,
    /// Memory the caller lends for writing.
    SpanMut,
    /// Memory the caller lends, with room for the value the callee replaces it with.
    Writeback,
    /// A buffer the receiver owns.
    Buffer,
}

/// How an optional primitive crosses.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OptionCarrier {
    /// One number, with a value of its own for absence.
    Packed,
    /// An `FfiOption` in memory: the presence flag, then the value.
    Tagged,
}

/// How a direct record that holds one scalar is returned.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SingleFieldReturn {
    /// As that scalar, which is what the wasm32 C ABI does.
    Scalar,
    /// Through memory, like every other record.
    Memory,
}

/// The symbols that drive one started asynchronous call.
pub struct FutureSymbols<'protocol> {
    pub poll: &'protocol NativeSymbol,
    pub complete: &'protocol NativeSymbol,
    pub cancel: &'protocol NativeSymbol,
    pub free: &'protocol NativeSymbol,
    pub panic_message: &'protocol NativeSymbol,
}

/// The names Rust calls and frees a JavaScript closure by.
pub struct ClosureImports {
    pub call: String,
    pub free: String,
}

/// The names Rust reaches a JavaScript implementation of a callback trait by.
pub struct CallbackImports<'declaration, S: SurfaceLower> {
    /// The export that turns a registered object into a handle, when registration needs one.
    pub create_handle: Option<&'declaration NativeSymbol>,
    pub free: String,
    pub clone: String,
    pub methods: Vec<CallbackMethodImport<'declaration, S>>,
}

/// One method of a callback trait, as Rust calls it.
pub struct CallbackMethodImport<'declaration, S: SurfaceLower> {
    pub name: &'declaration CanonicalName,
    pub import: String,
    pub callable: &'declaration Signature<S>,
    pub completion: Completion,
}

/// How an asynchronous callback method hands its result back.
pub enum Completion {
    /// The method is synchronous.
    None,
    /// The export takes the request number, a status and an encoded value.
    Request(String),
    /// The export takes Rust's completion function, its context, a status and the address of the result.
    Function(String),
}

/// The ABI-dependent choices of the TypeScript renderer.
pub trait TypeScriptSurface: SurfaceLower {
    /// An `FfiBuf`: pointer, length, capacity and alignment.
    const BUFFER: Layout;
    /// The handle of a class instance.
    const HANDLE: Layout;
    /// The handle of a callback that Rust hands to JavaScript.
    const CALLBACK_HANDLE: Layout;
    const OPTION: OptionCarrier;
    const SINGLE_FIELD_RETURN: SingleFieldReturn;
    /// Whether the handle of a JavaScript object also names the JavaScript environment it lives in.
    const HANDLE_NAMES_ENVIRONMENT: bool;

    fn placement(shape: Self::BufferShape) -> Placement;

    /// Whether `carrier` is the one this surface carries `target` in.
    fn carries(carrier: Self::HandleCarrier, target: &HandleTarget) -> bool;

    /// Whether a callback handle is returned through memory rather than as a value.
    fn returns_callback_through_memory() -> bool;

    /// The class handle a call returned as `value`.
    fn lift_handle(value: Expression) -> Expression;

    /// Reads the class handle stored at `at`.
    fn read_handle(at: Expression) -> Expression;

    /// Takes the callback handle stored at `at`.
    fn take_callback_handle(at: Expression) -> Expression;

    fn future(protocol: &Self::AsyncProtocol) -> Option<FutureSymbols<'_>>;

    /// Runs `complete`, which takes the address of a status, and throws unless the call succeeded.
    fn complete_future(complete: Expression, panic_message: Expression) -> Expression;

    fn closure(closure: &Closure<Self>) -> Option<ClosureImports>;

    fn callback(declaration: &CallbackDecl<Self>) -> CallbackImports<'_, Self>;

    /// The export behind method `index` of a callback that Rust implements.
    fn local_method(declaration: &CallbackDecl<Self>, index: usize) -> Option<String>;

    /// The export that frees a callback that Rust implements.
    fn local_free(declaration: &CallbackDecl<Self>) -> Option<String>;
}

fn module() -> Expression {
    Expression::identifier(Identifier::known("_module"))
}

fn on_module(method: &'static str, arguments: impl IntoIterator<Item = Expression>) -> Expression {
    Expression::call(
        module(),
        Identifier::known(method),
        arguments.into_iter().collect::<ArgumentList>(),
    )
}

impl TypeScriptSurface for Wasm32 {
    const BUFFER: Layout = Layout::new(16, 4);
    const HANDLE: Layout = Layout::new(4, 4);
    const CALLBACK_HANDLE: Layout = Layout::new(4, 4);
    const OPTION: OptionCarrier = OptionCarrier::Packed;
    const SINGLE_FIELD_RETURN: SingleFieldReturn = SingleFieldReturn::Scalar;
    const HANDLE_NAMES_ENVIRONMENT: bool = false;

    fn placement(shape: wasm32::BufferShape) -> Placement {
        match shape {
            wasm32::BufferShape::Span => Placement::Span,
            wasm32::BufferShape::SpanMut => Placement::SpanMut,
            wasm32::BufferShape::Writeback => Placement::Writeback,
            wasm32::BufferShape::Buffer => Placement::Buffer,
        }
    }

    fn carries(carrier: wasm32::HandleCarrier, _target: &HandleTarget) -> bool {
        matches!(carrier, wasm32::HandleCarrier::U32)
    }

    fn returns_callback_through_memory() -> bool {
        false
    }

    fn lift_handle(value: Expression) -> Expression {
        value
    }

    fn read_handle(at: Expression) -> Expression {
        Expression::call(
            on_module("readerAt", [at]),
            Identifier::known("readU32"),
            ArgumentList::default(),
        )
    }

    fn take_callback_handle(at: Expression) -> Expression {
        Self::read_handle(at)
    }

    fn future(protocol: &wasm32::AsyncProtocol) -> Option<FutureSymbols<'_>> {
        match protocol {
            wasm32::AsyncProtocol::PollHandle {
                handle: wasm32::HandleCarrier::U32,
                poll_sync,
                complete,
                cancel,
                free,
                panic_message,
            } => Some(FutureSymbols {
                poll: poll_sync,
                complete,
                cancel,
                free,
                panic_message,
            }),
            wasm32::AsyncProtocol::CallbackCompletion { .. } => None,
        }
    }

    fn complete_future(complete: Expression, _panic_message: Expression) -> Expression {
        on_module("completeAsync", [complete])
    }

    fn closure(closure: &Closure<Self>) -> Option<ClosureImports> {
        match closure.registration() {
            ClosureRegistration::Incoming(registration) => Some(ClosureImports {
                call: registration.call().name().as_str().to_owned(),
                free: registration.free().name().as_str().to_owned(),
            }),
            ClosureRegistration::Outgoing(_) => None,
        }
    }

    fn callback(declaration: &CallbackDecl<Self>) -> CallbackImports<'_, Self> {
        let protocol = declaration.protocol();
        CallbackImports {
            create_handle: Some(protocol.create_handle()),
            free: protocol.free().name().as_str().to_owned(),
            clone: protocol.clone_import().name().as_str().to_owned(),
            methods: protocol
                .methods()
                .iter()
                .map(|method| CallbackMethodImport {
                    name: method.name(),
                    import: method.target().name().as_str().to_owned(),
                    callable: method.callable(),
                    completion: match method.callable().execution() {
                        Some(wasm32::AsyncProtocol::CallbackCompletion { complete }) => {
                            Completion::Request(complete.name().as_str().to_owned())
                        }
                        Some(wasm32::AsyncProtocol::PollHandle { .. }) | None => Completion::None,
                    },
                })
                .collect(),
        }
    }

    fn local_method(declaration: &CallbackDecl<Self>, index: usize) -> Option<String> {
        declaration
            .local_protocol()?
            .methods()
            .get(index)?
            .target()
            .segments()
            .last()
            .map(|segment| segment.as_str().to_owned())
    }

    fn local_free(declaration: &CallbackDecl<Self>) -> Option<String> {
        declaration
            .local_protocol()?
            .free()
            .segments()
            .last()
            .map(|segment| segment.as_str().to_owned())
    }
}

/// The surface of a 64-bit host, reached through the flat C functions of [`crate::bridge::node`].
///
/// Those functions take a struct as its address and write a returned one through a leading pointer, so calls read like wasm32 ones. The structs themselves keep their 64-bit layout.
impl TypeScriptSurface for Native {
    const BUFFER: Layout = Layout::new(32, 8);
    const HANDLE: Layout = Layout::new(8, 8);
    const CALLBACK_HANDLE: Layout = Layout::new(16, 8);
    const OPTION: OptionCarrier = OptionCarrier::Tagged;
    const SINGLE_FIELD_RETURN: SingleFieldReturn = SingleFieldReturn::Memory;
    const HANDLE_NAMES_ENVIRONMENT: bool = true;

    fn placement(shape: native::BufferShape) -> Placement {
        match shape {
            native::BufferShape::Span => Placement::Span,
            native::BufferShape::SpanMut => Placement::SpanMut,
            native::BufferShape::Writeback => Placement::Writeback,
            native::BufferShape::Buffer => Placement::Buffer,
        }
    }

    fn carries(carrier: native::HandleCarrier, target: &HandleTarget) -> bool {
        match target {
            HandleTarget::Callback(_) => {
                matches!(carrier, native::HandleCarrier::CallbackHandle)
            }
            _ => matches!(
                carrier,
                native::HandleCarrier::U64 | native::HandleCarrier::USize
            ),
        }
    }

    fn returns_callback_through_memory() -> bool {
        true
    }

    /// The C signature does not tell a handle from any other 64-bit integer, so a returned one arrives as a `bigint`.
    fn lift_handle(value: Expression) -> Expression {
        Expression::invoke(Identifier::known("Number"), [value].into_iter().collect())
    }

    fn read_handle(at: Expression) -> Expression {
        on_module("readHandle", [at])
    }

    fn take_callback_handle(at: Expression) -> Expression {
        on_module("takeCallbackHandle", [at])
    }

    fn future(protocol: &native::AsyncProtocol) -> Option<FutureSymbols<'_>> {
        match protocol {
            native::AsyncProtocol::PollHandle {
                poll,
                complete,
                cancel,
                free,
                panic_message,
                ..
            } => Some(FutureSymbols {
                poll,
                complete,
                cancel,
                free,
                panic_message,
            }),
            native::AsyncProtocol::NativeFuture
            | native::AsyncProtocol::Continuation { .. }
            | native::AsyncProtocol::CallbackCompletion => None,
        }
    }

    fn complete_future(complete: Expression, panic_message: Expression) -> Expression {
        on_module("completeAsync", [complete, panic_message])
    }

    fn closure(closure: &Closure<Self>) -> Option<ClosureImports> {
        match closure.registration() {
            ClosureRegistration::Incoming(_) => {
                let names = node::ClosureNames::new(closure.signature());
                Some(ClosureImports {
                    call: names.call(),
                    free: names.free(),
                })
            }
            ClosureRegistration::Outgoing(_) => None,
        }
    }

    fn callback(declaration: &CallbackDecl<Self>) -> CallbackImports<'_, Self> {
        let protocol = declaration.protocol();
        let names = node::CallbackNames::new(protocol.register().name().as_str());
        let vtable = protocol.vtable();
        CallbackImports {
            create_handle: None,
            free: names.import(vtable.free_slot().as_str()),
            clone: names.import(vtable.clone_slot().as_str()),
            methods: vtable
                .methods()
                .iter()
                .map(|method| CallbackMethodImport {
                    name: method.name(),
                    import: names.import(method.target().as_str()),
                    callable: method.callable(),
                    completion: match method.callable().is_async() {
                        true => Completion::Function(names.complete(method.target().as_str())),
                        false => Completion::None,
                    },
                })
                .collect(),
        }
    }

    fn local_method(declaration: &CallbackDecl<Self>, index: usize) -> Option<String> {
        let protocol = declaration.protocol();
        protocol.vtable().methods().get(index).map(|method| {
            node::CallbackNames::new(protocol.register().name().as_str())
                .local(method.target().as_str())
        })
    }

    fn local_free(declaration: &CallbackDecl<Self>) -> Option<String> {
        let protocol = declaration.protocol();
        Some(
            node::CallbackNames::new(protocol.register().name().as_str())
                .local(protocol.vtable().free_slot().as_str()),
        )
    }
}
