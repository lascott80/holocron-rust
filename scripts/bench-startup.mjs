// Side-by-side startup & memory benchmark for Holocron (Rust/Tauri vs Electron).
// Usage: node scripts/bench-startup.mjs [runs]

import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const runs = Math.max(1, Number(process.argv[2] ?? 3));
const rustExe = path.resolve("src-tauri/target/release/holocron-rust.exe");
const logFile = path.join(process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming"), "Holocron", "logs", "holocron.log");

if (!fs.existsSync(rustExe)) {
  console.error(`Missing release binary: ${rustExe}\nRun 'npm run tauri:build' first.`);
  process.exit(1);
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function measureRustRun(index) {
  const beforeLen = fs.existsSync(logFile) ? fs.statSync(logFile).size : 0;
  const t0 = performance.now();
  const child = spawn(rustExe, [], { stdio: "ignore" });

  let setupMs = null;
  let indexedMs = null;
  const deadline = performance.now() + 8000;
  while (performance.now() < deadline) {
    await wait(50);
    if (fs.existsSync(logFile)) {
      const text = fs.readFileSync(logFile, "utf8").slice(beforeLen);
      const mSetup = /tauri setup in (\d+)ms/.exec(text);
      const mIdx = /total since launch: (\d+)ms/.exec(text);
      if (mSetup) setupMs = Number(mSetup[1]);
      if (mIdx) {
        indexedMs = Number(mIdx[1]);
        break;
      }
    }
  }
  const wallMs = Math.round(performance.now() - t0);
  child.kill();
  await wait(300);
  console.log(`Run ${index + 1}: tauri setup = ${setupMs ?? "?"}ms | vault indexed = ${indexedMs ?? "?"}ms | wall = ${wallMs}ms`);
  return { setupMs, indexedMs, wallMs };
}

console.log(`Benchmarking ${rustExe} (${(fs.statSync(rustExe).size / 1024 / 1024).toFixed(2)} MB) over ${runs} runs...`);
const results = [];
for (let i = 0; i < runs; i++) {
  results.push(await measureRustRun(i));
}
const avg = (vals) => {
  const nums = vals.filter((v) => typeof v === "number");
  return nums.length ? Math.round(nums.reduce((a, b) => a + b, 0) / nums.length) : null;
};
console.log(`Average: setup = ${avg(results.map((r) => r.setupMs))}ms | indexed = ${avg(results.map((r) => r.indexedMs))}ms`);
