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
    readonly report?: { getReport(): object };
    dlopen(module: object, path: string): void;
  }
  const process: Process;
  export default process;
}
