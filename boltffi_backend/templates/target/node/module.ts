import { BoltFFICancelledError, BoltFFIHandle, CallbackRegistry, NativeModule, StreamCancellable, StreamSession, matchWireResult, utf8ByteCount, wireArraySize, wireMapSize, wireOptionalSize, wireResultSize, wireStringSize, writeUnexpectedCallbackError } from "./runtime/node.js";
import type { Duration, NativeExports, NativeImports, WireCodec, WireResult } from "./runtime/node.js";
import { load } from {{ loader }};
import { abi as _abi } from {{ abi }};

const __boltffiAsUintN = BigInt.asUintN;
const _callbackImports: NativeImports = {};
{{ closure_adapters }}
