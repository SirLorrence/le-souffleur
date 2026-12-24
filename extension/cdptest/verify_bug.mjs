// Reproduction of the "No voices available / click does nothing" bug.
//
// Simulates the running local server (kokoro + kitten voices on :8000) by
// patching global fetch to return a providers JSON. Then it imports the
// SHIPPED engine registry (extension/lib/tts/engines.js) and calls
// buildEngines() + voiceOptions() exactly as offscreen.js does.
//
// Before the AudioEngine fix, every `new Engine()` throws in super()
// ("Cannot set properties of undefined (setting 'max')"), so buildEngines()
// rejects -> ensureEngines() rejects -> handlePrepare catches and broadcasts
// state:"error", voices:[]. That is the reported symptom.
//
// After the fix, buildEngines() resolves with engines and voiceOptions()
// returns groups with voice ids.

const providers = [
  {
    id: "kokoro-server",
    label: "Kokoro (local server)",
    available: true,
    local: true,
    voices: [{ id: "af_heart", name: "Heart (US, female)", lang: "en-us" }],
  },
  {
    id: "kitten",
    label: "Kitten (local server)",
    available: true,
    local: true,
    voices: [
      { id: "en_US:hailoon-medium", name: "Hailoon", lang: "en-us" },
      { id: "en_US:booklet-medium", name: "Booklet", lang: "en-us" },
    ],
  },
];

const realFetch = globalThis.fetch;
globalThis.fetch = async (url, opts) => {
  if (typeof url === "string" && url.includes("/tts/providers")) {
    return { ok: true, json: async () => providers };
  }
  return realFetch(url, opts);
};

const { buildEngines, voiceOptions } = await import(
  "../../extension/lib/tts/engines.js"
);

let result = "unknown";
let engines = [];
let groups = [];
try {
  engines = await buildEngines();
  groups = await voiceOptions(engines);
  result = "resolves";
} catch (err) {
  result = "rejects";
  console.error("BUILD_ENGINES THREW:", err);
}

console.log("buildEngines outcome :", result);
console.log("engines :", engines.map((e) => e.id));
console.log("groups  :", groups.map((g) => ({ engineId: g.engineId, voices: g.voices.length })));

const empty = engines.length === 0;
const rejects = result === "rejects";
if (rejects || empty) {
  console.log("\nSYMPTOM REPRODUCED: empty/errored engine list -> pill shows 'No voices available'");
  process.exit(2);
} else {
  console.log("\nOK: engines built, groups returned -> pill would show voices");
  process.exit(0);
}
