use boltffi_binding::{Crossing, DirectValueType, Encoded, EnumDecl, WritePlan};

use crate::core::{Error, RenderContext, Result};

use super::super::surface::{OptionCarrier, Placement, TypeScriptSurface};
use super::super::{
    codec::{SizeKind, Sizer, Writer},
    name_style::Name,
    primitive::Scalar,
    syntax::{ArgumentList, Expression, Identifier, Statement, TypeName},
};
use super::{
    Type,
    direct_vector::DirectVector,
    returned::{FallibleLayout, Layout, ReturnedRecord},
    scalar_option::{ScalarOption, TaggedOption},
};

/// The result a JavaScript implementation of a callback or closure hands
/// back to Rust.
///
/// The import either returns it as one value or
/// writes it through the pointer Rust passes as the first argument.
pub struct ForeignReturn {
    public: TypeName,
    carrier: TypeName,
    written: bool,
    binds_result: bool,
    statements: Vec<Statement>,
    recovery: Vec<Statement>,
    /// Bytes the written result takes.
    size: u64,
}

enum Stored {
    Nothing,
    Primitive(Scalar),
    Option(TaggedOption),
    Record(ReturnedRecord),
    Encoded(WritePlan),
    Vector(DirectVector),
}

impl ForeignReturn {
    pub fn new<S: TypeScriptSurface>(
        plan: Option<&Crossing<S>>,
        error: Option<&Encoded<S>>,
        context: &RenderContext<S>,
    ) -> Result<Self> {
        match error {
            None => Self::infallible(plan, context),
            Some(error) if S::placement(error.shape()) == Placement::Buffer => Self::fallible(
                plan,
                Type::from_ref(error.ty(), context)?,
                error.write(),
                context,
            ),
            Some(_) => Err(Self::unsupported("foreign return error shape")),
        }
    }

    pub fn public(&self) -> &TypeName {
        &self.public
    }

    pub fn carrier(&self) -> &TypeName {
        &self.carrier
    }

    /// Whether the import takes the pointer it writes the result through.
    pub fn written(&self) -> bool {
        self.written
    }

    /// Whether the statements read the implementation's result as `result`.
    pub fn binds_result(&self) -> bool {
        self.binds_result
    }

    pub fn statements(&self) -> &[Statement] {
        &self.statements
    }

