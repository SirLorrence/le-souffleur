// Wires the top-bar controls and keyboard shortcuts to the player.
// Speed is shared with the pill via chrome.storage.local key "pill.speed".
const SPEED_MIN = 0.5;
const SPEED_MAX = 2.0;
const SPEED_DEFAULT = 1;

// Clamp to the slider range; anything unusable falls back to 1.0×.
export function clampSpeed(rate) {
  const v = Number(rate);
  if (!Number.isFinite(v)) return SPEED_DEFAULT;
  return Math.min(SPEED_MAX, Math.max(SPEED_MIN, v));
}

// Slider granularity is 0.1 — keep persisted values tidy (1.3000000000000003 → 1.3).
const round1 = (v) => Math.round(v * 10) / 10;
const fmtRate = (v) => `${Math.round(v * 100) / 100}×`;

function storageLocal() {
  try {
    if (typeof chrome !== "undefined" && chrome.storage && chrome.storage.local) return chrome.storage.local;
  } catch (_) { /* not in an extension context */ }
  return null;
}

export function wireControls({ player, els, onVoiceChange }) {
  const setPlayIcon = () => {
    els.playBtn.innerHTML = player.isPaused() ? "&#9658;" : "&#10073;&#10073;";
  };

  const togglePlay = () => {
    if (player.isPaused()) player.play();
    else player.pause();
    setPlayIcon();
  };

  els.playBtn.addEventListener("click", togglePlay);
  els.nextBtn.addEventListener("click", () => { player.next(); setPlayIcon(); });
  els.prevBtn.addEventListener("click", () => { player.prev(); setPlayIcon(); });
  els.stopBtn.addEventListener("click", () => { player.stop(); setPlayIcon(); });

  let userTouchedSpeed = false;

  const applySpeed = (rate) => {
    const v = clampSpeed(rate);
    player.setSpeed(v);
    els.speedInput.value = String(v);
    els.speedLabel.textContent = fmtRate(v);
  };

  // Startup: adopt the speed the pill persisted (default 1.0×). If the user
  // touches the slider before the read resolves, their value wins.
  (async () => {
    const store = storageLocal();
    if (!store) return;
    try {
      const o = await store.get(["pill.speed"]);
      if (userTouchedSpeed) return;
      applySpeed(o ? o["pill.speed"] : SPEED_DEFAULT);
    } catch (_) {
      if (!userTouchedSpeed) applySpeed(SPEED_DEFAULT);
    }
  })();

  els.speedInput.addEventListener("input", () => {
    userTouchedSpeed = true;
    const rate = round1(clampSpeed(els.speedInput.value));
    player.setSpeed(rate);
    els.speedLabel.textContent = fmtRate(rate);
    const store = storageLocal();
    if (store) store.set({ "pill.speed": rate }).catch(() => {});
  });

  els.voiceSelect.addEventListener("change", () => onVoiceChange(els.voiceSelect.value));

  document.addEventListener("keydown", (e) => {
    if (e.target.matches("input, textarea, select")) return;
    if (e.code === "Space") { e.preventDefault(); togglePlay(); }
    else if (e.code === "ArrowRight") { e.preventDefault(); player.next(); setPlayIcon(); }
    else if (e.code === "ArrowLeft") { e.preventDefault(); player.prev(); setPlayIcon(); }
  });

  return { setPlayIcon };
}
