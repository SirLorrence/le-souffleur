import io
import wave

import numpy as np
import pytest

from app import kitten


class FakeKittenModel:
    """Stand-in for KittenTTS2Tiny: two voices, one second of silence per call."""

    sample_rate = 24000

    def __init__(self):
        self.calls = []

    def voices(self, language=None):
        return [
            {"key": "eleanor", "name": "Eleanor", "description": "", "language": "en"},
            {"key": "camille", "name": "Camille", "description": "", "language": "fr"},
        ]

    def generate(self, text, voice=None, language=None, speed=1.0):
        self.calls.append((text, voice, language))
        return np.zeros(self.sample_rate, dtype=np.float32)


@pytest.fixture
def fake_model(monkeypatch):
    model = FakeKittenModel()
    monkeypatch.setattr(kitten, "_model", model)
    monkeypatch.setattr(kitten, "_voice_map", None)
    yield model


def test_list_voices_shape(fake_model):
    voices = kitten.list_voices()
    assert {v["id"] for v in voices} == {"eleanor-en", "camille-fr"}
    for v in voices:
        assert {"id", "name", "lang", "engine"} <= set(v)
        assert v["engine"] == "kitten"
        assert "(" in v["name"]  # display name carries the language


def test_synthesize_passes_voice_and_language(fake_model):
    samples, sr = kitten.synthesize("Bonjour.", "camille-fr")
    assert sr == 24000
    assert samples.shape[0] == 24000
    assert fake_model.calls == [("Bonjour.", "camille", "fr")]


def test_unknown_voice_raises(fake_model):
    with pytest.raises(kitten.UnknownVoice):
        kitten.synthesize("hi", "ghost-en")


from fastapi.testclient import TestClient
from app.main import app

client = TestClient(app)


def _wav(resp):
    assert resp.status_code == 200
    assert resp.headers["content-type"] == "audio/wav"
    with wave.open(io.BytesIO(resp.content)) as w:
        return w.getframerate(), w.getnframes()


def test_synthesize_prefix_routes_to_kitten(fake_model, monkeypatch):
    kokoro_calls = []

    def fake_kokoro(text, voice_id):
        kokoro_calls.append(voice_id)
        return np.zeros(1200, dtype=np.float32), 24000

    monkeypatch.setattr("app.tts.synthesize", fake_kokoro)
    resp = client.post("/synthesize", json={"text": "Hi.", "voice_id": "kitten:eleanor-en"})
    assert _wav(resp) == (24000, 24000)
    assert fake_model.calls == [("Hi.", "eleanor", "en")]
    assert kokoro_calls == []  # the Kokoro path is untouched


def test_synthesize_plain_voice_still_kokoro(fake_model, monkeypatch):
    kokoro_calls = []

    def fake_kokoro(text, voice_id):
        kokoro_calls.append(voice_id)
        return np.zeros(1200, dtype=np.float32), 24000

    monkeypatch.setattr("app.tts.synthesize", fake_kokoro)
    resp = client.post("/synthesize", json={"text": "Hi.", "voice_id": "af_heart"})
    assert _wav(resp) == (24000, 1200)
    assert kokoro_calls == ["af_heart"]
    assert fake_model.calls == []


def test_synthesize_unknown_kitten_voice_422(fake_model):
    resp = client.post("/synthesize", json={"text": "Hi.", "voice_id": "kitten:ghost-en"})
    assert resp.status_code == 422
    assert "ghost-en" in resp.json()["detail"]


def test_kitten_voices_endpoint(fake_model):
    resp = client.get("/kitten/voices")
    assert resp.status_code == 200
    assert {v["id"] for v in resp.json()} == {"eleanor-en", "camille-fr"}


def test_synthesize_text_kitten_single_call(fake_model):
    resp = client.post("/synthesize_text", json={"text": "One. Two.", "voice_id": "kitten:camille-fr"})
    assert _wav(resp) == (24000, 24000)  # one generate call, no per-sentence gaps
    assert fake_model.calls == [("One. Two.", "camille", "fr")]


def test_synthesize_text_kitten_empty_422(fake_model):
    resp = client.post("/synthesize_text", json={"text": "   ", "voice_id": "kitten:camille-fr"})
    assert resp.status_code == 422
    assert resp.json()["detail"] == "Nothing to speak"


@pytest.mark.integration
def test_kitten_real_voices():
    voices = kitten.list_voices()
    langs = {v["lang"] for v in voices}
    assert {"en", "fr"} <= langs
    samples, sr = kitten.synthesize("Hello world.", "eleanor-en")
    assert sr == 24000
    assert samples.shape[0] > sr * 0.2