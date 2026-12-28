# Node.js demo

Tests for the targets that run a native library in Node.js.

`test-demo.sh node-api` packs the [demo crate](../../demo) and the [fixture crate](fixture), then runs these suites against the packages:

- the suites of the [wasm demo](../wasm/tests), because both targets declare the same module
- [`tests/demo`](tests/demo), for demo cases that the wasm library cannot run
- [`tests/fixture`](tests/fixture), for threads, worker threads, the end of the process, pointer-wide integers and names that need an escape
- [`tests/node-ffi`](tests/node-ffi) and [`tests/node`](tests/node), for the one target with that name

`test-demo.sh node-ffi` does the same for `node:ffi`. `test-demo.sh node node-ffi` and `test-demo.sh node node-api` do it for the package that uses both, and the last argument names the loader that the running Node.js has to choose. `NODE_OPTIONS=--experimental-ffi` and `NODE_OPTIONS=--no-experimental-ffi` change what it can choose.

`--pack` stops after packing, and `--test` runs the suites against packages that are there already. Packing needs `tsc` on the path.
