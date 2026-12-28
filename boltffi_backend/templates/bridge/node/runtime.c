#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
/* The generated header may define constants with the names of these status codes. */
#ifndef WIN32_NO_STATUS
#define WIN32_NO_STATUS
#endif
#include <windows.h>
#else
#include <dlfcn.h>
#include <pthread.h>
#endif
#include <stdlib.h>
#include <string.h>

#include {{ c_header }}

#ifdef _WIN32
#define BOLTFFI_NODE_EXPORT __declspec(dllexport)

typedef CONDITION_VARIABLE boltffi_node_condition;
typedef DWORD boltffi_node_thread;

static SRWLOCK boltffi_node_mutex = SRWLOCK_INIT;
static CONDITION_VARIABLE boltffi_node_settled = CONDITION_VARIABLE_INIT;

static void boltffi_node_lock(void) { AcquireSRWLockExclusive(&boltffi_node_mutex); }
static void boltffi_node_unlock(void) { ReleaseSRWLockExclusive(&boltffi_node_mutex); }
static void boltffi_node_condition_init(boltffi_node_condition *condition) { InitializeConditionVariable(condition); }
static void boltffi_node_condition_destroy(boltffi_node_condition *condition) { (void)condition; }
static void boltffi_node_signal(boltffi_node_condition *condition) { WakeAllConditionVariable(condition); }
static void boltffi_node_sleep(boltffi_node_condition *condition) {
    SleepConditionVariableSRW(condition, &boltffi_node_mutex, INFINITE, 0);
}
static boltffi_node_thread boltffi_node_current_thread(void) { return GetCurrentThreadId(); }
static bool boltffi_node_on_thread(boltffi_node_thread thread) { return GetCurrentThreadId() == thread; }
#else
#define BOLTFFI_NODE_EXPORT __attribute__((visibility("default")))

typedef pthread_cond_t boltffi_node_condition;
typedef pthread_t boltffi_node_thread;

static pthread_mutex_t boltffi_node_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t boltffi_node_settled = PTHREAD_COND_INITIALIZER;

static void boltffi_node_lock(void) { pthread_mutex_lock(&boltffi_node_mutex); }
static void boltffi_node_unlock(void) { pthread_mutex_unlock(&boltffi_node_mutex); }
static void boltffi_node_condition_init(boltffi_node_condition *condition) { pthread_cond_init(condition, NULL); }
static void boltffi_node_condition_destroy(boltffi_node_condition *condition) { pthread_cond_destroy(condition); }
static void boltffi_node_signal(boltffi_node_condition *condition) { pthread_cond_broadcast(condition); }
static void boltffi_node_sleep(boltffi_node_condition *condition) {
    pthread_cond_wait(condition, &boltffi_node_mutex);
}
static boltffi_node_thread boltffi_node_current_thread(void) { return pthread_self(); }
static bool boltffi_node_on_thread(boltffi_node_thread thread) { return pthread_equal(pthread_self(), thread) != 0; }
#endif

/* The slots below the first generated one carry wakes. */
#define BOLTFFI_NODE_FUTURE 0u
#define BOLTFFI_NODE_STREAM 1u

/* Runs the JavaScript behind `slot` on the calling thread and answers whether it ran. */
typedef bool (*boltffi_node_dispatch_fn)(void *data, uint32_t slot, const uint64_t *arguments, uint32_t count, void *returned, uint32_t size);
/* Asks the environment's thread, from any thread, to call `boltffi_node_drain`. */
typedef void (*boltffi_node_notify_fn)(void *data);

typedef enum {
    BOLTFFI_NODE_WAITING,
    BOLTFFI_NODE_DONE,
    BOLTFFI_NODE_FAILED
} boltffi_node_state;

/* One call on its way to the thread that runs the JavaScript. */
typedef struct boltffi_node_message {
    struct boltffi_node_message *next;
    uint32_t slot;
    uint32_t count;
    uint32_t size;
    const uint64_t *arguments;
    void *returned;
    /* The caller waits for `state` and owns the message. Otherwise the queue owns it. */
    bool awaited;
    boltffi_node_state state;
    uint64_t owned[2];
} boltffi_node_message;

/* One JavaScript environment: the main thread, or one worker. */
typedef struct boltffi_node_environment {
    struct boltffi_node_environment *next;
    uint32_t id;
    boltffi_node_thread thread;
    boltffi_node_dispatch_fn dispatch;
    boltffi_node_notify_fn notify;
    void *data;
    boltffi_node_condition queued;
    boltffi_node_message *first;
    boltffi_node_message *last;
    uint32_t sleepers;
    bool notified;
    bool closed;
} boltffi_node_environment;

static boltffi_node_environment *boltffi_node_environments = NULL;
static uint32_t boltffi_node_last_environment = 0;

/* A handle holds the environment in its upper half and the object's number in its lower one. */
#define BOLTFFI_NODE_ENVIRONMENT(handle) ((uint32_t)((handle) >> 32))

