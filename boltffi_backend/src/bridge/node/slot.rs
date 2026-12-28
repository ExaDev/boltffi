use crate::{
    bridge::c::{
        self, Callback, CallbackSlot, ClosureCall, Expression, Identifier, Parameter,
        ParameterKind, Statement, Type, TypeFragment,
    },
    core::Result,
};

use super::{
    carrier::{self, Carrier},
    names::{CallbackNames, ClosureNames},
};

/// The first slot that belongs to the bound crate. The ones below carry wakes.
pub const FIRST_SLOT: usize = 2;

/// One C function that Rust calls and JavaScript implements.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Slot {
    index: usize,
    import: String,
    function: Identifier,
    kind: SlotKind,
    parameters: Vec<SlotParameter>,
    returns: Type,
    c_returns: TypeFragment,
    signature: String,
}

/// What happens to a call that reaches a [`Slot`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SlotKind {
    /// The caller waits for the result.
    Call,
    /// The caller waits until JavaScript has started the call, which completes later through `complete`.
    Start {
        /// The type of the value the completion function takes after the status.
        payload: Option<TypeFragment>,
        /// Whether that value has room for an error message.
        fallible: bool,
    },
    /// The caller counts one more owner of the object and goes on.
    Retain,
    /// The caller counts one owner less and goes on.
    Release,
}

/// One C parameter of a [`Slot`], and the 64-bit word that carries it to JavaScript.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SlotParameter {
    name: Identifier,
    declaration: Statement,
    word: Expression,
}

/// The C functions behind one callback trait, and the table that lists them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CallbackTable {
    /// The C type of the table.
    pub vtable: Identifier,
    /// The static table.
    pub table: Identifier,
    /// The function that turns a JavaScript handle into a callback handle.
    pub handle: Identifier,
    /// The function that registers the table with Rust.
    pub register: Identifier,
    /// The function that binds a JavaScript handle to the registered table.
    pub create: Identifier,
    /// Table fields with the function each one points at.
    pub fields: Vec<(Identifier, Identifier)>,
}

/// The C functions behind one closure signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosureTable {
    /// The C struct that carries the closure.
    pub carrier: TypeFragment,
    /// The function that turns a JavaScript handle into that struct.
    pub handle: Identifier,
    /// The function that calls the closure.
    pub call: Identifier,
    /// The function that frees the closure.
    pub release: Identifier,
}

/// One C argument a slot receives after the handle.
struct Argument {
    ty: Type,
    carrier: Carrier,
}

impl Argument {
    fn all<'parameter>(
        parameters: impl IntoIterator<Item = &'parameter Parameter>,
    ) -> Result<Vec<Self>> {
        parameters
            .into_iter()
            .flat_map(|parameter| {
                let class = matches!(parameter.kind(), ParameterKind::Class { .. });
                parameter
                    .slots()
                    .into_iter()
                    .map(move |slot| (class, slot.ty().clone()))
            })
            .map(|(class, ty)| {
                Ok(Self {
                    // A handle is a number in JavaScript, also where C carries it as a 64-bit integer.
                    carrier: match class {
                        true => Carrier::Address,
                        false => Carrier::of(&ty)?,
                    },
                    ty,
                })
            })
            .collect()
    }
}

impl SlotParameter {
    fn new(name: &str, ty: &Type) -> Result<Self> {
        let identifier = Identifier::escape(name)?;
        let word = match Carrier::of(ty)? {
            Carrier::Memory => format!("(uint64_t)(uintptr_t)&{identifier}"),
            Carrier::Address => format!("(uint64_t)(uintptr_t){identifier}"),
            Carrier::F32 | Carrier::F64 => format!("boltffi_node_word((double){identifier})"),
            Carrier::I8 | Carrier::I16 | Carrier::I32 | Carrier::I64 | Carrier::ISize => match ty {
                Type::Status => format!("(uint64_t)(int64_t){identifier}.code"),
                _ => format!("(uint64_t)(int64_t){identifier}"),
            },
            _ => format!("(uint64_t){identifier}"),
        };
        Ok(Self {
            name: identifier,
            declaration: TypeFragment::declaration(ty, name)?,
            word: Expression::new(word),
        })
    }

    /// The parameter's C name.
    pub fn name(&self) -> &Identifier {
        &self.name
    }

    /// The parameter as C declares it.
    pub fn declaration(&self) -> &Statement {
        &self.declaration
    }

    /// The parameter as one 64-bit word.
    pub fn word(&self) -> &Expression {
        &self.word
    }
}

impl Slot {
    /// The number JavaScript receives with each call.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The name JavaScript installs its implementation under.
    pub fn import(&self) -> &str {
        &self.import
    }

    /// The C function.
    pub fn function(&self) -> &Identifier {
        &self.function
    }

    /// The C parameters, the handle first.
    pub fn parameters(&self) -> &[SlotParameter] {
        &self.parameters
    }

    /// The signature in the text form the JavaScript runtime reads.
    pub fn signature(&self) -> &str {
        &self.signature
    }

    /// The C type the function returns.
    pub fn c_returns(&self) -> &TypeFragment {
        &self.c_returns
    }

