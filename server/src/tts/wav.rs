//! WAV encoding: PCM 16-bit mono, written with `hound`.

use std::io::Cursor;

use hound::{SampleFormat, WavSpec, WavWriter};

/// Encode float samples in [-1.0, 1.0] as a PCM 16-bit mono WAV in memory.
/// Out-of-range samples are clamped before scaling.
pub fn encode_pcm16(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, hound::Error> {
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        sample_format: SampleFormat::Int,
        bits_per_sample: 16,
    };
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = WavWriter::new(&mut cursor, spec)?;
        for s in samples {
            let clamped = s.clamp(-1.0, 1.0);
            writer.write_sample((clamped * i16::MAX as f32) as i16)?;
        }
        writer.finalize()?;
    }
    Ok(cursor.into_inner())
}