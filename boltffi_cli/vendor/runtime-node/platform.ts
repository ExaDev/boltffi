import { existsSync } from "node:fs";
import process from "node:process";
import { fileURLToPath } from "node:url";

/** Whether this process runs on musl rather than on glibc, which cannot load each other's libraries. */
function usesMusl(): boolean {
  const report = process.report?.getReport() as { header?: { glibcVersionRuntime?: string } } | undefined;
  return report?.header?.glibcVersionRuntime === undefined;
}

/** The name of the directory that holds the library for this process, such as `darwin-arm64` or `linux-x64-musl`. */
export function platformName(): string {
  const name = `${process.platform}-${process.arch}`;
  return process.platform === "linux" && usesMusl() ? `${name}-musl` : name;
}

/** The path of the package's native file `file` for this process. `base` is the URL of a module at the package's root. */
export function nativeFile(base: string, file: string): string {
  const platform = platformName();
  const path = fileURLToPath(new URL(`./native/${platform}/${file}`, base));
  if (!existsSync(path)) {
    throw new Error(`This package has no native library for ${platform}: ${path} does not exist`);
  }
  return path;
}
