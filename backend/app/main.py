from fastapi import FastAPI, HTTPException, Response
import numpy as np

from . import extract as extract_mod
from . import kitten
from . import tts
from .models import ExtractRequest, SynthRequest
from .segment import split_sentences

app = FastAPI(title="le souffleur (sidecar)")

# Voice-id prefix routing: "kitten:<key>-<lang>" selects Kitten-TTS 2, anything
# else keeps the Kokoro path. This is why the Rust routes and the daemon need
# no synthesis changes — the voice_id passes through verbatim.
KITTEN_PREFIX = "kitten:"


def _dispatch_synthesis(text: str, voice_id: str):
    """Returns (float32 mono samples, sample_rate) for either engine."""
    if voice_id.startswith(KITTEN_PREFIX):
        key = voice_id[len(KITTEN_PREFIX):]
        try:
            return kitten.synthesize(text, key)
        except kitten.UnknownVoice as exc:
            raise HTTPException(status_code=422, detail=str(exc))
    return tts.synthesize(text, voice_id)


@app.post("/extract")
def post_extract(req: ExtractRequest) -> dict:
    try:
        return extract_mod.extract(html=req.html, text=req.text, source_url=req.source_url)
    except extract_mod.ExtractionError as exc:
        raise HTTPException(status_code=422, detail=str(exc))


@app.get("/kitten/voices")
def get_kitten_voices() -> list[dict]:
    try:
        return kitten.list_voices()
    except Exception as exc:  # model download failed, bad SOUFFLEUR_KITTEN_MODEL, ...
        raise HTTPException(status_code=503, detail=f"Kitten model unavailable: {exc}")


@app.post("/synthesize")
def post_synthesize(req: SynthRequest) -> Response:
    samples, sample_rate = _dispatch_synthesis(req.text, req.voice_id)
    return Response(content=tts.to_wav_bytes(samples, sample_rate), media_type="audio/wav")


@app.post("/synthesize_text")
def post_synthesize_text(req: SynthRequest) -> Response:
    """Whole-text synthesis for the desktop daemon: one WAV out."""
    if req.voice_id.startswith(KITTEN_PREFIX):
        # Kitten chunks long text internally; no sentence loop, no gap padding.
        if not req.text.strip():
            raise HTTPException(status_code=422, detail="Nothing to speak")
        samples, sr = _dispatch_synthesis(req.text, req.voice_id)
        return Response(content=tts.to_wav_bytes(samples, sr), media_type="audio/wav")
    chunks: list[np.ndarray] = []
    sr = tts.SAMPLE_RATE
    for sentence in split_sentences(req.text):
        samples, sr = tts.synthesize(sentence, req.voice_id)
        chunks.append(samples)
        chunks.append(np.zeros(int(sr * 0.2), dtype=np.float32))  # breath between sentences
    if not chunks:
        raise HTTPException(status_code=422, detail="Nothing to speak")
    return Response(content=tts.to_wav_bytes(np.concatenate(chunks), sr), media_type="audio/wav")
