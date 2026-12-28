use askama::Template as AskamaTemplate;
use boltffi_binding::{Bindings, Closure, Crossing, Native, Signature};

use crate::{
    core::{
        FileLayout, FilePath, FilePlan, GeneratedOutput, RenderContext, RenderedDeclaration,
        Result, TextChunk,
    },
    target::typescript::{
        name_style::ModuleName,
        render::{ClosureAdapter, Constant},
        surface::TypeScriptSurface,
        syntax::StringLiteral,
    },
};

#[derive(AskamaTemplate)]
#[template(path = "target/node/module.ts", escape = "none")]
struct Preamble<'module> {
    abi: StringLiteral,
    loader: StringLiteral,
    closure_adapters: &'module str,
}

#[derive(AskamaTemplate)]
#[template(path = "target/node/init.ts", escape = "none")]
struct Initialization<'module> {
    library: StringLiteral,
    constant_initializers: &'module str,
}

/// The one TypeScript module of a package.
pub struct Module<'module> {
    name: &'module ModuleName,
    loader: &'module str,
    library: &'module str,
}

impl<'module> Module<'module> {
    pub fn new(name: &'module ModuleName, loader: &'module str, library: &'module str) -> Self {
        Self {
            name,
            loader,
            library,
        }
    }

    pub fn render<'decl>(
        &self,
        bindings: &Bindings<Native>,
        context: &RenderContext<Native>,
        declarations: Vec<RenderedDeclaration<'decl, Native>>,
    ) -> Result<GeneratedOutput> {
        let closure_adapters = ClosureAdapter::render_all(
            incoming_closures(bindings)
                .into_iter()
                .filter_map(|closure| {
                    Native::closure(closure).map(|imports| (closure.invoke(), imports))
                }),
            context,
        )?;
        let constant_initializers = Constant::initializers(&declarations, context)?;
        FileLayout::new()
            .with_file(
                FilePlan::all(FilePath::new(format!("{}.ts", self.name))?)
                    .with_preamble(
                        Preamble {
                            abi: StringLiteral::new(&format!("./{}_abi.js", self.name)),
                            loader: StringLiteral::new(&format!("./runtime/{}.js", self.loader)),
                            closure_adapters: &closure_adapters,
                        }
                        .render()?,
                    )
                    .with_postamble(TextChunk::new(
                        Initialization {
                            library: StringLiteral::new(self.library),
                            constant_initializers: &constant_initializers,
                        }
                        .render()?,
                    )),
            )
            .assemble_declarations(declarations)
    }
}

/// The closures JavaScript passes to Rust, one per signature, in first-use order.
fn incoming_closures(bindings: &Bindings<Native>) -> Vec<&Closure<Native>> {
    bindings
        .decls()
        .iter()
        .flat_map(|declaration| {
            declaration
                .exported_callables()
                .chain(declaration.imported_callables())
        })
        .fold(Vec::new(), |mut closures, signature| {
            collect(signature, &mut closures);
            closures
        })
}

fn collect<'bindings>(
    signature: &'bindings Signature<Native>,
    closures: &mut Vec<&'bindings Closure<Native>>,
) {
    signature
        .params()
        .iter()
        .map(|parameter| parameter.crossing())
        .chain(signature.returns())
        .filter_map(Crossing::as_closure)
        .for_each(|closure| {
            if Native::closure(closure).is_some()
                && !closures
                    .iter()
                    .any(|known| known.signature() == closure.signature())
            {
                closures.push(closure);
            }
            collect(closure.invoke(), closures);
        });
}
