// End-to-end reproduction in a real (headless) Chromium/Brave via CDP.
//
// Loads the SHIPPED extension (extension/) into a fresh Brave profile, then
// introspects the extension's offscreen document. Before the fix the offscreen
// throws in super() and broadcasts state:"error" with voices:[] — the
// reported symptom. With the fix, buildEngines() resolves and returns voices.
//
// The extension fetches /tts/providers from SOUFFLEUR_BASE (localhost:8000).
// That server was running during the session. We do not start or stop it.

import { spawn } from "node:child_process";

const CDP = 9334;
const EXT = "/home/zro/repos/le-souffleur/extension";
const PROFILE = "/tmp/le-souffleur-pill-cdp2";

const errLog = [];
const brave = spawn(
  "/opt/brave-bin/brave",
  [
    "--headless=new",
    "--no-first-run",
    "--no-default-profile-check",
    `--user-data-dir=${PROFILE}`,
    `--remote-debugging-port=${CDP}`,
    `--load-extension=${EXT}`,
    "--disable-features=PaintHolding",
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", "pipe"] }
);
brave.stderr.on("data", (d) => errLog.push(String(d)));

async function waitForCdp() {
  for (let i = 0; i < 40; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${CDP}/json/version`);
      if (r.ok) return await r.json();
    } catch (_) {
      /* retry */
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  return null;
}

async function cdps(endpointPath, method = "GET") {
  const r = await fetch(`http://127.0.0.1:${CDP}${endpointPath}`, { method });
  if (!r.ok) throw new Error(`cdps ${method} ${endpointPath} -> ${r.status}`);
  return r.json();
}

async function wsConnect(target) {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((res, rej) => {
    ws.addEventListener("open", res, { once: true });
    ws.addEventListener("error", rej, { once: true });
  });
  return ws;
}

let nextId = 1;
function send(ws, method, params = {}) {
  return new Promise((res, rej) => {
    const id = nextId++;
    ws.send(JSON.stringify({ id, method, params }));
    const handler = (evt) => {
      const msg = JSON.parse(evt.data);
      if (msg.id === id) {
        ws.removeEventListener("message", handler);
        if (msg.error) rej(new Error(JSON.stringify(msg.error)));
        else res(msg.result);
      }
    };
    ws.addEventListener("message", handler);
  });
}

async function evalIn(ws, expr) {
  const res = await send(ws, "Runtime.evaluate", {
    expression: expr,
    awaitPromise: true,
    returnByValue: true,
  });
  if (res.exceptionDetails) {
    return { ok: false, error: res.exceptionDetails.text };
  }
  return res.result;
}

async function main() {
  const browser = await waitForCdp();
  if (!browser) {
    console.error("Brave did not expose CDP in time.");
    console.error(errLog.slice(-40).join("\n"));
    brave.kill();
    return process.exit(3);
  }
  console.log("browser:", browser.Browser, browser["DevTools-Version"]);

  const offscreen = await cdps(
    "/json/new?chrome-extension://nhakcjciojedgddmcopgmbcnbefnmfoi/offscreen.html",
    "PUT"
  );
  const offws = await wsConnect(offscreen);
  console.log("opened offscreen.html");
  await new Promise((r) => setTimeout(r, 1500));

  const evalResult = await evalIn(offws, `
    (async () => {
      try {
        const mod = await import("./lib/tts/engines.js");
        const engines = await mod.buildEngines();
        const groups = await mod.voiceOptions(engines);
        return { ok: true, engines: engines.map(e => e.id), groups };
      } catch (e) {
        return { ok: false, error: String(e && e.message || e) };
      }
    })()
  `);
  console.log("offscreen.buildEngines:", JSON.stringify(evalResult));

  await offws.close();
  brave.kill();
  process.exit(evalResult.ok && Array.isArray(evalResult.value?.engines) && evalResult.value.engines.length > 0 ? 0 : 1);
}

main();
