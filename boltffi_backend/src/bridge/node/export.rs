use crate::{
    bridge::c::{
        self, ClosureCall, Expression, Function, Identifier, Parameter, ParameterKind, Statement,
        Type, TypeFragment,
    },
    core::Result,
};

use super::{
    carrier::{self, Carrier},
    contract::CallbackHandles,
    names::ClosureNames,
};

/// One C function that JavaScript calls, with no struct in its signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Export {
    name: Identifier,
    symbol: Identifier,
    parameters: Vec<ExportParameter>,
    returns: Carrier,
    body: Vec<Statement>,
}

/// One parameter of an [`Export`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportParameter {
    name: Identifier,
    carrier: Carrier,
}

/// The arguments a flat function hands to the function below it.
#[derive(Default)]
struct Arguments {
    parameters: Vec<ExportParameter>,
    values: Vec<Expression>,
    polls: bool,
}

impl ExportParameter {
    fn new(name: Identifier, carrier: Carrier) -> Self {
        Self { name, carrier }
    }

    /// The parameter's C name.
    pub fn name(&self) -> &Identifier {
        &self.name
    }

    /// How the parameter's value passes.
    pub fn carrier(&self) -> Carrier {
        self.carrier
    }
}

impl Export {
    /// The name JavaScript calls the function by.
    pub fn name(&self) -> &Identifier {
        &self.name
    }

    /// The symbol the library exports the function as.
    pub fn symbol(&self) -> &Identifier {
        &self.symbol
    }

    /// The function's parameters, without the pointer a struct is returned through.
    pub fn parameters(&self) -> &[ExportParameter] {
        &self.parameters
    }

    /// How the function's result passes.
    pub fn returns(&self) -> Carrier {
        self.returns
    }

    /// The statements of the function.
    pub fn body(&self) -> &[Statement] {
        &self.body
    }

    /// Every C parameter: the pointer a struct is returned through, then the function's own.
    pub fn slots(&self) -> Vec<ExportParameter> {
        (self.returns == Carrier::Memory)
            .then(|| ExportParameter::new(returned(), Carrier::Address))
            .into_iter()
            .chain(self.parameters.iter().cloned())
            .collect()
    }

    /// The C type the function returns.
    pub fn c_returns(&self) -> TypeFragment {
        match self.returns {
            Carrier::Memory => Carrier::Void,
            returns => returns,
        }
        .c_type()
    }

    /// How many arguments JavaScript passes.
    pub fn passed(&self) -> usize {
        self.converted()
            .iter()
            .filter(|(_, index)| index.is_some())
            .count()
    }

    /// Every C parameter with its position among the arguments JavaScript passes. The environment has none, because the loader fills it in.
    pub fn converted(&self) -> Vec<(ExportParameter, Option<usize>)> {
        self.slots()
            .into_iter()
            .scan(0, |next, parameter| {
                let index = (parameter.carrier != Carrier::Environment).then(|| {
                    let index = *next;
                    *next += 1;
                    index
                });
                Some((parameter, index))
            })
            .collect()
    }

    /// Whether an argument has to be a `bigint`, which a conversion can refuse.
    pub fn takes_bigint(&self) -> bool {
        self.parameters
            .iter()
            .any(|parameter| matches!(parameter.carrier, Carrier::I64 | Carrier::U64))
    }

    /// Whether the C function returns a value.
    pub fn returns_value(&self) -> bool {
        !matches!(self.returns, Carrier::Void | Carrier::Memory)
    }

    /// The signature in the text form the JavaScript runtime reads.
    pub fn signature(&self) -> String {
        let returns = match self.returns {
            Carrier::Memory => Carrier::Void,
            returns => returns,
        };
        carrier::signature(returns, self.slots().iter().map(ExportParameter::carrier))
    }

    /// Wraps the function `function` of the C ABI.
    pub(super) fn function(function: &Function, handles: &CallbackHandles) -> Result<Self> {
        let arguments = Arguments::new(function.params(), handles)?;
        let call = Expression::call(
            Identifier::parse(function.name())?,
            c::ArgumentList::from_iter(arguments.values.iter().cloned()),
        );
        Self::new(function.name(), arguments, function.returns(), call)
    }

