{% include "bridge/node/runtime.c" %}
{% for slot in slots %}static {{ slot.c_returns() }} {{ slot.function() }}({% for parameter in slot.parameters() %}{{ parameter.declaration() }}{% if !loop.last %}, {% endif %}{% endfor %}) {
{% if slot.calls() || slot.completion().is_some() %}    const uint64_t arguments[] = { {%- for parameter in slot.parameters() %}{{ parameter.word() }}{% if !loop.last %}, {% endif %}{% endfor -%} };
{% endif %}{% if let Some((completion, context)) = slot.completion() %}    if (!boltffi_node_call(argument_0, {{ slot.index() }}u, arguments, {{ slot.parameters().len() }}u, NULL, 0)) {
        FfiStatus status = FFI_STATUS_CANCELLED;
{% if let Some(payload) = slot.payload() %}        {{ payload }} result;
        memset(&result, 0, sizeof result);
{% if slot.payload_fallible() %}        result.outcome = 1;
        result.error = boltffi_node_unavailable();
        status.code = 0;
{% endif %}        {{ completion }}({{ context }}, status, result);
{% else %}        {{ completion }}({{ context }}, status);
{% endif %}    }
{% else if slot.calls() %}{% if slot.returns_value() %}    {{ slot.c_returns() }} returned;
    memset(&returned, 0, sizeof returned);
{% if slot.returns_fallible() %}    if (!boltffi_node_call({{ slot.parameters()[0].word() }}, {{ slot.index() }}u, arguments, {{ slot.parameters().len() }}u, &returned, (uint32_t)sizeof returned)) {
        returned.outcome = 1;
        returned.error = boltffi_node_unavailable();
    }
{% else %}    boltffi_node_call({{ slot.parameters()[0].word() }}, {{ slot.index() }}u, arguments, {{ slot.parameters().len() }}u, &returned, (uint32_t)sizeof returned);
{% endif %}    return returned;
{% else %}    boltffi_node_call({{ slot.parameters()[0].word() }}, {{ slot.index() }}u, arguments, {{ slot.parameters().len() }}u, NULL, 0);
{% endif %}{% else %}    boltffi_node_count({{ slot.parameters()[0].word() }}, {{ slot.index() }}u);
{% if slot.retains() %}    return argument_0;
{% endif %}{% endif %}}

{% endfor %}{% for callback in callbacks %}static const {{ callback.vtable }} {{ callback.table }} = {
{% for (field, function) in &callback.fields %}    {{ function }}{% if !loop.last %},{% endif %} /* {{ field }} */
{% endfor %}};

static BoltFFICallbackHandle {{ callback.handle }}(uint64_t handle) {
    BoltFFICallbackHandle callback;
    memset(&callback, 0, sizeof callback);
    if (handle != 0) {
        callback = {{ callback.create }}(handle);
    }
    return callback;
}

{% endfor %}{% for closure in closures %}static {{ closure.carrier }} {{ closure.handle }}(uint64_t handle) {
    {{ closure.carrier }} closure;
    memset(&closure, 0, sizeof closure);
    if (handle != 0) {
        closure.call = {{ closure.call }};
        closure.context = (void *)(uintptr_t)handle;
        closure.release = {{ closure.release }};
    }
    return closure;
}

{% endfor %}/* Registers the callback tables. They are the same for every environment, so registering them again changes nothing. */
static void boltffi_node_register(void) {
{% for callback in callbacks %}    {{ callback.register }}(&{{ callback.table }});
{% endfor %}}

{% for export in exports %}BOLTFFI_NODE_EXPORT {{ export.c_returns() }} {{ export.symbol() }}({% if export.slots().is_empty() %}void{% endif %}{% for parameter in export.slots() %}{{ parameter.carrier().c_type() }} {{ parameter.name() }}{% if !loop.last %}, {% endif %}{% endfor %}) {
{% for statement in export.body() %}    {{ statement }}
{% endfor %}}

{% endfor %}
{% if node_ffi %}{% include "bridge/node/node_ffi.c" %}{% endif %}
{% if node_api %}{% include "bridge/node/node_api.c" %}{% endif %}