static uint64_t boltffi_node_word(double value) {
    uint64_t word;
    memcpy(&word, &value, sizeof word);
    return word;
}

static BoltFFICallbackHandle *boltffi_node_callback(uint64_t address) {
    return (BoltFFICallbackHandle *)(uintptr_t)address;
}

/* The caller holds the lock. */
static boltffi_node_environment *boltffi_node_find(uint32_t id) {
    boltffi_node_environment *environment = boltffi_node_environments;
    while (environment != NULL && environment->id != id) {
        environment = environment->next;
    }
    return environment;
}

/* The caller holds the lock. */
static void boltffi_node_append(boltffi_node_environment *environment, boltffi_node_message *message) {
    message->next = NULL;
    if (environment->last == NULL) {
        environment->first = message;
    } else {
        environment->last->next = message;
    }
    environment->last = message;
    if (!environment->notified) {
        environment->notified = true;
        environment->notify(environment->data);
    }
}

/* The caller holds the lock. */
static boltffi_node_message *boltffi_node_pop(boltffi_node_environment *environment) {
    boltffi_node_message *message = environment->first;
    if (message != NULL) {
        environment->first = message->next;
        if (environment->first == NULL) {
            environment->last = NULL;
        }
    }
    return message;
}

/* The caller holds the lock. */
static void boltffi_node_settle(boltffi_node_message *message, boltffi_node_state state) {
    if (message->awaited) {
        message->state = state;
        boltffi_node_signal(&boltffi_node_settled);
    } else {
        free(message);
    }
}

/* Calls `slot` and waits for its result. A call from another thread waits until the environment's thread is free to run it. */
static bool boltffi_node_call(uint64_t handle, uint32_t slot, const uint64_t *arguments, uint32_t count, void *returned, uint32_t size) {
    boltffi_node_message message;
    boltffi_node_environment *environment;
    boltffi_node_lock();
    environment = boltffi_node_find(BOLTFFI_NODE_ENVIRONMENT(handle));
    if (environment == NULL) {
        boltffi_node_unlock();
        return false;
    }
    if (boltffi_node_on_thread(environment->thread)) {
        boltffi_node_dispatch_fn dispatch = environment->dispatch;
        void *data = environment->data;
        boltffi_node_unlock();
        return dispatch(data, slot, arguments, count, returned, size);
    }
    memset(&message, 0, sizeof message);
    message.slot = slot;
    message.count = count;
    message.size = size;
    message.arguments = arguments;
    message.returned = returned;
    message.awaited = true;
    message.state = BOLTFFI_NODE_WAITING;
    boltffi_node_append(environment, &message);
    while (message.state == BOLTFFI_NODE_WAITING) {
        boltffi_node_sleep(&boltffi_node_settled);
    }
    boltffi_node_unlock();
    return message.state == BOLTFFI_NODE_DONE;
}

/* The caller holds the lock. */
static void boltffi_node_enqueue(boltffi_node_environment *environment, uint32_t slot, uint64_t first, uint64_t second) {
    boltffi_node_message *message = (boltffi_node_message *)calloc(1, sizeof *message);
    if (message == NULL) {
        abort();
    }
    message->slot = slot;
    message->count = 2;
    message->owned[0] = first;
    message->owned[1] = second;
    message->arguments = message->owned;
    boltffi_node_append(environment, message);
}

/* Counts an owner of the object behind `handle`, or one owner less, without waiting.
   A queued change keeps later ones behind it, so an object cannot lose its last owner before the queue has counted a new one. */
static void boltffi_node_count(uint64_t handle, uint32_t slot) {
    boltffi_node_environment *environment;
    boltffi_node_lock();
    environment = boltffi_node_find(BOLTFFI_NODE_ENVIRONMENT(handle));
    if (environment != NULL && environment->first == NULL && boltffi_node_on_thread(environment->thread)) {
        boltffi_node_dispatch_fn dispatch = environment->dispatch;
        void *data = environment->data;
        boltffi_node_unlock();
        dispatch(data, slot, &handle, 1, NULL, 0);
        return;
    }
    if (environment != NULL) {
        boltffi_node_enqueue(environment, slot, handle, 0);
    }
    boltffi_node_unlock();
}

/* What a parked future or stream hands back when it can make progress. */
typedef struct {
    uint32_t environment;
    uint32_t slot;
    uint64_t handle;
} boltffi_node_waker;

static uint64_t boltffi_node_wake(uint32_t environment, uint32_t slot, uint64_t handle) {
    boltffi_node_waker *waker = (boltffi_node_waker *)malloc(sizeof *waker);
    if (waker == NULL) {
        abort();
    }
    waker->environment = environment;
    waker->slot = slot;
    waker->handle = handle;
    return (uint64_t)(uintptr_t)waker;
}