    /// Calls the slot `slot` of an object that Rust implements, through the table in its handle.
    pub(super) fn local(
        name: String,
        vtable: &Identifier,
        slot: &c::CallbackSlot,
        handles: &CallbackHandles,
    ) -> Result<Self> {
        let mut arguments = Arguments::new(slot.params(), handles)?;
        arguments.parameters.insert(
            0,
            ExportParameter::new(Identifier::parse("boltffi_callback")?, Carrier::Address),
        );
        let call = Expression::new(format!(
            "((const {vtable} *)boltffi_node_callback(boltffi_callback)->vtable)->{}({})",
            slot.name(),
            c::ArgumentList::from_iter(
                std::iter::once(Expression::new(
                    "boltffi_node_callback(boltffi_callback)->handle"
                ))
                .chain(arguments.values.iter().cloned())
            )
        ));
        Self::new(&name, arguments, slot.returns(), call)
    }

    /// Frees an object that Rust implements, and the copy of its handle that JavaScript held.
    pub(super) fn local_free(name: String, vtable: &Identifier) -> Result<Self> {
        Ok(Self {
            symbol: symbol(&name)?,
            name: Identifier::parse(name)?,
            parameters: vec![ExportParameter::new(
                Identifier::parse("boltffi_callback")?,
                Carrier::Address,
            )],
            returns: Carrier::Void,
            body: vec![
                Statement::new(format!(
                    "((const {vtable} *)boltffi_node_callback(boltffi_callback)->vtable)->free(boltffi_node_callback(boltffi_callback)->handle);"
                )),
                Statement::new("free((void *)(uintptr_t)boltffi_callback);"),
            ],
        })
    }

    /// Hands Rust the result of an asynchronous method that JavaScript implements.
    pub(super) fn complete(name: String, payload: Option<&Type>) -> Result<Self> {
        let parameter = |name: &str, carrier| {
            Identifier::parse(name).map(|name| ExportParameter::new(name, carrier))
        };
        let (types, value) = match payload {
            Some(payload) => {
                let ty = TypeFragment::anonymous(payload)?;
                (
                    format!("void *, FfiStatus, {ty}"),
                    format!(", *(const {ty} *)(uintptr_t)payload"),
                )
            }
            None => ("void *, FfiStatus".to_owned(), String::new()),
        };
        Ok(Self {
            symbol: symbol(&name)?,
            name: Identifier::parse(name)?,
            parameters: vec![
                parameter("completion", Carrier::Address)?,
                parameter("context", Carrier::Address)?,
                parameter("code", Carrier::I32)?,
                parameter("payload", Carrier::Address)?,
            ],
            returns: Carrier::Void,
            body: [
                Statement::new("FfiStatus status;"),
                Statement::new("status.code = code;"),
            ]
            .into_iter()
            .chain(
                payload
                    .is_none()
                    .then(|| Statement::new("(void)payload;")),
            )
            .chain([Statement::new(format!(
                "((void (*)({types}))(uintptr_t)completion)((void *)(uintptr_t)context, status{value});"
            ))])
            .collect(),
        })
    }

    fn new(name: &str, arguments: Arguments, returns: &Type, call: Expression) -> Result<Self> {
        let carrier = Carrier::of(returns)?;
        let ty = TypeFragment::anonymous(returns)?;
        let (carrier, body) = match (carrier, returns) {
            (Carrier::Void, _) => (carrier, format!("{call};")),
            (Carrier::Memory, _) => (
                carrier,
                format!("*({ty} *)(uintptr_t){} = {call};", returned()),
            ),
            (_, Type::Status) => (carrier, format!("return {call}.code;")),
            // `poll` answers zero once the future is ready. The runtime, like the wasm one, expects one.
            _ if arguments.polls => (Carrier::I32, format!("return {call} == 0 ? 1 : 0;")),
            (Carrier::Address, _) => (carrier, format!("return (uint64_t)(uintptr_t){call};")),
            _ => (carrier, format!("return ({}){call};", carrier.c_type())),
        };
        Ok(Self {
            name: Identifier::parse(name)?,
            symbol: symbol(name)?,
            parameters: arguments.parameters,
            returns: carrier,
            body: vec![Statement::new(body)],
        })
    }