    /// What the import hands back when the implementation throws `error`.
    pub fn recovery(&self) -> &[Statement] {
        &self.recovery
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// The result of an implementation that always hands it back through memory, as an asynchronous one does.
    pub fn through_memory<S: TypeScriptSurface>(
        plan: Option<&Crossing<S>>,
        error: Option<&Encoded<S>>,
        context: &RenderContext<S>,
    ) -> Result<Self> {
        match error {
            Some(_) => Self::new(plan, error, context),
            None => {
                let (public, stored) = Self::success(plan, context)?;
                Self::stored(public, &stored, context)
            }
        }
    }

    /// The pointer Rust passes for the import to write its result through.
    pub fn pointer() -> Identifier {
        Identifier::known("returned")
    }

    fn infallible<S: TypeScriptSurface>(
        plan: Option<&Crossing<S>>,
        context: &RenderContext<S>,
    ) -> Result<Self> {
        let result = Expression::identifier(Identifier::known("result"));
        let returned = |public: TypeName, carrier: TypeName, value: Expression| Self {
            public,
            carrier,
            written: false,
            binds_result: true,
            statements: vec![Statement::return_value(value)],
            recovery: Vec::new(),
            size: 0,
        };
        match plan {
            None => Ok(Self {
                public: TypeName::void(),
                carrier: TypeName::void(),
                written: false,
                binds_result: false,
                statements: Vec::new(),
                recovery: Vec::new(),
                size: 0,
            }),
            Some(Crossing::Direct(DirectValueType::Primitive(primitive))) => {
                let scalar = Scalar::new::<S>(*primitive)?;
                Ok(returned(
                    scalar.ty(),
                    scalar.carrier_type(),
                    scalar.lower(result),
                ))
            }
            Some(Crossing::Direct(DirectValueType::Enum(id))) => {
                let (public, scalar) = Self::enumeration(*id, context)?;
                Ok(returned(public, scalar.carrier_type(), result))
            }
            Some(Crossing::Direct(DirectValueType::Record(id))) => {
                let record = ReturnedRecord::new(*id, context)?;
                match record.scalar() {
                    Some(scalar) => Ok(returned(
                        record.ty().clone(),
                        scalar.carrier_type(),
                        record.lower(result)?,
                    )),
                    None => Ok(Self::stored(
                        record.ty().clone(),
                        &Stored::Record(record),
                        context,
                    )?),
                }
            }
            Some(Crossing::Encoded(encoded))
                if S::placement(encoded.shape()) == Placement::Buffer =>
            {
                Self::stored(
                    Type::from_ref(encoded.ty(), context)?,
                    &Stored::Encoded(encoded.write().clone()),
                    context,
                )
            }
            Some(Crossing::ScalarOption { primitive, .. })
                if S::OPTION == OptionCarrier::Tagged =>
            {
                let option = TaggedOption::new::<S>(*primitive)?;
                Self::stored(option.ty(), &Stored::Option(option), context)
            }
            Some(Crossing::ScalarOption { primitive, .. }) => {
                let option = ScalarOption::new(*primitive)?;
                Ok(returned(
                    Scalar::new::<S>(*primitive)?.ty().nullable(),
                    option.carrier_type(),
                    Expression::call(
                        Expression::identifier(Identifier::known("_module")),
                        option.pack_method(),
                        [result].into_iter().collect::<ArgumentList>(),
                    ),
                ))
            }
            Some(Crossing::DirectVec { element, .. }) => {
                let vector = DirectVector::outgoing(element, context)?;
                Self::stored(vector.return_type(), &Stored::Vector(vector), context)
            }
            _ => Err(Self::unsupported("foreign return")),
        }
    }

    fn fallible<S: TypeScriptSurface>(
        plan: Option<&Crossing<S>>,
        error: TypeName,
        error_codec: &WritePlan,
        context: &RenderContext<S>,
    ) -> Result<Self> {
        let (success, stored) = Self::success(plan, context)?;
        let layout = FallibleLayout::new::<S>(stored.layout::<S>());
        let returned = Expression::identifier(Self::pointer());
        let success_value = Identifier::known("success");
        let error_value = Identifier::known("error");
        let success_statements = stored
            .write(
                layout.success(returned.clone()),
                Expression::identifier(success_value.clone()),
                context,
            )?
            .into_iter()
            .chain(std::iter::once(Self::runtime(
                Identifier::known("returnSuccess"),
                [returned.clone(), layout.error(returned.clone())],
            )))
            .collect();
        let error_statements = Stored::Encoded(error_codec.clone())
            .write(
                layout.error(returned.clone()),
                Expression::identifier(error_value.clone()),
                context,
            )?
            .into_iter()
            .chain(std::iter::once(Self::runtime(
                Identifier::known("returnFailure"),
                [returned.clone()],
            )))
            .collect();
        let unexpected = Identifier::known("errorWriter");
        Ok(Self {
            public: TypeName::union(
                success.clone(),
                TypeName::union(
                    TypeName::generic("WireResult", [success, error]),
                    TypeName::named("Error"),
                ),
            ),
            carrier: TypeName::void(),
            written: true,
            binds_result: true,
            statements: vec![Statement::expression(Expression::invoke(
                Identifier::known("matchWireResult"),
                [
                    Expression::identifier(Identifier::known("result")),
                    Expression::statements_lambda(success_value, success_statements),
                    Expression::statements_lambda(error_value, error_statements),
                ]
                .into_iter()
                .collect::<ArgumentList>(),
            ))],
            recovery: vec![
                Statement::constant(
                    unexpected.clone(),
                    Expression::invoke(
                        Identifier::known("writeUnexpectedCallbackError"),
                        [
                            Expression::identifier(Identifier::known("_module")),
                            Expression::identifier(Identifier::known("error")),
                        ]
                        .into_iter()
                        .collect::<ArgumentList>(),
                    ),
                ),
                Self::runtime(
                    Identifier::known("returnBuffer"),
                    [
                        layout.error(returned.clone()),
                        Expression::identifier(unexpected),
                    ],
                ),
                Self::runtime(Identifier::known("returnFailure"), [returned]),
            ],
            size: layout.size(),
        })
    }

    fn success<S: TypeScriptSurface>(
        plan: Option<&Crossing<S>>,
        context: &RenderContext<S>,
    ) -> Result<(TypeName, Stored)> {
        match plan {
            None => Ok((TypeName::void(), Stored::Nothing)),
            Some(Crossing::Direct(DirectValueType::Primitive(primitive))) => {
                let scalar = Scalar::new::<S>(*primitive)?;
                Ok((scalar.ty(), Stored::Primitive(scalar)))
            }
            Some(Crossing::Direct(DirectValueType::Enum(id))) => {
                let (public, scalar) = Self::enumeration(*id, context)?;
                Ok((public, Stored::Primitive(scalar)))
            }
            Some(Crossing::Direct(DirectValueType::Record(id))) => {
                let record = ReturnedRecord::new(*id, context)?;
                Ok((record.ty().clone(), Stored::Record(record)))
            }
            Some(Crossing::Encoded(encoded))
                if S::placement(encoded.shape()) == Placement::Buffer =>
            {
                Ok((
                    Type::from_ref(encoded.ty(), context)?,
                    Stored::Encoded(encoded.write().clone()),
                ))
            }
            Some(Crossing::DirectVec { element, .. }) => {
                let vector = DirectVector::outgoing(element, context)?;
                Ok((vector.return_type(), Stored::Vector(vector)))
            }
            Some(Crossing::ScalarOption { primitive, .. })
                if S::OPTION == OptionCarrier::Tagged =>
            {
                let option = TaggedOption::new::<S>(*primitive)?;
                Ok((option.ty(), Stored::Option(option)))
            }
            _ => Err(Self::unsupported("foreign fallible success")),
        }
    }

    fn stored<S: TypeScriptSurface>(
        public: TypeName,
        stored: &Stored,
        context: &RenderContext<S>,
    ) -> Result<Self> {
        Ok(Self {
            public,
            carrier: TypeName::void(),
            written: true,
            binds_result: true,
            statements: stored.write(
                Expression::identifier(Self::pointer()),
                Expression::identifier(Identifier::known("result")),
                context,
            )?,
            recovery: Vec::new(),
            size: stored.layout::<S>().size(),
        })
    }

    fn enumeration<S: TypeScriptSurface>(
        id: boltffi_binding::EnumId,
        context: &RenderContext<S>,
    ) -> Result<(TypeName, Scalar)> {
        let enumeration = context
            .enumeration(id)
            .ok_or_else(|| Self::unsupported("foreign return enum without declaration"))?;
        let EnumDecl::CStyle(enumeration) = enumeration else {
            return Err(Self::unsupported("direct data enum foreign return"));
        };
        Ok((
            Name::new(enumeration.name()).type_name(),
            Scalar::new::<S>(enumeration.repr().primitive())?,
        ))
    }

    fn runtime<const N: usize>(method: Identifier, arguments: [Expression; N]) -> Statement {
        Statement::expression(Expression::call(
            Expression::identifier(Identifier::known("_module")),
            method,
            arguments.into_iter().collect::<ArgumentList>(),
        ))
    }

    fn unsupported(shape: &'static str) -> Error {
        Error::UnsupportedTarget {
            target: "typescript",
            shape,
        }
    }
}

impl Stored {
    fn layout<S: TypeScriptSurface>(&self) -> Layout {
        match self {
            Self::Nothing => Layout::UNIT,
            Self::Primitive(scalar) => Layout::primitive::<S>(scalar.primitive()),
            Self::Option(option) => option.layout(),
            Self::Record(record) => record.layout(),
            Self::Encoded(_) | Self::Vector(_) => S::BUFFER,
        }
    }

