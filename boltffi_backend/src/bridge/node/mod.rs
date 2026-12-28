//! Node.js bridge.
//!
//! JavaScript cannot pass or return a C struct: `node:ffi` has no type for one, and a Node-API function only sees JavaScript values.
//! This bridge layers above the C ABI bridge and emits a C file whose functions carry the same calls with integers, floating-point numbers and addresses only.
//! A struct argument crosses as its address, and a returned struct is written through a leading pointer.
//! The file also holds what calls in the other direction need: a table of C functions for every callback trait and closure, and a queue that brings calls from other threads to the thread that runs the JavaScript.

mod carrier;
mod contract;
mod export;
mod names;
mod slot;
mod template;

pub use carrier::Carrier;
pub use contract::{NodeBridge, NodeBridgeContract};
pub use export::Export;
pub use names::{CallbackNames, ClosureNames};
pub use slot::Slot;

#[cfg(test)]
mod tests {
    use boltffi_ast::PackageInfo;
    use boltffi_binding::{Native, lower};

    use crate::{
        bridge::c::CBridge,
        core::{BridgeLayer, bridge::BridgeStack},
    };

    use super::NodeBridge;

    fn files(source: &str, bridge: NodeBridge) -> [String; 2] {
        let file = syn::parse_str(source).expect("valid source fixture");
        let source = boltffi_test_source::scan_file(file, PackageInfo::new("demo", None))
            .expect("fixture should scan");
        let bindings =
            lower::<Native>(&boltffi_testing::compiled(source)).expect("fixture should lower");
        let output = BridgeLayer::new(CBridge::default_header().expect("C header bridge"), bridge)
            .build(&bindings)
            .expect("Node.js bridge stack");
        ["demo_native.c", "demo_abi.ts"].map(|name| {
            output
                .output()
                .files()
                .iter()
                .find(|file| file.path().as_path().to_str() == Some(name))
                .map(|file| file.contents().to_owned())
                .expect("bridge file")
        })
    }

    #[test]
    fn structs_cross_as_addresses() {
        let [source, _] = files(
            r#"
            #[data]
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub struct Point { pub x: f64, pub y: f64 }

            #[export]
            pub fn scale(point: Point, factor: f32) -> Point { point }

            #[export]
            pub fn echo(text: String) -> String { text }

            #[export]
            pub fn find(limit: Option<i64>) -> Option<i64> { limit }
            "#,
            NodeBridge::new("demo"),
        );

        assert!(source.contains(
            "BOLTFFI_NODE_EXPORT void boltffi_node_boltffi_function_4demo5scale(uint64_t boltffi_returned, uint64_t argument_0, float argument_1) {"
        ));
        assert!(source.contains(
            "*(___Point *)(uintptr_t)boltffi_returned = boltffi_function_4demo5scale(*(const ___Point *)(uintptr_t)argument_0, (float)argument_1);"
        ));
        assert!(source.contains(
            "*(FfiBuf_u8 *)(uintptr_t)boltffi_returned = boltffi_function_4demo4echo(*(const FfiSpan *)(uintptr_t)argument_0);"
        ));
        assert!(source.contains(
            "*(FfiOption_int64_t *)(uintptr_t)boltffi_returned = boltffi_function_4demo4find(*(const FfiOption_int64_t *)(uintptr_t)argument_0);"
        ));
    }

    #[test]
    fn a_poll_names_the_environment_that_waits() {
        let [source, _] = files(
            "#[export] pub async fn answer() -> u32 { 42 }",
            NodeBridge::new("demo"),
        );

        assert!(source.contains(
            "return boltffi_async_function_4demo6answer_poll((RustFutureHandle)(uintptr_t)argument_0, boltffi_node_wake(boltffi_environment, BOLTFFI_NODE_FUTURE, (uint64_t)argument_0), boltffi_node_future_wake) == 0 ? 1 : 0;"
        ));
    }

