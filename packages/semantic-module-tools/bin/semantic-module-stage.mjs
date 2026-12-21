#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const manifest = fileURLToPath(new URL("../rust/Cargo.toml", import.meta.url));
const result = spawnSync(
  "cargo",
  ["+1.98.1", "run", "--quiet", "--manifest-path", manifest, "--", ...process.argv.slice(2)],
  { stdio: "inherit" },
);
if (result.error) {
  console.error(`semantic-module-stage: ${result.error.message}`);
  process.exitCode = 1;
} else {
  process.exitCode = result.status ?? 1;
}