    fn write<S: TypeScriptSurface>(
        &self,
        at: Expression,
        value: Expression,
        context: &RenderContext<S>,
    ) -> Result<Vec<Statement>> {
        match self {
            Self::Nothing => Ok(Vec::new()),
            Self::Primitive(scalar) => Ok(vec![Statement::expression(Expression::call(
                Expression::call(
                    Expression::identifier(Identifier::known("_module")),
                    Identifier::known("writerFromMemory"),
                    [
                        at,
                        Expression::integer(Layout::primitive::<S>(scalar.primitive()).size()),
                    ]
                    .into_iter()
                    .collect::<ArgumentList>(),
                ),
                scalar.write_method(),
                [value].into_iter().collect::<ArgumentList>(),
            ))]),
            Self::Option(option) => Ok(vec![option.write(at, value)]),
            Self::Record(record) => Ok(vec![record.write(at, value)]),
            Self::Encoded(codec) => Self::encoded(codec, at, value, context),
            Self::Vector(vector) => {
                let allocation = Identifier::known("allocation");
                Ok(vec![
                    Statement::constant(allocation.clone(), vector.allocation(value)),
                    ForeignReturn::runtime(
                        vector.return_method(),
                        [at, Expression::identifier(allocation)],
                    ),
                ])
            }
        }
    }

    fn encoded<S: TypeScriptSurface>(
        codec: &WritePlan,
        at: Expression,
        value: Expression,
        context: &RenderContext<S>,
    ) -> Result<Vec<Statement>> {
        let size = codec.size_with(&mut Sizer::new(value.clone(), context))?;
        let writer = Identifier::known("resultWriter");
        let writes = codec
            .render_with(&mut Writer::new(writer.clone(), value.clone(), context))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        if matches!(size.kind(), Some(SizeKind::Utf8String)) && writes.is_empty() {
            let allocation = Identifier::known("allocation");
            return Ok(vec![
                Statement::constant(
                    allocation.clone(),
                    Expression::call(
                        Expression::identifier(Identifier::known("_module")),
                        Identifier::known("allocOwnedString"),
                        [value].into_iter().collect::<ArgumentList>(),
                    ),
                ),
                ForeignReturn::runtime(
                    Identifier::known("returnOwnedString"),
                    [at, Expression::identifier(allocation)],
                ),
            ]);
        }
        Ok(std::iter::once(Statement::constant(
            writer.clone(),
            Expression::call(
                Expression::identifier(Identifier::known("_module")),
                Identifier::known("allocOwnedWriter"),
                [size.into_expression()]
                    .into_iter()
                    .collect::<ArgumentList>(),
            ),
        ))
        .chain(writes.into_iter().map(|write| write.into_statement()))
        .chain(std::iter::once(ForeignReturn::runtime(
            Identifier::known("returnOwnedBuffer"),
            [at, Expression::identifier(writer)],
        )))
        .collect())
    }
}
