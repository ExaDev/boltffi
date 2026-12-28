/* The part of Node-API this file uses. Node.js keeps this interface stable across its major versions. */
#include <inttypes.h>
#include <stdio.h>

typedef struct napi_env__ *napi_env;
typedef struct napi_value__ *napi_value;
typedef struct napi_ref__ *napi_ref;
typedef struct napi_handle_scope__ *napi_handle_scope;
typedef struct napi_callback_info__ *napi_callback_info;
typedef struct napi_threadsafe_function__ *napi_threadsafe_function;
typedef int napi_status;
typedef int napi_valuetype;
typedef napi_value (*napi_callback)(napi_env, napi_callback_info);
typedef void (*napi_finalize)(napi_env, void *, void *);
typedef void (*napi_threadsafe_function_call_js)(napi_env, napi_value, void *, void *);

#define BOLTFFI_NAPI_VERSION 8
#define BOLTFFI_NAPI_AUTO_LENGTH ((size_t)-1)
#define BOLTFFI_NAPI_NUMBER 3
#define BOLTFFI_NAPI_BIGINT 9

/* The process looks these up when it loads the addon, so the addon links against no Node.js library and needs no headers. */
#define BOLTFFI_NAPI_FUNCTIONS(X) \
    X(napi_get_undefined, (napi_env, napi_value *)) \
    X(napi_create_object, (napi_env, napi_value *)) \
    X(napi_create_double, (napi_env, double, napi_value *)) \
    X(napi_create_int32, (napi_env, int32_t, napi_value *)) \
    X(napi_create_uint32, (napi_env, uint32_t, napi_value *)) \
    X(napi_create_bigint_int64, (napi_env, int64_t, napi_value *)) \
    X(napi_create_bigint_uint64, (napi_env, uint64_t, napi_value *)) \
    X(napi_create_string_utf8, (napi_env, const char *, size_t, napi_value *)) \
    X(napi_create_function, (napi_env, const char *, size_t, napi_callback, void *, napi_value *)) \
    X(napi_create_arraybuffer, (napi_env, size_t, void **, napi_value *)) \
    X(napi_set_named_property, (napi_env, napi_value, const char *, napi_value)) \
    X(napi_get_cb_info, (napi_env, napi_callback_info, size_t *, napi_value *, napi_value *, void **)) \
    X(napi_typeof, (napi_env, napi_value, napi_valuetype *)) \
    X(napi_coerce_to_bool, (napi_env, napi_value, napi_value *)) \
    X(napi_get_value_bool, (napi_env, napi_value, bool *)) \
    X(napi_get_value_int32, (napi_env, napi_value, int32_t *)) \
    X(napi_get_value_uint32, (napi_env, napi_value, uint32_t *)) \
    X(napi_get_value_int64, (napi_env, napi_value, int64_t *)) \
    X(napi_get_value_double, (napi_env, napi_value, double *)) \
    X(napi_get_value_bigint_int64, (napi_env, napi_value, int64_t *, bool *)) \
    X(napi_get_value_bigint_uint64, (napi_env, napi_value, uint64_t *, bool *)) \
    X(napi_get_arraybuffer_info, (napi_env, napi_value, void **, size_t *)) \
    X(napi_get_typedarray_info, (napi_env, napi_value, int *, size_t *, void **, napi_value *, size_t *)) \
    X(napi_create_reference, (napi_env, napi_value, uint32_t, napi_ref *)) \
    X(napi_delete_reference, (napi_env, napi_ref)) \
    X(napi_get_reference_value, (napi_env, napi_ref, napi_value *)) \
    X(napi_open_handle_scope, (napi_env, napi_handle_scope *)) \
    X(napi_close_handle_scope, (napi_env, napi_handle_scope)) \
    X(napi_call_function, (napi_env, napi_value, napi_value, size_t, const napi_value *, napi_value *)) \
    X(napi_throw, (napi_env, napi_value)) \
    X(napi_throw_type_error, (napi_env, const char *, const char *)) \
    X(napi_throw_range_error, (napi_env, const char *, const char *)) \
    X(napi_is_exception_pending, (napi_env, bool *)) \
    X(napi_get_and_clear_last_exception, (napi_env, napi_value *)) \
    X(napi_fatal_exception, (napi_env, napi_value)) \
    X(napi_set_instance_data, (napi_env, void *, napi_finalize, void *)) \
    X(napi_get_instance_data, (napi_env, void **)) \
    X(napi_add_env_cleanup_hook, (napi_env, void (*)(void *), void *)) \
    X(napi_create_threadsafe_function, (napi_env, napi_value, napi_value, napi_value, size_t, size_t, void *, napi_finalize, void *, napi_threadsafe_function_call_js, napi_threadsafe_function *)) \
    X(napi_call_threadsafe_function, (napi_threadsafe_function, void *, int)) \
    X(napi_ref_threadsafe_function, (napi_env, napi_threadsafe_function)) \
    X(napi_unref_threadsafe_function, (napi_env, napi_threadsafe_function))