    #[test]
    fn callbacks_and_closures_have_numbered_slots() {
        let [source, abi] = files(
            r#"
            #[export]
            pub trait Listener {
                fn notify(&self, value: i32, text: String) -> bool;
            }

            #[export]
            pub fn listen(listener: Box<dyn Listener>) {}

            #[export]
            pub fn apply(closure: impl Fn(f64) -> f64) -> f64 { closure(1.0) }
            "#,
            NodeBridge::new("demo"),
        );

        assert!(abi.contains(r#"["callback_4demo8Listener_free", "v(p)"]"#));
        assert!(abi.contains(r#"["callback_4demo8Listener_clone", "L(p)"]"#));
        assert!(abi.contains(r#"["callback_4demo8Listener_notify", "b(pim)"]"#));
        assert!(abi.contains(r#"["closure____closure__f64_to_f64_call", "d(pd)"]"#));
        assert!(source.contains(
            "boltffi_register_callback_4demo8Listener(&boltffi_node_handle_4demo8Listener_table);"
        ));
        assert!(source.contains(
            "boltffi_function_4demo6listen(boltffi_node_handle_4demo8Listener(argument_0))"
        ));
        assert!(source.contains(
            "BOLTFFI_NODE_EXPORT uint8_t boltffi_node_boltffi_local_4demo8Listener_notify(uint64_t boltffi_callback, int32_t argument_0, uint64_t argument_1) {"
        ));
    }

    #[test]
    fn an_asynchronous_callback_completes_through_an_export() {
        let [source, abi] = files(
            r#"
            #[export]
            #[async_trait::async_trait]
            pub trait Fetcher {
                async fn fetch(&self, id: u32) -> u64;
            }

            #[export]
            pub async fn run(fetcher: Box<dyn Fetcher>) -> u64 { fetcher.fetch(1).await }
            "#,
            NodeBridge::new("demo"),
        );

        assert!(abi.contains(r#"["callback_4demo7Fetcher_fetch", "v(pIpp)"]"#));
        assert!(source.contains(
            "((void (*)(void *, FfiStatus, uint64_t))(uintptr_t)completion)((void *)(uintptr_t)context, status, *(const uint64_t *)(uintptr_t)payload);"
        ));
    }

    #[test]
    fn a_library_for_node_ffi_lists_its_functions() {
        let source = "#[export] pub fn add(left: i32, right: i64) -> i64 { right }";
        let [plain, _] = files(source, NodeBridge::new("demo"));
        let [library, abi] = files(source, NodeBridge::new("demo").node_ffi());

        assert!(!plain.contains("boltffi_node_ffi_open"));
        assert!(library.contains("BOLTFFI_NODE_EXPORT uint32_t boltffi_node_ffi_open("));
        assert!(library.contains(
            "BOLTFFI_NODE_EXPORT int64_t boltffi_node_boltffi_function_4demo3add(int32_t argument_0, int64_t argument_1) {"
        ));
        assert!(abi.contains(r#"boltffi_function_4demo3add: "l(il)","#));
    }

    #[test]
    fn a_handle_reaches_a_callback_as_a_number() {
        let [_, abi] = files(
            r#"
            #[export(single_threaded)]
            pub struct Message;

            #[export]
            impl Message {
                pub fn new() -> Self { Self }
            }

            #[export]
            pub trait Receiver {
                fn receive(&self, message: Message, id: u64);
            }

            #[export]
            pub fn send(receiver: Box<dyn Receiver>) {}
            "#,
            NodeBridge::new("demo"),
        );

        assert!(abi.contains(r#"["callback_4demo8Receiver_receive", "v(ppL)"]"#));
    }

    #[test]
    fn only_an_addon_registers_with_node_api() {
        let source = "#[export] pub fn add(left: i32, right: i64) -> i64 { right }";
        let [library, _] = files(source, NodeBridge::new("demo"));
        let [addon, _] = files(source, NodeBridge::new("demo").node_api());

        assert!(!library.contains("napi_"));
        assert!(addon.contains("napi_register_module_v1"));
        assert!(addon.contains(
            "return boltffi_napi_finish(env, boltffi_napi_from_i64(env, boltffi_node_boltffi_function_4demo3add(argument_0, argument_1)));"
        ));
    }
}