    /// Whether the function returns a value.
    pub fn returns_value(&self) -> bool {
        self.returns != Type::Void
    }

    /// Whether the returned struct has room for an error message.
    pub fn returns_fallible(&self) -> bool {
        matches!(self.returns, Type::Fallible(_))
    }

    /// Whether the caller waits for the result.
    pub fn calls(&self) -> bool {
        matches!(self.kind, SlotKind::Call)
    }

    /// Whether the function counts one more owner.
    pub fn retains(&self) -> bool {
        matches!(self.kind, SlotKind::Retain)
    }

    /// The C type of the value an asynchronous call completes with.
    pub fn payload(&self) -> Option<&TypeFragment> {
        match &self.kind {
            SlotKind::Start { payload, .. } => payload.as_ref(),
            _ => None,
        }
    }

    /// The completion function an asynchronous call receives, then its context.
    pub fn completion(&self) -> Option<(&Identifier, &Identifier)> {
        match (&self.kind, self.parameters.as_slice()) {
            (SlotKind::Start { .. }, [.., completion, context]) => {
                Some((completion.name(), context.name()))
            }
            _ => None,
        }
    }

    /// Whether the value an asynchronous call completes with has room for an error message.
    pub fn payload_fallible(&self) -> bool {
        matches!(self.kind, SlotKind::Start { fallible: true, .. })
    }

    /// `handle` is the type of the first C parameter, which names the JavaScript object.
    fn new(
        index: usize,
        import: String,
        kind: SlotKind,
        handle: Type,
        arguments: Vec<Argument>,
        returns: Type,
    ) -> Result<Self> {
        let (types, carriers): (Vec<_>, Vec<_>) = std::iter::once(Argument {
            ty: handle,
            carrier: Carrier::Address,
        })
        .chain(arguments)
        .map(|argument| (argument.ty, argument.carrier))
        .unzip();
        Ok(Self {
            index,
            function: Identifier::parse(format!("boltffi_node_{import}"))?,
            import,
            parameters: types
                .iter()
                .enumerate()
                .map(|(position, ty)| SlotParameter::new(&format!("argument_{position}"), ty))
                .collect::<Result<_>>()?,
            signature: carrier::signature(Carrier::of(&returns)?, carriers),
            c_returns: TypeFragment::anonymous(&returns)?,
            returns,
            kind,
        })
    }
}

impl CallbackTable {
    pub(super) fn new(callback: &Callback, slots: &mut Vec<Slot>) -> Result<Self> {
        let names = CallbackNames::new(callback.register().name());
        let mut fields = Vec::new();
        let mut push = |name: &str, kind, arguments, returns| {
            let slot = Slot::new(
                FIRST_SLOT + slots.len(),
                names.import(name),
                kind,
                Type::Uint64,
                arguments,
                returns,
            )?;
            fields.push((Identifier::parse(name)?, slot.function().clone()));
            slots.push(slot);
            Ok::<_, crate::core::Error>(())
        };
        push("free", SlotKind::Release, Vec::new(), Type::Void)?;
        push("clone", SlotKind::Retain, Vec::new(), Type::Uint64)?;
        callback.methods().iter().try_for_each(|method| {
            push(
                method.name().as_str(),
                Self::kind(method)?,
                Argument::all(method.params().iter().chain(method.completion()))?,
                method.returns().clone(),
            )
        })?;
        Ok(Self {
            vtable: Identifier::parse(callback.vtable().name())?,
            table: Identifier::parse(format!("{}_table", names.handle()))?,
            handle: Identifier::parse(names.handle())?,
            register: Identifier::parse(callback.register().name())?,
            create: Identifier::parse(callback.create_handle().name())?,
            fields,
        })
    }

    fn kind(method: &CallbackSlot) -> Result<SlotKind> {
        Ok(match method.completion().map(c::Parameter::kind) {
            Some(c::ParameterKind::CallbackCompletion { payload }) => SlotKind::Start {
                payload: payload.as_ref().map(TypeFragment::anonymous).transpose()?,
                fallible: matches!(payload, Some(Type::Fallible(_))),
            },
            _ => SlotKind::Call,
        })
    }
}

impl ClosureTable {
    pub(super) fn new(call: &ClosureCall, slots: &mut Vec<Slot>) -> Result<Self> {
        let names = ClosureNames::new(call.signature());
        let context = || Type::MutPointer(Box::new(Type::Void));
        let invoke = Slot::new(
            FIRST_SLOT + slots.len(),
            names.call(),
            SlotKind::Call,
            context(),
            Argument::all(call.parameters())?,
            call.returns().clone(),
        )?;
        let release = Slot::new(
            FIRST_SLOT + slots.len() + 1,
            names.free(),
            SlotKind::Release,
            context(),
            Vec::new(),
            Type::Void,
        )?;
        let table = Self {
            carrier: TypeFragment::anonymous(call.carrier())?,
            handle: Identifier::parse(names.handle())?,
            call: invoke.function().clone(),
            release: release.function().clone(),
        };
        slots.extend([invoke, release]);
        Ok(table)
    }
}