#define BOLTFFI_NAPI_DECLARE(name, parameters) static napi_status (*name) parameters = NULL;
BOLTFFI_NAPI_FUNCTIONS(BOLTFFI_NAPI_DECLARE)

typedef void (*boltffi_napi_symbol)(void);

static boltffi_napi_symbol boltffi_napi_find(const char *name) {
#ifdef _WIN32
    static const wchar_t *const modules[] = {NULL, L"libnode.dll", L"node.dll"};
    size_t index;
    for (index = 0; index < sizeof modules / sizeof modules[0]; index += 1) {
        HMODULE module = GetModuleHandleW(modules[index]);
        FARPROC symbol = module == NULL ? NULL : GetProcAddress(module, name);
        if (symbol != NULL) {
            return (boltffi_napi_symbol)symbol;
        }
    }
    return NULL;
#else
    boltffi_napi_symbol symbol;
    void *address = dlsym(RTLD_DEFAULT, name);
    memcpy(&symbol, &address, sizeof symbol);
    return symbol;
#endif
}

static bool boltffi_napi_resolve(void) {
    bool complete = true;
#define BOLTFFI_NAPI_RESOLVE(name, parameters) \
    name = (napi_status (*) parameters)boltffi_napi_find(#name); \
    complete = complete && name != NULL;
    BOLTFFI_NAPI_FUNCTIONS(BOLTFFI_NAPI_RESOLVE)
    return complete;
}

/* What the addon keeps for one JavaScript environment. */
typedef struct {
    napi_env env;
    napi_ref dispatch;
    /* An exception that a callback threw below a native call. The call throws it once Rust has returned. */
    napi_ref thrown;
    napi_threadsafe_function wake;
    uint32_t environment;
} boltffi_napi_instance;

static boltffi_napi_instance *boltffi_napi_current(napi_env env) {
    void *data = NULL;
    napi_get_instance_data(env, &data);
    return (boltffi_napi_instance *)data;
}

static napi_value boltffi_napi_from_void(napi_env env) {
    napi_value result = NULL;
    napi_get_undefined(env, &result);
    return result;
}

#define BOLTFFI_NAPI_FROM(suffix, type, call) \
    static napi_value boltffi_napi_from_##suffix(napi_env env, type value) { \
        napi_value result = NULL; \
        call; \
        return result; \
    }
/* A `bool` is zero or one, as wasm has it. */
BOLTFFI_NAPI_FROM(bool, uint8_t, napi_create_uint32(env, value, &result))
BOLTFFI_NAPI_FROM(i8, int8_t, napi_create_int32(env, value, &result))
BOLTFFI_NAPI_FROM(u8, uint8_t, napi_create_uint32(env, value, &result))
BOLTFFI_NAPI_FROM(i16, int16_t, napi_create_int32(env, value, &result))
BOLTFFI_NAPI_FROM(u16, uint16_t, napi_create_uint32(env, value, &result))
BOLTFFI_NAPI_FROM(i32, int32_t, napi_create_int32(env, value, &result))
BOLTFFI_NAPI_FROM(u32, uint32_t, napi_create_uint32(env, value, &result))
BOLTFFI_NAPI_FROM(i64, int64_t, napi_create_bigint_int64(env, value, &result))
BOLTFFI_NAPI_FROM(u64, uint64_t, napi_create_bigint_uint64(env, value, &result))
BOLTFFI_NAPI_FROM(address, uint64_t, napi_create_double(env, (double)value, &result))
BOLTFFI_NAPI_FROM(f32, float, napi_create_double(env, (double)value, &result))
BOLTFFI_NAPI_FROM(f64, double, napi_create_double(env, value, &result))

/* The largest integer up to which a JavaScript number holds every one. */
#define BOLTFFI_NAPI_SAFE_INTEGER 9007199254740991

static napi_value boltffi_napi_from_isize(napi_env env, int64_t value) {
    if (value > BOLTFFI_NAPI_SAFE_INTEGER || value < -BOLTFFI_NAPI_SAFE_INTEGER) {
        char message[64];
        snprintf(message, sizeof message, "%" PRId64 " does not fit in a JavaScript number", value);
        napi_throw_range_error(env, NULL, message);
        return NULL;
    }
    return boltffi_napi_from_f64(env, (double)value);
}

