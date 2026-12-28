{% if node_ffi %}import type { FfiAbi } from "./runtime/node-ffi.js";

export const abi: FfiAbi = {
{% else %}import type { NativeAbi } from "./runtime/node.js";

export const abi: NativeAbi = {
{% endif %}  slots: [
{% for slot in slots %}    ["{{ slot.import() }}", "{{ slot.signature() }}"],
{% endfor %}  ],
{% if node_ffi %}  functions: {
{% for export in exports %}    {{ export.name() }}: "{{ export.signature() }}",
{% endfor %}  },
{% endif %}};
