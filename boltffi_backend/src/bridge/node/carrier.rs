use std::fmt;

use crate::{
    bridge::c::{Type, TypeFragment},
    core::{Error, Result},
};

/// The form in which one value passes between JavaScript and C.
///
/// Its text form is one letter, which the JavaScript runtime reads.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Carrier {
    /// No value.
    Void,
    /// A `bool` as one byte.
    Bool,
    /// An `int8_t`.
    I8,
    /// A `uint8_t`.
    U8,
    /// An `int16_t`.
    I16,
    /// A `uint16_t`.
    U16,
    /// An `int32_t`.
    I32,
    /// A `uint32_t`.
    U32,
    /// An `int64_t`, a `bigint` in JavaScript.
    I64,
    /// A `uint64_t`, a `bigint` in JavaScript.
    U64,
    /// An `intptr_t`, a `number` in JavaScript.
    ISize,
    /// A `uintptr_t`, a `number` in JavaScript.
    USize,
    /// A `float`.
    F32,
    /// A `double`.
    F64,
    /// An address or a handle, a `number` in JavaScript.
    Address,
    /// A struct, passed as its address and returned through a leading pointer.
    Memory,
    /// The number of the calling JavaScript environment, which the loader fills in.
    Environment,
}

impl Carrier {
    /// The carrier of a C value of type `ty`.
    pub fn of(ty: &Type) -> Result<Self> {
        Ok(match ty {
            Type::Void => Self::Void,
            Type::Bool => Self::Bool,
            Type::Int8 | Type::StreamPollResult => Self::I8,
            Type::Uint8 => Self::U8,
            Type::Int16 => Self::I16,
            Type::Uint16 => Self::U16,
            Type::Int32 | Type::Status | Type::WaitResult => Self::I32,
            Type::Uint32 => Self::U32,
            Type::Int64 => Self::I64,
            Type::Uint64 => Self::U64,
            Type::Float32 => Self::F32,
            Type::Float64 => Self::F64,
            Type::SignedPointerWidth => Self::ISize,
            Type::PointerWidth => Self::USize,
            Type::CStyleEnum { repr, .. } => Self::of(repr)?,
            Type::FutureHandle
            | Type::ConstPointer(_)
            | Type::MutPointer(_)
            | Type::FunctionPointer { .. } => Self::Address,
            Type::Buffer
            | Type::String
            | Type::Span
            | Type::SpanMut
            | Type::Writeback
            | Type::Option(_)
            | Type::Fallible(_)
            | Type::Closure { .. }
            | Type::CallbackHandle(_)
            | Type::DirectRecord(_) => Self::Memory,
            Type::Named(_) => {
                return Err(Error::UnsupportedBridge {
                    bridge: "node",
                    shape: "opaque named C type",
                });
            }
        })
    }

    /// The C type this carrier has in the signature of a flat function.
    pub fn c_type(self) -> TypeFragment {
        TypeFragment::new(match self {
            Self::Void => "void",
            Self::Bool | Self::U8 => "uint8_t",
            Self::I8 => "int8_t",
            Self::I16 => "int16_t",
            Self::U16 => "uint16_t",
            Self::I32 => "int32_t",
            Self::U32 | Self::Environment => "uint32_t",
            Self::I64 | Self::ISize => "int64_t",
            Self::U64 | Self::USize | Self::Address | Self::Memory => "uint64_t",
            Self::F32 => "float",
            Self::F64 => "double",
        })
    }

    /// The suffix of the C helpers that convert this carrier to and from a JavaScript value.
    pub fn converter(self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::Bool => "bool",
            Self::I8 => "i8",
            Self::U8 => "u8",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I32 => "i32",
            Self::U32 => "u32",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::ISize => "isize",
            Self::USize => "usize",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Address | Self::Memory => "address",
            Self::Environment => "environment",
        }
    }
}

impl fmt::Display for Carrier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Void => "v",
            Self::Bool => "b",
            Self::I8 => "c",
            Self::U8 => "C",
            Self::I16 => "s",
            Self::U16 => "S",
            Self::I32 => "i",
            Self::U32 => "I",
            Self::I64 => "l",
            Self::U64 => "L",
            Self::ISize => "z",
            Self::USize => "Z",
            Self::F32 => "f",
            Self::F64 => "d",
            Self::Address => "p",
            Self::Memory => "m",
            Self::Environment => "e",
        })
    }
}

/// Writes a signature as its return carrier followed by the parameter carriers in parentheses.
pub fn signature(returns: Carrier, parameters: impl IntoIterator<Item = Carrier>) -> String {
    let parameters = parameters
        .into_iter()
        .map(|carrier| carrier.to_string())
        .collect::<String>();
    format!("{returns}({parameters})")
}
