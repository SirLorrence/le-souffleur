import os

import numpy as np

# The model name is config, not code: switching tiers is one env var. Tiny family
# (KittenTTS2Tiny): pico ~14 MB / nano ~24 MB / mini ~89 MB on disk, all Apache-2.0.
MODEL = os.environ.get("SOUFFLEUR_KITTEN_MODEL", "KittenML/kitten-tts-2-mini")

# The model is created lazily on first use and stays resident, mirroring tts.py.
_model = None
_voice_map: dict[str, dict] | None = None


class UnknownVoice(Exception):
    """The loaded Kitten model has no voice with this id."""


def get_model():
    global _model
    if _model is None:
        from kittenml import KittenTTS

        # backend="onnx" runs on CPU: the GPU belongs to ollama.
        _model = KittenTTS(MODEL, backend="onnx")
    return _model


def _voices_by_id() -> dict[str, dict]:
    """Voice ids are "<key>-<language>": keys like 'eleanor' repeat across six
    languages, so the key alone is not an identity."""
    global _voice_map
    if _voice_map is None:
        _voice_map = {f"{v['key']}-{v['language']}": v for v in get_model().voices()}
    return _voice_map


def list_voices() -> list[dict]:
    return [
        {
            "id": voice_id,
            "name": f"{v.get('name') or v['key']} ({v.get('language', '')})",
            "lang": v.get("language", ""),
            "engine": "kitten",
        }
        for voice_id, v in _voices_by_id().items()
    ]


def synthesize(text: str, voice_id: str):
    """Synthesize text. Returns (float32 mono samples, sample_rate).

    Kitten chunks long text internally, so the whole text goes in one call.
    Raises UnknownVoice for an id the loaded model does not have.
    """
    model = get_model()
    voice = _voices_by_id().get(voice_id)
    if voice is None:
        raise UnknownVoice(f"Unknown Kitten voice: {voice_id}")
    audio = model.generate(text, voice=voice["key"], language=voice.get("language") or None)
    return np.asarray(audio, dtype=np.float32), model.sample_rate