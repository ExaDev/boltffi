use askama::Template as AskamaTemplate;
use boltffi_binding::{Crossing, DirectValueType, EnumDecl, Primitive, Signature, TypeRef};

use crate::core::{Error, RenderContext, Result};

use super::super::surface::{ClosureImports, Placement, TypeScriptSurface};
use super::super::{
    name_style::Name,
    syntax::{ArgumentList, Expression, Identifier, StringLiteral, TypeName},
};
use super::{foreign_return::ForeignReturn, imported::Parameter as ImportedParameter};

#[derive(AskamaTemplate)]
#[template(path = "target/typescript/closure.ts", escape = "none")]
pub struct ClosureAdapter {
    name: TypeName,
    registry_name: StringLiteral,
    registry: Identifier,
    register: Identifier,
    unregister: Identifier,
    call_import: StringLiteral,
    free_import: StringLiteral,
    parameters: Vec<Parameter>,
    invocation: Expression,
    returns: ForeignReturn,
    /// Whether a registered closure needs a handle that names its environment.
    native: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Parameter {
    signature: String,
    imported: ImportedParameter,
}

impl ClosureAdapter {
    pub fn from_parts<S: TypeScriptSurface>(
        invoke: &Signature<S>,
        imports: &ClosureImports,
        context: &RenderContext<S>,
    ) -> Result<Option<Self>> {
        let Some(parameters) = invoke
            .params()
            .iter()
            .map(|parameter| {
                let signature = match parameter.crossing() {
                    Crossing::Direct(DirectValueType::Primitive(primitive)) => {
                        Self::primitive_signature(*primitive).map(str::to_owned)
                    }
                    Crossing::Direct(DirectValueType::Record(id)) => context
                        .record(*id)
                        .map(|record| Name::new(record.name()).type_name().to_string())
                        .ok_or(Error::UnsupportedTarget {
                            target: "typescript",
                            shape: "closure record without declaration",
                        }),
                    Crossing::Direct(DirectValueType::Enum(id)) => context
                        .enumeration(*id)
                        .map(|enumeration| Name::new(enumeration.name()).type_name().to_string())
                        .ok_or(Error::UnsupportedTarget {
                            target: "typescript",
                            shape: "closure enum without declaration",
                        }),
                    Crossing::Encoded(encoded)
                        if S::placement(encoded.shape()) == Placement::Span =>
                    {
                        Self::type_signature(encoded.ty(), context)
                    }
                    _ => return Ok(None),
                }?;
                Ok(Some(Parameter {
                    signature,
                    imported: ImportedParameter::from_declaration(parameter, context)?,
                }))
            })
            .collect::<Result<Option<Vec<_>>>>()?
        else {
            return Ok(None);
        };
        if invoke.is_async() {
            return Ok(None);
        }
        let Some(return_signature) = Self::return_signature(invoke, context)? else {
            return Ok(None);
        };
        let returns = ForeignReturn::new(invoke.returns(), invoke.error(), context)?;
        let parameter_signature = parameters
            .iter()
            .map(|parameter| parameter.signature.as_str())
            .collect::<String>();
        let public_signature = match (parameter_signature.is_empty(), return_signature.is_empty()) {
            (true, true) => "Void".to_owned(),
            (true, false) => format!("To{return_signature}"),
            (false, true) => parameter_signature,
            (false, false) => format!("{parameter_signature}To{return_signature}"),
        };
        let closure_name = format!("Closure{public_signature}");
        let name = TypeName::named(&closure_name);
        let registry = Identifier::parse(format!("_closure{public_signature}Registry"))?;
        let register = Identifier::parse(format!("registerClosure{public_signature}"))?;
        let unregister = Identifier::parse(format!("unregisterClosure{public_signature}"))?;
        let callback = Identifier::known("callback");
        let arguments = parameters
            .iter()
            .map(|parameter| parameter.imported.argument.clone())
            .collect::<ArgumentList>();
        let invocation = Expression::invoke(callback, arguments);
        Ok(Some(Self {
            name,
            registry_name: StringLiteral::new(&closure_name),
            registry,
            register,
            unregister,
            call_import: StringLiteral::new(&imports.call),
            free_import: StringLiteral::new(&imports.free),
            parameters,
            invocation,
            returns,
            native: S::HANDLE_NAMES_ENVIRONMENT,
        }))
    }

