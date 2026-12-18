//! P0 spike (plan the v4 rust plan (completed, removed; see NOTES.md and git history)): prove that `ort`
//! loads the Kokoro graph and speaks.
//!
//! Loads `~/.cache/le-souffleur/kokoro-v1.0.onnx`, reads the `af_heart` voice
//! from `voices-v1.0.bin` (a numpy .npz zip), hand-tokenizes a fixed phoneme
//! string through `server/assets/kokoro_vocab.json`, runs ONE inference, and
//! writes `/tmp/spike-kokoro.wav` (PCM 16-bit mono 24 kHz) with `hound`.
//!
//! Input contract (plan fact sheet, confirmed against kokoro-onnx 0.6.1):
//!   tokens int64  [1, seq]  where seq = [0] + token_ids + [0]
//!   style  float32 [1, 256] row `min(token_count, rows) - 1` of the voice table
//!   speed  float32 [1]
//! Output: audio float32 [len], sample rate 24000.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

const PHONEMES: &str = "ðə ˈkwɪk ˈbɹaʊn fɑks ˈʤʌmps ˈoʊvə ðə ˈleɪzi dɒɡ";

fn cache_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").expect("HOME is not set")).join(".cache/le-souffleur")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cache = cache_dir();
    let onnx_path = cache.join("kokoro-v1.0.onnx");
    let voices_path = cache.join("voices-v1.0.bin");

    for path in [&onnx_path, &voices_path] {
        if !path.exists() {
            eprintln!(
                "missing model file: {}\ndownload from https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/",
                path.display()
            );
            std::process::exit(1);
        }
    }

    // --- ONNX Runtime session -------------------------------------------------
    let env = ort::init().build()?;
    let t0 = Instant::now();
    let mut session = ort::session::Session::builder(&env)?.commit_from_file(&onnx_path)?;
    eprintln!("session loaded in {:.2?}", t0.elapsed());

    // --- voice table from the npz ------------------------------------------------
    let mut archive = npyz::npz::NpzArchive::open(&voices_path)?;
    let npy = archive
        .by_name("af_heart")?
        .ok_or("voice 'af_heart' not found in voices npz")?;
    let reader = npy;
    let shape: Vec<u64> = reader.shape().to_vec();
    let rows = shape[0] as usize;
    let style_table: Vec<f32> = reader.into_vec()?;
    let style_dim = style_table.len() / rows;
    assert_eq!(style_table.len(), rows * style_dim);
    eprintln!("voice table 'af_heart': {} rows x {} dims", rows, style_dim);

    // --- hand tokenization ------------------------------------------------------------
    let vocab_text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/kokoro_vocab.json"))?;
    let vocab: HashMap<String, i64> = serde_json::from_str(&vocab_text)?;
    let token_ids: Vec<i64> = PHONEMES
        .chars()
        .filter_map(|c| vocab.get(&c.to_string()).copied())
        .collect();
    eprintln!("phonemes {:?} -> {} token ids", PHONEMES, token_ids.len());

    // graph token sequence: [0] + ids + [0]
    let tokens: Vec<i64> = std::iter::once(0i64)
        .chain(token_ids.iter().copied())
        .chain(std::iter::once(0i64))
        .collect();

    // style row: one style vector per phoneme count, n phonemes use row n - 1
    let row = token_ids.len().min(rows).saturating_sub(1);
    let style_row: Vec<f32> = style_table[row * style_dim..(row + 1) * style_dim].to_vec();

    // --- inputs ----------------------------------------------------------------------------
    let tokens_arr = ndarray::Array2::<i64>::from_shape_vec((1, tokens.len()), tokens)?;
    let style_arr = ndarray::Array2::<f32>::from_shape_vec((1, style_dim), style_row)?;
    let speed_arr = ndarray::Array1::<f32>::from_vec(vec![1.0f32]);

    let t1 = Instant::now();
    let outputs = session.run(ort::inputs![
        "tokens" => ort::value::Tensor::from_array(tokens_arr)?,
        "style" => ort::value::Tensor::from_array(style_arr)?,
        "speed" => ort::value::Tensor::from_array(speed_arr)?,
    ])?;
    let infer = t1.elapsed();

    let audio_view = outputs["audio"].try_extract_array::<f32>()?;
    let samples: Vec<f32> = audio_view.iter().copied().collect();
    eprintln!("inference: {:.2?} -> {} samples ({:.2}s @ 24 kHz)", infer, samples.len(), samples.len() as f64 / 24000.0);

    // --- WAV out ----------------------------------------------------------------------------
    let out_path = "/tmp/spike-kokoro.wav";
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 24000,
        sample_format: hound::SampleFormat::Int,
        bits_per_sample: 16,
    };
    let mut writer = hound::WavWriter::create(out_path, spec)?;

    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    let mut clipped = 0usize;
    for s in &samples {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
        sum_sq += (*s as f64) * (*s as f64);
        let c = s.clamp(-1.0, 1.0);
        if c != *s {
            clipped += 1;
        }
        writer.write_sample((c * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;

    let rms = (sum_sq / samples.len() as f64).sqrt();
    println!("wrote {} ({} bytes)", out_path, std::fs::metadata(out_path)?.len());
    println!("peak amplitude: {:.4}", peak);
    println!("rms: {:.4}", rms);
    println!("clipped samples: {}", clipped);

    Ok(())
}