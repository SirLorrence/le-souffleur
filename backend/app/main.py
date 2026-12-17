from fastapi import FastAPI, HTTPException, Response
import numpy as np

from . import extract as extract_mod
from . import tts
from .models import ExtractRequest, SynthRequest
from .segment import split_sentences

app = FastAPI(title="le souffleur (sidecar)")


@app.post("/extract")
def post_extract(req: ExtractRequest) -> dict:
    try:
        return extract_mod.extract(html=req.html, text=req.text, source_url=req.source_url)
    except extract_mod.ExtractionError as exc:
        raise HTTPException(status_code=422, detail=str(exc))


@app.post("/synthesize")
def post_synthesize(req: SynthRequest) -> Response:
    samples, sample_rate = tts.synthesize(req.text, req.voice_id)
    return Response(content=tts.to_wav_bytes(samples, sample_rate), media_type="audio/wav")


@app.post("/synthesize_text")
def post_synthesize_text(req: SynthRequest) -> Response:
    """Whole-text synthesis for the desktop daemon: split, synth each, concat one WAV."""
    chunks: list[np.ndarray] = []
    sr = tts.SAMPLE_RATE
    for sentence in split_sentences(req.text):
        samples, sr = tts.synthesize(sentence, req.voice_id)
        chunks.append(samples)
        chunks.append(np.zeros(int(sr * 0.2), dtype=np.float32))  # breath between sentences
    if not chunks:
        raise HTTPException(status_code=422, detail="Nothing to speak")
    return Response(content=tts.to_wav_bytes(np.concatenate(chunks), sr), media_type="audio/wav")
