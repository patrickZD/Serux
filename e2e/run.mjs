// Runs one end-to-end scenario against the real Serux window.
//
//   node e2e/run.mjs <scenario> [--keep-home <dir>] [--out <dir>] [--port 9333]
//
// A scenario is a module in e2e/scenarios/ that exports `phases`: a list of
// { name, run(page, ctx) } steps. Each phase starts a fresh app process on the
// same data directory, so "restart and check" is a real restart.
//
// Not part of `npm test` or CI: it needs a desktop session and a built toolchain,
// like AgentMix's UI suite (see e2e/README.md).

import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { connect, sleep } from "./cdp.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function argValue(name, fallback) {
  const at = process.argv.indexOf(name);
  return at === -1 ? fallback : process.argv[at + 1];
}

function portIsFree(port) {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.once("error", () => resolve(false));
    server.once("listening", () => server.close(() => resolve(true)));
    server.listen(port, "127.0.0.1");
  });
}

/** Stop a process and everything it started. Only called on what this run launched. */
function killTree(child) {
  if (child.pid === undefined || child.exitCode !== null) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/F", "/T", "/PID", String(child.pid)], { stdio: "ignore" });
  } else {
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch {
      child.kill("SIGKILL");
    }
  }
}

async function runPhase(phase, { home, out, debugPort, devPort }) {
  // A dev server somebody else left running would be reused, and then this run
  // would test whatever it serves. Refuse instead of killing a process we do not own.
  if (!(await portIsFree(devPort))) {
    throw new Error(
      `port ${devPort} is already in use. Close the running dev server first; this script does not stop processes it did not start.`,
    );
  }
  const log = fs.openSync(path.join(out, `dev-${phase.name}.log`), "w");
  const npm = process.platform === "win32" ? "npm.cmd" : "npm";
  const app = spawn(npm, ["run", "tauri", "dev"], {
    cwd: root,
    stdio: ["ignore", log, log],
    shell: process.platform === "win32",
    detached: process.platform !== "win32",
    env: {
      ...process.env,
      SERUX_HOME: home,
      // Read by the WebView2 runtime of this process tree only.
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${debugPort}`,
    },
  });
  let page = null;
  try {
    page = await connect(debugPort);
    await answerFirstRunPrompts(page);
    const ctx = { out, home, language: await detectLanguage(page) };
    return await phase.run(page, ctx);
  } finally {
    page?.close();
    killTree(app);
    await sleep(1500);
  }
}

/** A fresh window profile asks for a language and a theme first. Answer by clicking. */
async function answerFirstRunPrompts(page) {
  await page.waitFor("document.body.innerText.length > 0", "the first screen", 30000);
  if (await page.js(`!!document.querySelector('[data-testid="language-prompt"]')`)) {
    await page.click("English");
    await page.click("Continue");
  }
  if (await page.js(`!!document.querySelector('[data-testid="theme-prompt"]')`)) {
    await page.click("Continue");
  }
}

async function detectLanguage(page) {
  return (await page.js("document.documentElement.lang")) === "en" ? "en" : "zh";
}

const scenarioName = process.argv[2];
if (scenarioName === undefined || scenarioName.startsWith("--")) {
  console.error("usage: node e2e/run.mjs <scenario> [--keep-home <dir>] [--out <dir>] [--port 9333]");
  process.exit(2);
}

const scenarioFile = path.join(root, "e2e", "scenarios", `${scenarioName}.mjs`);
if (!fs.existsSync(scenarioFile)) {
  console.error(`no scenario ${scenarioName}: expected ${scenarioFile}`);
  process.exit(2);
}
const { phases } = await import(pathToFileURL(scenarioFile).href);

// Scratch output goes under <repo>/tmp (git-ignored), so it is easy to find and
// does not leak into the system temp directory. The data directory is still a
// fresh one per run, so the real ~/.serux is never touched.
const scratch = path.join(root, "tmp", "e2e");
fs.mkdirSync(scratch, { recursive: true });
const home = argValue("--keep-home", fs.mkdtempSync(path.join(scratch, "home-")));
const out = argValue("--out", fs.mkdtempSync(path.join(scratch, "out-")));
const debugPort = Number(argValue("--port", "9333"));
fs.mkdirSync(home, { recursive: true });
fs.mkdirSync(out, { recursive: true });
console.log(`data directory: ${home}`);
console.log(`screenshots and logs: ${out}`);

let failed = 0;
for (const phase of phases) {
  console.log(`\n== ${phase.name}`);
  try {
    const failures = (await runPhase(phase, { home, out, debugPort, devPort: 1420 })) ?? [];
    failed += failures.length;
  } catch (error) {
    failed += 1;
    console.log(`ERROR ${error instanceof Error ? error.message : String(error)}`);
  }
}
console.log(failed === 0 ? "\nALL PASSED" : `\n${failed} FAILED`);
process.exit(failed === 0 ? 0 : 1);
