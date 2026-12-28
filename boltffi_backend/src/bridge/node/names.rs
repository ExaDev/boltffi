use boltffi_binding::ClosureSignature;

/// Names that belong to one callback trait, shared by the C file and by the TypeScript that calls it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CallbackNames {
    stem: String,
}

impl CallbackNames {
    /// Names the callback trait that registers its table with the function `register`.
    pub fn new(register: &str) -> Self {
        let stem = register
            .strip_prefix("boltffi_register_callback_")
            .unwrap_or(register);
        Self {
            stem: stem.to_owned(),
        }
    }

    /// The name JavaScript installs its implementation of the slot `slot` under.
    pub fn import(&self, slot: &str) -> String {
        format!("callback_{}_{slot}", self.stem)
    }

    /// The function that completes a call of the asynchronous slot `slot`.
    pub fn complete(&self, slot: &str) -> String {
        format!("boltffi_complete_{}_{slot}", self.stem)
    }

    /// The function that calls the slot `slot` of an object that Rust implements.
    pub fn local(&self, slot: &str) -> String {
        format!("boltffi_local_{}_{slot}", self.stem)
    }

    /// The C function that turns a JavaScript handle into a callback handle.
    pub fn handle(&self) -> String {
        format!("boltffi_node_handle_{}", self.stem)
    }
}

/// Names that belong to one closure signature.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ClosureNames {
    stem: String,
}

impl ClosureNames {
    /// Names the closures of `signature`.
    pub fn new(signature: &ClosureSignature) -> Self {
        Self {
            stem: signature.symbol_part(),
        }
    }

    /// The name JavaScript installs the function that calls the closure under.
    pub fn call(&self) -> String {
        format!("closure_{}_call", self.stem)
    }

    /// The name JavaScript installs the function that frees the closure under.
    pub fn free(&self) -> String {
        format!("closure_{}_free", self.stem)
    }

    /// The C function that turns a JavaScript handle into a closure.
    pub fn handle(&self) -> String {
        format!("boltffi_node_closure_{}", self.stem)
    }
}