    /// Reads the returned 64-bit integer as a handle.
    pub(super) fn returning_handle(self) -> Self {
        Self {
            returns: Carrier::Address,
            ..self
        }
    }
}

impl Arguments {
    fn new(parameters: &[Parameter], handles: &CallbackHandles) -> Result<Self> {
        parameters
            .iter()
            .try_fold(Self::default(), |mut arguments, parameter| {
                arguments.push(parameter, handles)?;
                Ok(arguments)
            })
    }

    /// Names the next parameter by its position. The name a user chose could be the one of a macro in a system header.
    fn next_name(&self) -> Result<Identifier> {
        Identifier::parse(format!("argument_{}", self.parameters.len()))
    }

    fn push(&mut self, parameter: &Parameter, handles: &CallbackHandles) -> Result<()> {
        let name = self.next_name()?;
        let value = match parameter.kind() {
            ParameterKind::Continuation { result } => {
                let (kind, continuation) = match result {
                    Type::StreamPollResult => ("BOLTFFI_NODE_STREAM", "boltffi_node_stream_wake"),
                    _ => {
                        self.polls = true;
                        ("BOLTFFI_NODE_FUTURE", "boltffi_node_future_wake")
                    }
                };
                let handle = self
                    .parameters
                    .first()
                    .map(|handle| handle.name.to_string());
                let environment = Identifier::parse("boltffi_environment")?;
                self.values.extend([
                    Expression::new(format!(
                        "boltffi_node_wake({environment}, {kind}, (uint64_t){})",
                        handle.unwrap_or_else(|| "0".to_owned())
                    )),
                    Expression::new(continuation),
                ]);
                self.parameters
                    .push(ExportParameter::new(environment, Carrier::Environment));
                return Ok(());
            }
            ParameterKind::Closure { call, .. } => self.handle(name, closure_handle(call)),
            ParameterKind::Callback(Type::CallbackHandle(id)) => {
                let handle = handles.name(*id)?;
                self.handle(name, handle)
            }
            ParameterKind::Class { ty, .. } => {
                let value = Expression::cast(
                    TypeFragment::anonymous(ty)?,
                    Expression::identifier(name.clone()),
                );
                self.parameters
                    .push(ExportParameter::new(name, Carrier::Address));
                value
            }
            _ => {
                return parameter
                    .slots()
                    .iter()
                    .try_for_each(|slot| self.slot(slot.ty()));
            }
        };
        self.values.push(value);
        Ok(())
    }

    fn handle(&mut self, name: Identifier, constructor: String) -> Expression {
        let value = Expression::new(format!("{constructor}({name})"));
        self.parameters
            .push(ExportParameter::new(name, Carrier::Address));
        value
    }

    fn slot(&mut self, ty: &Type) -> Result<()> {
        let name = self.next_name()?;
        let carrier = Carrier::of(ty)?;
        let fragment = TypeFragment::anonymous(ty)?;
        let value = match (carrier, ty) {
            (Carrier::Memory, _) => {
                Expression::new(format!("*(const {fragment} *)(uintptr_t){name}"))
            }
            (Carrier::Address, _) => Expression::new(format!("({fragment})(uintptr_t){name}")),
            (Carrier::Bool, _) => Expression::new(format!("{name} != 0")),
            _ => Expression::cast(fragment, Expression::identifier(name.clone())),
        };
        self.values.push(value);
        self.parameters.push(ExportParameter::new(
            name,
            match carrier {
                Carrier::Memory => Carrier::Address,
                carrier => carrier,
            },
        ));
        Ok(())
    }
}

fn closure_handle(call: &ClosureCall) -> String {
    ClosureNames::new(call.signature()).handle()
}

fn symbol(name: &str) -> Result<Identifier> {
    Identifier::parse(format!("boltffi_node_{name}"))
}

fn returned() -> Identifier {
    Identifier::parse("boltffi_returned").expect("a static C identifier is valid")
}
