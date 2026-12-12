// The desktop executable only needs Rust. The bundler wraps the finished
// executable in an app or installer and handles optional release signing.
import { spawnSync } from "node:child_process";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath } from "node:url";

const [action, ...args] = process.argv.slice(2);
const cli = fileURLToPath(
  new URL("../node_modules/@tauri-apps/cli/tauri.js", import.meta.url),
);
const env = { ...process.env };
const pathKey =
  Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
env[pathKey] = [join(homedir(), ".cargo", "bin"), env[pathKey]].join(delimiter);
if (process.platform === "darwin" && action === "bundle") {
  env.MACOSX_DEPLOYMENT_TARGET = "13.0";
  env.APPLE_SIGNING_IDENTITY ||= "-";
}
if (process.platform === "win32" && action === "bundle") {
  // The NSIS package does not install the Visual C++ redistributable.
  env.RUSTFLAGS = [env.RUSTFLAGS, "-Ctarget-feature=+crt-static"]
    .filter(Boolean)
    .join(" ");
}

function run(command, options) {
  const result = spawnSync(command, options, { stdio: "inherit", env });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

const manifest = ["--manifest-path", "src-tauri/Cargo.toml"];
if (action === "bundle") {
  run("cargo", [
    "build",
    ...manifest,
    "--locked",
    "--release",
    "--bin",
    "sourceneo",
  ]);
  run(process.execPath, [cli, "bundle", "--no-binary-patching", ...args]);
} else if (action === "fmt") {
  run("cargo", [action, ...manifest, ...args]);
} else {
  run("cargo", [action, ...manifest, "--locked", ...args]);
}
