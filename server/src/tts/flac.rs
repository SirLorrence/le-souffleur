//! FLAC encoding for the server.
//!
//! The WAV module (`souffleur_shared::wav`) has no dependencies so it can
//! compile for wasm. FLAC encoding needs the `flacenc` crate, so it lives here
//! and stays native-only. It converts the f32 samples in [-1, 1] to 16-bit
//! signed integers and runs them through the flacenc encoder.

use flacenc::component::BitRepr;
use flacenc::error::Verify;

/// Encode float samples in [-1.0, 1.0] as a FLAC bitstream.
///
/// The output is a valid FLAC file with an embedded metadata block. A mono,
/// monoaural stream encodes cleanly.
pub fn encode_flac(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    // The flacenc encoder takes 16-bit interleaved samples. Scale the f32
    // samples into that range. Out-of-range input is clamped by the cast, so
    // the encoder never sees a value outside [-32768, 32767].
    let pcm = samples
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i32)
        .collect::<Vec<i32>>();

    let channels = 1usize;
    let bits_per_sample = 16usize;
    let sr = sample_rate as usize;

    // The encoder owns a config after `into_verified`; take the first tuple
    // element, which is the encoder itself, on success.
    let encoder = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|_| "Flac encode config invalid".to_string())?;
    let source = flacenc::source::MemSource::from_samples(&pcm, channels, bits_per_sample, sr);

    let stream = flacenc::encode_with_fixed_block_size(&encoder, source, encoder.block_size)
        .map_err(|e| format!("Flac encode failed: {e}"))?;

    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| format!("Flac stream encode failed: {e}"))?;

    Ok(sink.as_slice().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(samples: &[f32], sample_rate: u32) -> Vec<u8> {
        encode_flac(samples, sample_rate).expect("Flac encode should succeed")
    }

    #[test]
    fn flac_header_is_an_ffmp() {
        let flac = encode(&[0.0_f32; 16], 24_000);
        assert_eq!(&flac[0..4], b"fLaC");
        // First metadata block: set, type 0 (STREAMINFO), no padding.
        assert_eq!(flac[4] & 0x80, 0x80);
        assert_eq!(flac[4] & 0x7f, 0);
    }

    #[test]
    fn empty_input_encodes() {
        let flac = encode(&[], 24_000);
        assert_eq!(&flac[0..4], b"fLaC");
    }

    #[test]
    fn nonempty_signal_encodes_without_error() {
        let samples: Vec<f32> = (0..4096).map(|i| (i as f32 / 4096.0).sin() * 0.9).collect();
        let flac = encode(&samples, 22_050);
        assert_eq!(&flac[0..4], b"fLaC");
    }
}
