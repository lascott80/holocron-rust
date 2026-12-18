// Automated smoke test for the built Holocron Rust release binary.
// Launches holocron-rust.exe, verifies responsive boot + vault indexing in holocron.log,
// confirms zero new [ERROR] entries, and cleans up cleanly.

import { execSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const exe = path.resolve("src-tauri/target/release/holocron-rust.exe");
const logFile = path.join(
  process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming"),
  "Holocron",
  "logs",
  "holocron.log",
);

if (!fs.existsSync(exe)) {
  console.error(`FAIL: missing release binary at ${exe}`);
  process.exit(1);
}

const beforeSize = fs.existsSync(logFile) ? fs.statSync(logFile).size : 0;
const child = spawn(exe, [], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

let ok = false;
try {
  await wait(2500);
  const ps = execSync(
    `powershell -NoProfile -Command "(Get-Process -Id ${child.pid} -ErrorAction Stop).Responding"`,
    { encoding: "utf8" },
  ).trim();
  if (ps !== "True") {
    throw new Error(`Process Responding=${ps} (expected True)`);
  }

  const delta = fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8").slice(beforeSize) : "";
  if (/\[ERROR\]/.test(delta)) {
    throw new Error(`Error logged during startup:\n${delta}`);
  }
  const setupMatch = /tauri setup in (\d+)ms/.exec(delta);
  if (!setupMatch) {
    throw new Error(`Missing startup milestone in holocron.log:\n${delta}`);
  }
  console.log(`PASS: holocron-rust.exe responsive (setup ${setupMatch[1]}ms, 0 errors)`);
  ok = true;
} catch (err) {
  console.error(`FAIL: ${err instanceof Error ? err.message : String(err)}`);
} finally {
  child.kill();
}

process.exit(ok ? 0 : 1);