static napi_value boltffi_napi_from_usize(napi_env env, uint64_t value) {
    if (value > BOLTFFI_NAPI_SAFE_INTEGER) {
        char message[64];
        snprintf(message, sizeof message, "%" PRIu64 " does not fit in a JavaScript number", value);
        napi_throw_range_error(env, NULL, message);
        return NULL;
    }
    return boltffi_napi_from_f64(env, (double)value);
}

/* A 32-bit read keeps the low bits of the number, as a call into wasm does. */
#define BOLTFFI_NAPI_TO_SMALL(suffix, type) \
    static type boltffi_napi_to_##suffix(napi_env env, napi_value value) { \
        int32_t result = 0; \
        napi_get_value_int32(env, value, &result); \
        return (type)result; \
    }
BOLTFFI_NAPI_TO_SMALL(i8, int8_t)
BOLTFFI_NAPI_TO_SMALL(u8, uint8_t)
BOLTFFI_NAPI_TO_SMALL(i16, int16_t)
BOLTFFI_NAPI_TO_SMALL(u16, uint16_t)
BOLTFFI_NAPI_TO_SMALL(i32, int32_t)
BOLTFFI_NAPI_TO_SMALL(u32, uint32_t)

static uint8_t boltffi_napi_to_bool(napi_env env, napi_value value) {
    napi_value coerced = NULL;
    bool result = false;
    if (napi_coerce_to_bool(env, value, &coerced) == 0) {
        napi_get_value_bool(env, coerced, &result);
    }
    return result ? 1 : 0;
}

static double boltffi_napi_to_f64(napi_env env, napi_value value) {
    double result = 0;
    napi_get_value_double(env, value, &result);
    return result;
}

static float boltffi_napi_to_f32(napi_env env, napi_value value) {
    return (float)boltffi_napi_to_f64(env, value);
}

/* Addresses, handles and pointer-width integers are numbers. */
static uint64_t boltffi_napi_to_address(napi_env env, napi_value value) {
    int64_t result = 0;
    napi_get_value_int64(env, value, &result);
    return (uint64_t)result;
}

static uint64_t boltffi_napi_to_usize(napi_env env, napi_value value) {
    return boltffi_napi_to_address(env, value);
}

static int64_t boltffi_napi_to_isize(napi_env env, napi_value value) {
    return (int64_t)boltffi_napi_to_address(env, value);
}

/* A handle can stand where the C signature says `uint64_t`, so a number passes too. */
static uint64_t boltffi_napi_to_u64(napi_env env, napi_value value) {
    napi_valuetype type = 0;
    uint64_t result = 0;
    bool lossless = false;
    napi_typeof(env, value, &type);
    if (type == BOLTFFI_NAPI_NUMBER) {
        return boltffi_napi_to_address(env, value);
    }
    if (type != BOLTFFI_NAPI_BIGINT) {
        napi_throw_type_error(env, NULL, "expected a bigint");
        return 0;
    }
    napi_get_value_bigint_uint64(env, value, &result, &lossless);
    return result;
}

static int64_t boltffi_napi_to_i64(napi_env env, napi_value value) {
    return (int64_t)boltffi_napi_to_u64(env, value);
}

static uint32_t boltffi_napi_environment(napi_env env) {
    return boltffi_napi_current(env)->environment;
}

/* Finishes a call into Rust: throws what a callback threw meanwhile, or answers `result`. */
static napi_value boltffi_napi_finish(napi_env env, napi_value result) {
    boltffi_napi_instance *instance = boltffi_napi_current(env);
    if (instance->thrown != NULL) {
        napi_value error = NULL;
        napi_get_reference_value(env, instance->thrown, &error);
        napi_delete_reference(env, instance->thrown);
        instance->thrown = NULL;
        napi_throw(env, error);
        return NULL;
    }
    return result;
}

