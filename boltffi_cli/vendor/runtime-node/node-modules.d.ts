// The parts of Node.js that the Node.js runtime uses. Declaring them here lets a package compile without `@types/node`.

declare module "node:fs" {
  export function existsSync(path: string): boolean;
}

declare module "node:url" {
  export function fileURLToPath(url: string | URL): string;
}

declare module "node:process" {
  interface Process {
    readonly platform: string;
    readonly arch: string;
    readonly version: string;
    /** Absent unless the process runs under the permission model. */
    readonly permission?: { has(scope: string): boolean };
    readonly report?: { getReport(): object };
    dlopen(module: object, path: string): void;
    /** Absent before Node.js 22.3. */
    getBuiltinModule?(name: string): object | undefined;
    on(event: "exit", listener: () => void): this;
  }
  const process: Process;
  export default process;
}

declare module "node:worker_threads" {
  export class Worker {
    constructor(module: URL, options: { workerData: unknown; execArgv: readonly string[] });
    on(event: "message", listener: () => void): this;
    ref(): void;
    unref(): void;
  }
  interface MessagePort {
    postMessage(message: unknown): void;
  }
  export const parentPort: MessagePort | null;
  export const workerData: unknown;
}

declare function setImmediate(callback: () => void): { unref(): void };
