// Wires the top-bar controls and keyboard shortcuts to the player.
// Speed is shared with the pill via chrome.storage.local key "pill.speed",
// and with the tray/CLI via the server's /config endpoint.
import { pushRemoteConfig, storageLocal } from "./remote-config.js";

const SPEED_MIN = 0.5;
const SPEED_MAX = 2.0;
const SPEED_DEFAULT = 1;

// Clamp to the slider range; anything unusable falls back to 1.0×.
export function clampSpeed(rate) {
  const v = Number(rate);
  if (!Number.isFinite(v)) return SPEED_DEFAULT;
  return Math.min(SPEED_MAX, Math.max(SPEED_MIN, v));
}

// Slider granularity is 0.05 — keep persisted values tidy (1.3000000000000003 → 1.3).
const round2 = (v) => Math.round(v * 20) / 20;
const fmtRate = (v) => `${Math.round(v * 100) / 100}×`;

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

  // Push the new speed to the tray/CLI (debounced — the slider fires per tick).
  let speedPushTimer = 0;
  const pushSpeed = (v) => {
    clearTimeout(speedPushTimer);
    speedPushTimer = setTimeout(() => { pushRemoteConfig({ speed: v }); }, 250);
  };

  els.speedInput.addEventListener("input", () => {
    userTouchedSpeed = true;
    const rate = round2(clampSpeed(els.speedInput.value));
    player.setSpeed(rate);
    els.speedLabel.textContent = fmtRate(rate);
    const store = storageLocal();
    if (store) store.set({ "pill.speed": rate }).catch(() => {});
    pushSpeed(rate);
  });

  els.voiceSelect.addEventListener("change", () => onVoiceChange(els.voiceSelect.value));

  document.addEventListener("keydown", (e) => {
    if (e.target.matches("input, textarea, select")) return;
    if (e.code === "Space") { e.preventDefault(); togglePlay(); }
    else if (e.code === "ArrowRight") { e.preventDefault(); player.next(); setPlayIcon(); }
    else if (e.code === "ArrowLeft") { e.preventDefault(); player.prev(); setPlayIcon(); }
  });

  return { setPlayIcon, applySpeed };
}
