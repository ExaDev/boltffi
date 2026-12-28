/* The part that only `node:ffi` needs. It calls JavaScript through one C callback, which has to run on the thread that created it.
   A worker of its own waits for calls from other threads and asks that thread to run them. */

#ifndef _WIN32
#include <time.h>
#endif

typedef int32_t (*boltffi_ffi_callback)(uint32_t slot, uint64_t arguments, uint32_t count, uint64_t returned, uint32_t size);

typedef struct {
    boltffi_ffi_callback dispatch;
    uint32_t environment;
    /* Whether a message has arrived since the worker last looked. */
    bool posted;
} boltffi_ffi_instance;

static bool boltffi_ffi_dispatch(void *data, uint32_t slot, const uint64_t *arguments, uint32_t count, void *returned, uint32_t size) {
    boltffi_ffi_instance *instance = (boltffi_ffi_instance *)data;
    return instance->dispatch(slot, (uint64_t)(uintptr_t)arguments, count, (uint64_t)(uintptr_t)returned, size) != 0;
}

/* The caller holds the lock. */
static void boltffi_ffi_notify(void *data) {
    boltffi_ffi_instance *instance = (boltffi_ffi_instance *)data;
    boltffi_node_environment *environment = boltffi_node_find(instance->environment);
    instance->posted = true;
    if (environment != NULL) {
        boltffi_node_signal(&environment->queued);
    }
}

static void boltffi_ffi_forget(uint32_t id) {
    boltffi_node_environment *environment;
    void *data = NULL;
    boltffi_node_lock();
    environment = boltffi_node_find(id);
    if (environment != NULL) {
        data = environment->data;
    }
    boltffi_node_unlock();
    boltffi_node_close(id);
    free(data);
}

/* Node.js frees the C callback of a worker that it terminates without running any JavaScript.
   The end of the thread closes the environment then, before another thread can take over its identity. */
#ifdef _WIN32
static DWORD boltffi_ffi_key = FLS_OUT_OF_INDEXES;
static INIT_ONCE boltffi_ffi_once = INIT_ONCE_STATIC_INIT;

static void WINAPI boltffi_ffi_thread_ends(void *value) {
    if (value != NULL) {
        boltffi_ffi_forget((uint32_t)(uintptr_t)value);
    }
}

static BOOL CALLBACK boltffi_ffi_create_key(PINIT_ONCE once, void *parameter, void **context) {
    (void)once;
    (void)parameter;
    (void)context;
    boltffi_ffi_key = FlsAlloc(boltffi_ffi_thread_ends);
    return TRUE;
}

static void boltffi_ffi_sleep(boltffi_node_condition *condition, uint32_t milliseconds) {
    SleepConditionVariableSRW(condition, &boltffi_node_mutex, milliseconds, 0);
}

static void boltffi_ffi_watch_thread(uint32_t id) {
    InitOnceExecuteOnce(&boltffi_ffi_once, boltffi_ffi_create_key, NULL, NULL);
    FlsSetValue(boltffi_ffi_key, (void *)(uintptr_t)id);
}
#else
static pthread_key_t boltffi_ffi_key;
static pthread_once_t boltffi_ffi_once = PTHREAD_ONCE_INIT;

static void boltffi_ffi_thread_ends(void *value) {
    boltffi_ffi_forget((uint32_t)(uintptr_t)value);
}

static void boltffi_ffi_create_key(void) {
    pthread_key_create(&boltffi_ffi_key, boltffi_ffi_thread_ends);
}

static void boltffi_ffi_sleep(boltffi_node_condition *condition, uint32_t milliseconds) {
    struct timespec deadline;
    clock_gettime(CLOCK_REALTIME, &deadline);
    deadline.tv_sec += milliseconds / 1000;
    deadline.tv_nsec += (long)(milliseconds % 1000) * 1000000L;
    if (deadline.tv_nsec >= 1000000000L) {
        deadline.tv_sec += 1;
        deadline.tv_nsec -= 1000000000L;
    }
    pthread_cond_timedwait(condition, &boltffi_node_mutex, &deadline);
}

static void boltffi_ffi_watch_thread(uint32_t id) {
    pthread_once(&boltffi_ffi_once, boltffi_ffi_create_key);
    pthread_setspecific(boltffi_ffi_key, (const void *)(uintptr_t)id);
}
#endif

/* Opens the environment of the calling thread. `dispatch` is the address of a `boltffi_ffi_callback`. */
BOLTFFI_NODE_EXPORT uint32_t boltffi_node_ffi_open(uint64_t dispatch) {
    boltffi_ffi_instance *instance = (boltffi_ffi_instance *)calloc(1, sizeof *instance);
    if (instance == NULL) {
        return 0;
    }
    boltffi_node_register();
    instance->dispatch = (boltffi_ffi_callback)(uintptr_t)dispatch;
    instance->environment = boltffi_node_open(boltffi_ffi_dispatch, boltffi_ffi_notify, instance);
    boltffi_ffi_watch_thread(instance->environment);
    return instance->environment;
}

BOLTFFI_NODE_EXPORT void boltffi_node_ffi_close(uint32_t environment) {
    boltffi_ffi_forget(environment);
}

BOLTFFI_NODE_EXPORT void boltffi_node_ffi_drain(uint32_t environment) {
    boltffi_node_drain(environment);
}

/* Waits for a message. Answers one when there is one, zero after `milliseconds`, and minus one once the environment is closed. */
BOLTFFI_NODE_EXPORT int32_t boltffi_node_ffi_wait(uint32_t id, uint32_t milliseconds) {
    boltffi_node_environment *environment;
    boltffi_ffi_instance *instance;
    int32_t answer;
    boltffi_node_lock();
    environment = boltffi_node_find(id);
    if (environment == NULL) {
        boltffi_node_unlock();
        return -1;
    }
    instance = (boltffi_ffi_instance *)environment->data;
    if (!instance->posted) {
        environment->sleepers += 1;
        boltffi_ffi_sleep(&environment->queued, milliseconds);
        environment->sleepers -= 1;
        if (environment->closed) {
            if (environment->sleepers == 0) {
                boltffi_node_discard(environment);
            }
            boltffi_node_unlock();
            return -1;
        }
    }
    answer = instance->posted ? 1 : 0;
    instance->posted = false;
    boltffi_node_unlock();
    return answer;
}

BOLTFFI_NODE_EXPORT uint64_t boltffi_node_ffi_take_callback(uint64_t address) {
    return boltffi_node_take_callback(address);
}
