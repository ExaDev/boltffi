use std::fmt;

use boltffi_binding::FieldKey;

use crate::core::Result;

use super::super::name_style::Name;
use super::{Expression, Identifier, TypeName};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum PropertyKey {
    Named(Identifier),
    Position(u32),
}

impl PropertyKey {
    pub fn from_field(field: &FieldKey) -> Result<Self> {
        match field {
            FieldKey::Named(name) => Ok(Self::Named(Name::new(name).identifier()?)),
            FieldKey::Position(position) => Ok(Self::Position(*position)),
        }
    }

    /// The key of a field in the payload of an enum variant, where `tag` names the variant.
    pub fn from_variant_field(field: &FieldKey) -> Result<Self> {
        match Self::from_field(field)? {
            Self::Named(name) if name == Identifier::known("tag") => {
                Ok(Self::Named(Identifier::known("_tag")))
            }
            key => Ok(key),
        }
    }

    pub fn access(&self, receiver: Expression) -> Result<Expression> {
        match self {
            Self::Named(identifier) => Ok(Expression::property(receiver, identifier.clone())),
            Self::Position(position) => Identifier::parse(format!("value{position}"))
                .map(|identifier| Expression::property(receiver, identifier)),
        }
    }

    /// Whether a field with this key is what an error says about itself. `None` means that a field has the name but holds something else.
    pub fn is_message(&self, ty: &TypeName) -> Option<bool> {
        match *self == Self::Named(Identifier::known("message")) {
            true => (*ty == TypeName::string()).then_some(true),
            false => Some(false),
        }
    }

    pub fn local(&self) -> Result<Identifier> {
        match self {
            Self::Named(identifier) => Ok(identifier.clone()),
            Self::Position(position) => Identifier::parse(format!("__boltffiField{position}")),
        }
    }
}

impl fmt::Display for PropertyKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(identifier) => identifier.fmt(formatter),
            Self::Position(position) => write!(formatter, "value{position}"),
        }
    }
}
