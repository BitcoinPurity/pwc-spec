// Builds the native library in release mode and copies it to natives/<os>-<arch>/, where the SDK loads it from.
// It cannot import src/native.ts, which loads the library.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const NATIVE = join(ROOT, "native");
const PLATFORMS: Record<string, [string, string]> = {
  "linux-x64": ["linux-x86_64", "libpwc_provider_node.so"],
  "linux-arm64": ["linux-aarch64", "libpwc_provider_node.so"],
  "darwin-arm64": ["macos-aarch64", "libpwc_provider_node.dylib"],
  "win32-x64": ["windows-x86_64", "pwc_provider_node.dll"],
};

const found = PLATFORMS[`${process.platform}-${process.arch}`];
if (!found) {
  throw new Error(`the package has no library for ${process.platform}-${process.arch}`);
}
const [platform, built] = found;
execFileSync(process.env.CARGO ?? "cargo", ["build", "--release", "--locked"], { cwd: NATIVE, stdio: "inherit" });
const target = join(ROOT, "natives", platform);
mkdirSync(target, { recursive: true });
copyFileSync(join(NATIVE, "target", "release", built), join(target, "pwc_provider_node.node"));
console.log(join(target, "pwc_provider_node.node"));