    pub fn render_all<'bindings, S: TypeScriptSurface>(
        closures: impl IntoIterator<Item = (&'bindings Signature<S>, ClosureImports)>,
        context: &RenderContext<S>,
    ) -> Result<String> {
        closures
            .into_iter()
            .map(|(invoke, imports)| Self::from_parts(invoke, &imports, context))
            .filter_map(|adapter| match adapter {
                Ok(Some(adapter)) => Some(adapter.render().map_err(Into::into)),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            })
            .collect::<Result<Vec<_>>>()
            .map(|adapters| adapters.join("\n\n"))
    }

    pub fn parameter_type(&self) -> TypeName {
        self.name.clone()
    }

    pub fn unregister(&self) -> &Identifier {
        &self.unregister
    }

    pub fn register(&self) -> Identifier {
        self.register.clone()
    }

    fn return_signature<S: TypeScriptSurface>(
        invoke: &Signature<S>,
        context: &RenderContext<S>,
    ) -> Result<Option<String>> {
        let plan = invoke.returns();
        match invoke.error() {
            Some(error) if S::placement(error.shape()) == Placement::Buffer => {
                return match plan {
                    Some(Crossing::Direct(DirectValueType::Primitive(Primitive::I32))) => Ok(Some(
                        format!("ResultI32Err{}", Self::type_signature(error.ty(), context)?),
                    )),
                    _ => Ok(None),
                };
            }
            Some(_) => return Ok(None),
            None => {}
        }
        Ok(Some(match plan {
            None => String::new(),
            Some(Crossing::Direct(DirectValueType::Primitive(primitive))) => {
                Self::primitive_signature(*primitive)?.to_owned()
            }
            Some(Crossing::Direct(DirectValueType::Enum(id))) => {
                let enumeration = context.enumeration(*id).ok_or(Error::UnsupportedTarget {
                    target: "typescript",
                    shape: "closure enum without declaration",
                })?;
                let EnumDecl::CStyle(enumeration) = enumeration else {
                    return Ok(None);
                };
                Name::new(enumeration.name()).type_name().to_string()
            }
            Some(Crossing::Direct(DirectValueType::Record(id))) => match context.record(*id) {
                Some(record @ boltffi_binding::RecordDecl::Direct(_)) => {
                    Name::new(record.name()).type_name().to_string()
                }
                Some(_) => return Ok(None),
                None => {
                    return Err(Error::UnsupportedTarget {
                        target: "typescript",
                        shape: "closure record without declaration",
                    });
                }
            },
            Some(Crossing::Encoded(encoded))
                if S::placement(encoded.shape()) == Placement::Buffer =>
            {
                Self::type_signature(encoded.ty(), context)?
            }
            _ => return Ok(None),
        }))
    }

    fn primitive_signature(primitive: Primitive) -> Result<&'static str> {
        match primitive {
            Primitive::Bool => Ok("Bool"),
            Primitive::I8 => Ok("I8"),
            Primitive::U8 => Ok("U8"),
            Primitive::I16 => Ok("I16"),
            Primitive::U16 => Ok("U16"),
            Primitive::I32 => Ok("I32"),
            Primitive::U32 => Ok("U32"),
            Primitive::I64 => Ok("I64"),
            Primitive::U64 => Ok("U64"),
            Primitive::ISize => Ok("ISize"),
            Primitive::USize => Ok("USize"),
            Primitive::F32 => Ok("F32"),
            Primitive::F64 => Ok("F64"),
        }
    }

    fn type_signature<S: TypeScriptSurface>(
        ty: &TypeRef,
        context: &RenderContext<S>,
    ) -> Result<String> {
        Ok(match ty {
            TypeRef::Primitive(primitive) => Self::primitive_signature(*primitive)?.to_owned(),
            TypeRef::String => "String".to_owned(),
            TypeRef::Bytes => "Bytes".to_owned(),
            TypeRef::Record(id) => context
                .record(*id)
                .map(|record| Name::new(record.name()).type_name().to_string())
                .ok_or(Error::UnsupportedTarget {
                    target: "typescript",
                    shape: "closure record without declaration",
                })?,
            TypeRef::Enum(id) => context
                .enumeration(*id)
                .map(|enumeration| Name::new(enumeration.name()).type_name().to_string())
                .ok_or(Error::UnsupportedTarget {
                    target: "typescript",
                    shape: "closure enum without declaration",
                })?,
            TypeRef::Optional(inner) => format!("Opt{}", Self::type_signature(inner, context)?),
            _ => {
                return Err(Error::UnsupportedTarget {
                    target: "typescript",
                    shape: "closure public signature type",
                });
            }
        })
    }
}
