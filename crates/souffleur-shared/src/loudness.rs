//! Loudness normalisation for synthesised utterances.
//!
//! Every engine targets the same loudness (-20 dBFS RMS) with a hard peak
//! ceiling, so Kokoro, Kitten EN and Kitten FR land at the same level.

/// Target loudness for every synthesised utterance: -20 dBFS RMS.
pub const TARGET_RMS: f32 = 0.1;
/// Hard ceiling after gain. No sample may exceed this.
pub const MAX_PEAK: f32 = 0.98;
/// Below this RMS a clip is silence — never amplify noise into audio.
pub const MIN_RMS: f32 = 1e-4;
/// Gain clamp so a near-silent clip is not blasted. |+/-15.6 dB|.
pub const MIN_GAIN: f32 = 0.2;
pub const MAX_GAIN: f32 = 6.0;

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Bring `samples` to TARGET_RMS, limiting peak to MAX_PEAK. Returns the gain applied.
/// Silence (or near-silence) is returned untouched.
pub fn normalize_loudness(samples: &mut [f32]) -> f32 {
    let current = rms(samples);
    if current < MIN_RMS {
        return 1.0;
    }
    let peak = samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
    let mut gain = (TARGET_RMS / current).clamp(MIN_GAIN, MAX_GAIN);
    if peak * gain > MAX_PEAK {
        gain = MAX_PEAK / peak;
    }
    for s in samples.iter_mut() {
        *s *= gain;
    }
    gain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_clip_is_boosted_towards_target() {
        // 0.05 RMS sine -> gains up, lands near TARGET_RMS, no clipping.
        let mut s: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.1).sin() * 0.0707).collect();
        let before = rms(&s);
        normalize_loudness(&mut s);
        assert!(rms(&s) > before * 1.4);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn loud_clip_is_attenuated() {
        let mut s: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        normalize_loudness(&mut s);
        assert!((rms(&s) - TARGET_RMS).abs() < 0.02);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn silence_is_unchanged() {
        let mut s = vec![0.0f32; 1_000];
        let g = normalize_loudness(&mut s);
        assert_eq!(g, 1.0);
        assert!(s.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn peak_ceiling_wins_over_rms_target() {
        // Sparse loud transients: RMS gain would breach MAX_PEAK, ceiling must clamp.
        let mut s = vec![0.0f32; 10_000];
        for i in (0..10_000).step_by(1000) {
            s[i] = 0.9;
        }
        normalize_loudness(&mut s);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn near_silence_is_not_blasted() {
        let mut s = vec![1e-6f32; 2_000];
        let g = normalize_loudness(&mut s);
        assert_eq!(g, 1.0);
    }
}