/* Rust calls every continuation exactly once, so it owns the waker. */
static void boltffi_node_finish_wake(uint64_t data, bool wanted, uint64_t result) {
    boltffi_node_waker *waker = (boltffi_node_waker *)(uintptr_t)data;
    if (wanted) {
        boltffi_node_environment *environment;
        boltffi_node_lock();
        environment = boltffi_node_find(waker->environment);
        if (environment != NULL) {
            boltffi_node_enqueue(environment, waker->slot, waker->handle, result);
        }
        boltffi_node_unlock();
    }
    free(waker);
}

/* A future that is already settled says so through the value `poll` returns, so only a request to poll again matters here. */
static void boltffi_node_future_wake(uint64_t data, int8_t result) {
    boltffi_node_finish_wake(data, result != 0, 0);
}

static void boltffi_node_stream_wake(uint64_t data, StreamPollResult result) {
    boltffi_node_finish_wake(data, true, (uint64_t)(int64_t)result);
}

/* Keeps the library in the process. Node.js unloads it with the worker that loaded it, but threads of the library may go on. */
static void boltffi_node_pin(void) {
#ifdef _WIN32
    HMODULE module;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)(void *)&boltffi_node_environments, &module);
#else
    Dl_info library;
    if (dladdr((void *)&boltffi_node_environments, &library) != 0) {
        /* The handle is never closed, so the library stays. */
        dlopen(library.dli_fname, RTLD_LAZY | RTLD_LOCAL);
    }
#endif
}

static uint32_t boltffi_node_open(boltffi_node_dispatch_fn dispatch, boltffi_node_notify_fn notify, void *data) {
    boltffi_node_environment *environment = (boltffi_node_environment *)calloc(1, sizeof *environment);
    uint32_t id;
    if (environment == NULL) {
        return 0;
    }
    boltffi_node_pin();
    environment->thread = boltffi_node_current_thread();
    environment->dispatch = dispatch;
    environment->notify = notify;
    environment->data = data;
    boltffi_node_condition_init(&environment->queued);
    boltffi_node_lock();
    id = ++boltffi_node_last_environment;
    environment->id = id;
    environment->next = boltffi_node_environments;
    boltffi_node_environments = environment;
    boltffi_node_unlock();
    return id;
}

/* The caller holds the lock. */
static void boltffi_node_discard(boltffi_node_environment *environment) {
    boltffi_node_condition_destroy(&environment->queued);
    free(environment);
}

/* Forgets the environment. Calls that still wait for it fail, and later ones fail at once. */
static void boltffi_node_close(uint32_t id) {
    boltffi_node_environment **link = &boltffi_node_environments;
    boltffi_node_environment *environment;
    boltffi_node_message *message;
    boltffi_node_lock();
    while (*link != NULL && (*link)->id != id) {
        link = &(*link)->next;
    }
    environment = *link;
    if (environment != NULL) {
        *link = environment->next;
        environment->closed = true;
        while ((message = boltffi_node_pop(environment)) != NULL) {
            boltffi_node_settle(message, BOLTFFI_NODE_FAILED);
        }
        boltffi_node_signal(&environment->queued);
        if (environment->sleepers == 0) {
            boltffi_node_discard(environment);
        }
    }
    boltffi_node_unlock();
}

/* Runs every queued call. Only the environment's own thread may call this. */
static void boltffi_node_drain(uint32_t id) {
    for (;;) {
        boltffi_node_environment *environment;
        boltffi_node_message *message;
        boltffi_node_dispatch_fn dispatch;
        void *data;
        bool ran;
        boltffi_node_lock();
        environment = boltffi_node_find(id);
        if (environment == NULL) {
            boltffi_node_unlock();
            return;
        }
        message = boltffi_node_pop(environment);
        if (message == NULL) {
            environment->notified = false;
            boltffi_node_unlock();
            return;
        }
        dispatch = environment->dispatch;
        data = environment->data;
        boltffi_node_unlock();
        ran = dispatch(data, message->slot, message->arguments, message->count, message->returned, message->size);
        boltffi_node_lock();
        boltffi_node_settle(message, ran ? BOLTFFI_NODE_DONE : BOLTFFI_NODE_FAILED);
        boltffi_node_unlock();
    }
}

/* Moves the callback handle at `address` to memory that JavaScript frees with the callback. Answers zero for an absent one. */
static uint64_t boltffi_node_take_callback(uint64_t address) {
    const BoltFFICallbackHandle *source = boltffi_node_callback(address);
    BoltFFICallbackHandle *handle;
    if (source->vtable == NULL) {
        return 0;
    }
    handle = (BoltFFICallbackHandle *)malloc(sizeof *handle);
    if (handle == NULL) {
        abort();
    }
    *handle = *source;
    return (uint64_t)(uintptr_t)handle;
}

static FfiBuf_u8 boltffi_node_unavailable(void) {
    static const char message[] = "the JavaScript environment that implements this callback is gone";
    return boltffi_callback_error((const uint8_t *)message, sizeof message - 1);
}