static bool boltffi_napi_dispatch(void *data, uint32_t slot, const uint64_t *arguments, uint32_t count, void *returned, uint32_t size) {
    boltffi_napi_instance *instance = (boltffi_napi_instance *)data;
    napi_env env = instance->env;
    napi_handle_scope scope = NULL;
    napi_value function = NULL;
    napi_value receiver = NULL;
    napi_value result = NULL;
    napi_value values[5];
    bool ran;
    if (napi_open_handle_scope(env, &scope) != 0) {
        return false;
    }
    napi_get_reference_value(env, instance->dispatch, &function);
    napi_get_undefined(env, &receiver);
    values[0] = boltffi_napi_from_u32(env, slot);
    values[1] = boltffi_napi_from_address(env, (uint64_t)(uintptr_t)arguments);
    values[2] = boltffi_napi_from_u32(env, count);
    values[3] = boltffi_napi_from_address(env, (uint64_t)(uintptr_t)returned);
    values[4] = boltffi_napi_from_u32(env, size);
    ran = napi_call_function(env, receiver, function, 5, values, &result) == 0;
    if (!ran) {
        bool pending = false;
        napi_is_exception_pending(env, &pending);
        if (pending) {
            napi_value error = NULL;
            napi_get_and_clear_last_exception(env, &error);
            if (instance->thrown == NULL && error != NULL) {
                napi_create_reference(env, error, 1, &instance->thrown);
            }
        }
    }
    napi_close_handle_scope(env, scope);
    return ran;
}

static void boltffi_napi_notify(void *data) {
    napi_call_threadsafe_function(((boltffi_napi_instance *)data)->wake, NULL, 0);
}

static void boltffi_napi_drain(napi_env env, napi_value function, void *context, void *data) {
    boltffi_napi_instance *instance = (boltffi_napi_instance *)context;
    (void)function;
    (void)data;
    /* Node.js passes no environment once it has begun to stop. */
    if (env == NULL) {
        return;
    }
    boltffi_node_drain(instance->environment);
    if (instance->thrown != NULL) {
        napi_value error = NULL;
        napi_get_reference_value(env, instance->thrown, &error);
        napi_delete_reference(env, instance->thrown);
        instance->thrown = NULL;
        napi_fatal_exception(env, error);
    }
}

static void boltffi_napi_close(void *data) {
    boltffi_node_close(((boltffi_napi_instance *)data)->environment);
}

static void boltffi_napi_free(napi_env env, void *data, void *hint) {
    (void)env;
    (void)hint;
    free(data);
}

static napi_value boltffi_napi_open(napi_env env, napi_callback_info info) {
    boltffi_napi_instance *instance = boltffi_napi_current(env);
    napi_value function = NULL;
    napi_value name = NULL;
    size_t count = 1;
    napi_get_cb_info(env, info, &count, &function, NULL, NULL);
    napi_create_reference(env, function, 1, &instance->dispatch);
    napi_create_string_utf8(env, "boltffi", BOLTFFI_NAPI_AUTO_LENGTH, &name);
    if (napi_create_threadsafe_function(env, NULL, NULL, name, 0, 1, NULL, NULL, instance, boltffi_napi_drain, &instance->wake) != 0) {
        napi_throw_type_error(env, NULL, "cannot create the thread-safe function");
        return NULL;
    }
    /* Only a pending call keeps the process alive. */
    napi_unref_threadsafe_function(env, instance->wake);
    instance->environment = boltffi_node_open(boltffi_napi_dispatch, boltffi_napi_notify, instance);
    napi_add_env_cleanup_hook(env, boltffi_napi_close, instance);
    return boltffi_napi_from_u32(env, instance->environment);
}

static napi_value boltffi_napi_set_active(napi_env env, napi_callback_info info) {
    boltffi_napi_instance *instance = boltffi_napi_current(env);
    napi_value value = NULL;
    size_t count = 1;
    napi_get_cb_info(env, info, &count, &value, NULL, NULL);
    if (boltffi_napi_to_bool(env, value) != 0) {
        napi_ref_threadsafe_function(env, instance->wake);
    } else {
        napi_unref_threadsafe_function(env, instance->wake);
    }
    return boltffi_napi_from_void(env);
}

static napi_value boltffi_napi_address_of(napi_env env, napi_callback_info info) {
    napi_value buffer = NULL;
    void *data = NULL;
    size_t length = 0;
    size_t count = 1;
    napi_get_cb_info(env, info, &count, &buffer, NULL, NULL);
    napi_get_arraybuffer_info(env, buffer, &data, &length);
    return boltffi_napi_from_address(env, (uint64_t)(uintptr_t)data);
}

static napi_value boltffi_napi_copy_out(napi_env env, napi_callback_info info) {
    napi_value values[2] = {NULL, NULL};
    napi_value buffer = NULL;
    void *data = NULL;
    size_t count = 2;
    size_t length;
    napi_get_cb_info(env, info, &count, values, NULL, NULL);
    length = (size_t)boltffi_napi_to_address(env, values[1]);
    if (napi_create_arraybuffer(env, length, &data, &buffer) == 0 && length != 0) {
        memcpy(data, (const void *)(uintptr_t)boltffi_napi_to_address(env, values[0]), length);
    }
    return buffer;
}

