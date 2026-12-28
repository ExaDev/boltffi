import type { NativeAbi } from "./runtime/node.js";

export const abi: NativeAbi = {
  slots: [
{% for slot in slots %}    ["{{ slot.import() }}", "{{ slot.signature() }}"],
{% endfor %}  ],
};