static napi_value boltffi_napi_copy_in(napi_env env, napi_callback_info info) {
    napi_value values[2] = {NULL, NULL};
    void *data = NULL;
    size_t count = 2;
    size_t length = 0;
    int type = 0;
    napi_get_cb_info(env, info, &count, values, NULL, NULL);
    if (napi_get_typedarray_info(env, values[1], &type, &length, &data, NULL, NULL) == 0 && length != 0) {
        memcpy((void *)(uintptr_t)boltffi_napi_to_address(env, values[0]), data, length);
    }
    return boltffi_napi_from_void(env);
}

static napi_value boltffi_napi_take_callback(napi_env env, napi_callback_info info) {
    napi_value value = NULL;
    size_t count = 1;
    napi_get_cb_info(env, info, &count, &value, NULL, NULL);
    return boltffi_napi_from_address(env, boltffi_node_take_callback(boltffi_napi_to_address(env, value)));
}

static void boltffi_napi_define(napi_env env, napi_value object, const char *name, napi_callback callback) {
    napi_value function = NULL;
    napi_create_function(env, name, BOLTFFI_NAPI_AUTO_LENGTH, callback, NULL, &function);
    napi_set_named_property(env, object, name, function);
}

{% for export in exports %}static napi_value boltffi_napi_call_{{ export.name() }}(napi_env env, napi_callback_info info) {
{% let slots = export.slots() %}{% let passed = export.passed() %}{% if passed == 0 %}    (void)info;
{% else %}    napi_value values[{{ passed }}] = {NULL};
    size_t count = {{ passed }};
{% endif %}{% for parameter in slots.iter() %}    {{ parameter.carrier().c_type() }} {{ parameter.name() }};
{% endfor %}{% if passed != 0 %}    napi_get_cb_info(env, info, &count, values, NULL, NULL);
{% endif %}{% for (parameter, index) in export.converted() %}{% if let Some(index) = index %}    {{ parameter.name() }} = boltffi_napi_to_{{ parameter.carrier().converter() }}(env, values[{{ index }}]);
{% else %}    {{ parameter.name() }} = boltffi_napi_environment(env);
{% endif %}{% endfor %}{% if export.takes_bigint() %}    {
        bool pending = false;
        napi_is_exception_pending(env, &pending);
        if (pending) {
            return NULL;
        }
    }
{% endif %}{% if export.returns_value() %}    return boltffi_napi_finish(env, boltffi_napi_from_{{ export.returns().converter() }}(env, {{ export.symbol() }}({% for parameter in slots.iter() %}{{ parameter.name() }}{% if !loop.last %}, {% endif %}{% endfor %})));
{% else %}    {{ export.symbol() }}({% for parameter in slots.iter() %}{{ parameter.name() }}{% if !loop.last %}, {% endif %}{% endfor %});
    return boltffi_napi_finish(env, boltffi_napi_from_void(env));
{% endif %}}

{% endfor %}BOLTFFI_NODE_EXPORT int32_t node_api_module_get_api_version_v1(void) {
    return BOLTFFI_NAPI_VERSION;
}

BOLTFFI_NODE_EXPORT napi_value napi_register_module_v1(napi_env env, napi_value module) {
    boltffi_napi_instance *instance;
    napi_value functions = NULL;
    /* Every environment stores the same addresses. */
    if (!boltffi_napi_resolve()) {
        return module;
    }
    instance = (boltffi_napi_instance *)calloc(1, sizeof *instance);
    if (instance == NULL) {
        return module;
    }
    instance->env = env;
    napi_set_instance_data(env, instance, boltffi_napi_free, NULL);
    boltffi_node_register();
    boltffi_napi_define(env, module, "open", boltffi_napi_open);
    boltffi_napi_define(env, module, "setActive", boltffi_napi_set_active);
    boltffi_napi_define(env, module, "addressOf", boltffi_napi_address_of);
    boltffi_napi_define(env, module, "copyOut", boltffi_napi_copy_out);
    boltffi_napi_define(env, module, "copyIn", boltffi_napi_copy_in);
    boltffi_napi_define(env, module, "takeCallback", boltffi_napi_take_callback);
    napi_create_object(env, &functions);
{% for export in exports %}    boltffi_napi_define(env, functions, "{{ export.name() }}", boltffi_napi_call_{{ export.name() }});
{% endfor %}    napi_set_named_property(env, module, "exports", functions);
    return module;
}
