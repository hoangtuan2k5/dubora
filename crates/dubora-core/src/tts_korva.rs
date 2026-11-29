use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use ndarray::Array3;
use sha2::{Digest, Sha256};
use supertonic_core::{Style, SynthesisParams, TtsEngine, UnicodeProcessor, write_wav_file};
use tokio::sync::mpsc;

use crate::config::KorvaConfig;
use crate::ffmpeg::FfmpegPaths;
use crate::progress::{ProgressEvent, ProgressReporter, Stage};
use crate::srt::{SrtSegment, parse_srt};
use crate::tts_azure::prepare_tts_text;
use crate::tts_cache::{is_fresh_audio_file, tts_cache_key, write_tts_cache_key};
use crate::tts_korva_backend::OrtEngine;

pub(crate) const REVISION: &str = "e5c8c218e93c1d8daa53bfe0e62b8fbc5a5e991d";
const MODEL_FILES: &[(&str, &str)] = &[
    (
        "onnx/duration_predictor.onnx",
        "c59dd540d003e781f55efc3f39807ad9939164a34dbc74eb05f39ab41b4632d7",
    ),
    (
        "onnx/text_encoder.onnx",
        "4522eea5c39f68c101f27fc14758cc65311a4abfc64500ddf32e6d582de5daab",
    ),
    (
        "onnx/vector_estimator.onnx",
        "f7a5abb7feca5e657977781953cd30997869eb54363bdcc729e848b4c7ca2702",
    ),
    (
        "onnx/vocoder.onnx",
        "7d305c4cc06e9cd2ac47834d90e9b97b69df316cbda75682dd0f4c17d289324f",
    ),
    (
        "onnx/tts.json",
        "d9b6bd2844a45ecccfd521b2defeaf74d45ea23e8cc099b980c1e0198c7f2365",
    ),
    (
        "onnx/unicode_indexer.json",
        "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f",
    ),
];
pub const VOICES: &[(&str, &str)] = &[
    (
        "hoang_nam",
        "e18fbef2e3b85ca3a883c019031dcb135f3d52f75a75678d95d677b05e61c77a",
    ),
    (
        "khanh_vy",
        "8fae3454ffb773fc0cbcdbe75625c4f2779b9a657d485416835287a95b673e8e",
    ),
    (
        "ngoc_huyen",
        "9acca9036984db64c5dc72d79e5ec685354bd6f9676827c9e5839c72e2c1adeb",
    ),
    (
        "bao_kim",
        "89cd8c7d9c834118b523d04ba8d556e7664fc9c3fc7fd5247194355d2561234b",
    ),
    (
        "quang_huy",
        "f58c5ad23292b04f5d3dc4588babcd45d5e4e095e5f02fc10891764618c3f163",
    ),
    (
        "huu_dat",
        "508256f14e4bd71971ba2dcde1f0c828b12ad50b1852f43f6f758728a643c112",
    ),
    (
        "phuong_linh",
        "a79ea59ad370023e34f24da9e4feafb748262e0800d070f8d84f7776beef7dbb",
    ),
    (
        "gia_bao",
        "c6e04d3219695fd0f76ad7602c572c0a10d2d4750237e46ec68b57befc3d1e74",
    ),
    (
        "quynh_nhu",
        "3f41b6c46dd0f480989fce0a1060143310ebbc0c19e56e1dc2ccbafbf8ff973e",
    ),
    (
        "thanh_phong",
        "a41e410887d029480f36c154a11e0df951f621e0d6bc7efaffe923aecc105ec9",
    ),
];

fn cache_key(config: &KorvaConfig, text: &str) -> String {
    tts_cache_key(
        "korvatts",
        &config.voice,
        &format!("{REVISION}:{}", config.steps),
        text,
    )
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

async fn ensure_model(
    root: &Path,
    config: &KorvaConfig,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<PathBuf> {
    let model = root
        .join("work/.models")
        .join(format!("korvatts-{REVISION}"));
    let voice_hash = VOICES
        .iter()
        .find(|(name, _)| *name == config.voice)
        .context("Unknown KorvaTTS voice")?
        .1;
    let voice_file = format!("voice_styles/{}.json", config.voice);
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(900))
        .build()?;
    for (name, expected) in MODEL_FILES
        .iter()
        .copied()
        .chain(std::iter::once((voice_file.as_str(), voice_hash)))
    {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        let path = model.join(name);
        if sha256_file(&path).is_ok_and(|hash| hash == expected) {
            continue;
        }
        progress.event(ProgressEvent::new(
            Stage::Tts,
            video,
            format!("Downloading KorvaTTS model: {name}"),
        ));
        fs::create_dir_all(path.parent().context("Model path has no parent")?)?;
        let temporary = path.with_extension("download");
        let url = format!("https://huggingface.co/dogenthq/KorvaTTS/resolve/{REVISION}/{name}");
        let download = async {
            let request = client.get(url).send();
            tokio::pin!(request);
            let response = loop {
                tokio::select! {
                    response = &mut request => break response?.error_for_status()?,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                        if progress.is_cancelled() { bail!("Dub job cancelled"); }
                    }
                }
            };
            let mut stream = response.bytes_stream();
            let mut file = File::create(&temporary)?;
            let mut hash = Sha256::new();
            let mut downloaded = 0_u64;
            let mut next_update = 8 * 1024 * 1024;
            loop {
                if progress.is_cancelled() { bail!("Dub job cancelled"); }
                tokio::select! {
                    chunk = stream.next() => {
                        let Some(chunk) = chunk else { break };
                        let chunk = chunk?;
                        downloaded += chunk.len() as u64;
                        if downloaded > 300 * 1024 * 1024 {
                            bail!("KorvaTTS model file exceeds the expected size: {name}");
                        }
                        hash.update(&chunk);
                        file.write_all(&chunk)?;
                        if downloaded >= next_update {
                            progress.event(ProgressEvent::new(Stage::Tts, video, format!("Downloading KorvaTTS model: {name} ({} MiB)", downloaded / 1024 / 1024)));
                            next_update += 8 * 1024 * 1024;
                        }
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {}
                }
            }
            drop(file);
            if format!("{:x}", hash.finalize()) != expected {
                bail!("KorvaTTS model checksum mismatch for {name}");
            }
            Ok::<_, anyhow::Error>(())
        }.await;
        if let Err(error) = download {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        if path.exists() {
            fs::remove_file(&path)?;
        }
        fs::rename(&temporary, &path)?;
    }
    Ok(model)
}

fn load_style(path: &Path) -> Result<Style> {
    let value: serde_json::Value = serde_json::from_reader(File::open(path)?)?;
    let array = |key: &str| -> Result<Array3<f32>> {
        let component = &value[key];
        let dims: Vec<usize> = serde_json::from_value(component["dims"].clone())?;
        if dims.len() != 3 || dims[0] != 1 {
            bail!("Invalid KorvaTTS voice dimensions");
        }
        let data: Vec<Vec<Vec<f32>>> = serde_json::from_value(component["data"].clone())?;
        let flat = data.into_iter().flatten().flatten().collect();
        Ok(Array3::from_shape_vec((dims[0], dims[1], dims[2]), flat)?)
    };
    Ok(Style {
        ttl: array("style_ttl")?,
        dp: array("style_dp")?,
    })
}

// Adapted from KorvaTTS audio_post.py (Apache-2.0).
fn clean_tail(audio: &mut Vec<f32>, sample_rate: u32) {
    let rate = sample_rate as usize;
    let frame = rate / 50;
    if frame == 0 {
        return;
    }
    let search_start = audio.len().saturating_sub(rate * 3 / 5);
    let mut run = 0;
    let mut gap_start = 0;
    let mut best = None;
    for start in (search_start..audio.len().saturating_sub(frame)).step_by(frame) {
        let rms = (audio[start..start + frame]
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>()
            / frame as f32)
            .sqrt();
        if rms < 0.01 {
            if run == 0 {
                gap_start = start;
            }
            run += frame;
        } else {
            if run >= rate / 20 {
                best = Some(gap_start);
            }
            run = 0;
        }
    }
    if run >= rate / 20 {
        best = Some(gap_start);
    }
    if let Some(start) = best {
        let after = &audio[(start + rate / 20).min(audio.len())..];
        let peak = after
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0_f32, f32::max);
        if peak < 0.05 || (after.len() <= rate * 35 / 100 && peak >= 0.4) {
            audio.truncate((start + rate / 20).min(audio.len()));
        }
    }
    let fade = audio.len().min(rate * 3 / 100);
    if fade > 1 {
        let start = audio.len() - fade;
        for (index, sample) in audio[start..].iter_mut().enumerate() {
            *sample *= 1.0 - index as f32 / (fade - 1) as f32;
        }
    }
}

fn synthesize_segment(
    engine: &TtsEngine,
    style: &Style,
    config: &KorvaConfig,
    ffmpeg: &FfmpegPaths,
    output_dir: &Path,
    segment: &SrtSegment,
    runtime: &tokio::runtime::Handle,
) -> Result<()> {
    let text = prepare_tts_text(&segment.text);
    if text.trim().is_empty() {
        bail!("Empty text in segment {}", segment.index);
    }
    let audio = runtime.block_on(engine.synthesize(
        &text,
        "vi",
        style,
        &SynthesisParams {
            total_step: config.steps,
            ..SynthesisParams::default()
        },
    ))?;
    let output = output_dir.join(format!("seg_{}.mp3", segment.index));
    let wav = output_dir.join(format!("seg_{}.pending.wav", segment.index));
    let encoded = output_dir.join(format!("seg_{}.pending.mp3", segment.index));
    let mut samples = audio.audio;
    clean_tail(&mut samples, audio.sample_rate);
    write_wav_file(&wav, &samples, audio.sample_rate)?;
    let mut command = ffmpeg.ffmpeg_command();
    command
        .args(["-y", "-i"])
        .arg(&wav)
        .args(["-vn", "-codec:a", "libmp3lame", "-q:a", "2"])
        .arg(&encoded);
    let result = ffmpeg.checked(&mut command, "encode KorvaTTS audio");
    let _ = fs::remove_file(&wav);
    if let Err(error) = result {
        let _ = fs::remove_file(&encoded);
        return Err(error);
    }
    if !ffmpeg.is_valid_audio(&encoded) {
        let _ = fs::remove_file(&encoded);
        bail!(
            "KorvaTTS generated invalid audio for segment {}",
            segment.index
        );
    }
    if output.exists() {
        fs::remove_file(&output)?;
    }
    fs::rename(&encoded, &output)?;
    write_tts_cache_key(&output, &cache_key(config, &text))?;
    Ok(())
}

pub async fn generate_all_tts(
    config: &KorvaConfig,
    root: &Path,
    ffmpeg: &FfmpegPaths,
    input_srt: &Path,
    output_dir: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<()> {
    config.validate()?;
    let segments = parse_srt(input_srt)?;
    if segments.is_empty() {
        bail!("No Vietnamese subtitle segments were found");
    }
    fs::create_dir_all(output_dir)?;
    let mut missing = Vec::new();
    for segment in segments {
        let output = output_dir.join(format!("seg_{}.mp3", segment.index));
        if is_fresh_audio_file(
            ffmpeg,
            &output,
            &cache_key(config, &prepare_tts_text(&segment.text)),
        ) {
            progress.live_segment_ready(segment.index)?;
        } else {
            missing.push(segment);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let model = ensure_model(root, config, video, progress).await?;
    let runtime_path = config
        .runtime_path
        .clone()
        .or_else(|| std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from))
        .unwrap_or_else(|| {
            PathBuf::from(if cfg!(target_os = "windows") {
                "onnxruntime.dll"
            } else {
                "libonnxruntime.so"
            })
        });
    std::panic::catch_unwind(|| ort::init_from(runtime_path.to_string_lossy()).commit())
        .map_err(|_| {
            anyhow::anyhow!(
                "Could not load ONNX Runtime from {}",
                runtime_path.display()
            )
        })?
        .with_context(|| {
            format!(
                "Could not initialize ONNX Runtime from {}",
                runtime_path.display()
            )
        })?;
    let total = missing.len();
    let worker_count = config.workers.min(total);
    let threads =
        (std::thread::available_parallelism().map_or(1, |n| n.get()) / worker_count).max(1);
    let missing = Arc::new(missing);
    let next = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut workers = Vec::new();
    for _ in 0..worker_count {
        let model = model.clone();
        let missing = Arc::clone(&missing);
        let next = Arc::clone(&next);
        let stop = Arc::clone(&stop);
        let sender = sender.clone();
        let config = config.clone();
        let ffmpeg = ffmpeg.clone();
        let output_dir = output_dir.to_owned();
        let runtime = tokio::runtime::Handle::current();
        workers.push(tokio::task::spawn_blocking(move || -> Result<()> {
            let result = (|| -> Result<()> {
                let onnx = model.join("onnx");
                let engine = TtsEngine::new(
                    Arc::new(OrtEngine::load(&onnx, threads)?),
                    UnicodeProcessor::new(onnx.join("unicode_indexer.json"))?,
                );
                let style = load_style(&model.join(format!("voice_styles/{}.json", config.voice)))?;
                while !stop.load(Ordering::Acquire) {
                    let position = next.fetch_add(1, Ordering::Relaxed);
                    let Some(segment) = missing.get(position) else {
                        break;
                    };
                    synthesize_segment(
                        &engine,
                        &style,
                        &config,
                        &ffmpeg,
                        &output_dir,
                        segment,
                        &runtime,
                    )?;
                    let _ = sender.send(segment.index);
                }
                Ok(())
            })();
            if result.is_err() {
                stop.store(true, Ordering::Release);
            }
            result
        }));
    }
    drop(sender);
    let mut completed = 0;
    let mut first_error = None;
    loop {
        tokio::select! {
            result = receiver.recv() => match result {
                Some(index) => {
                    completed += 1;
                    if progress.is_cancelled() {
                        stop.store(true, Ordering::Release);
                    } else if first_error.is_none() {
                        if let Err(error) = progress.live_segment_ready(index) {
                            stop.store(true, Ordering::Release);
                            first_error = Some(error);
                        }
                    }
                    progress.event(ProgressEvent::new(Stage::Tts, video, format!("Generated {completed}/{total} with KorvaTTS: segment {index}")).progress(completed, total));
                }
                None => break,
            },
            _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                if progress.is_cancelled() { stop.store(true, Ordering::Release); }
            }
        }
    }
    for worker in workers {
        if let Err(error) = worker
            .await
            .context("KorvaTTS worker task failed")
            .and_then(|result| result)
        {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    if progress.is_cancelled() {
        bail!("Dub job cancelled");
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_settings_and_cache_identity() {
        let mut config = KorvaConfig {
            voice: "hoang_nam".into(),
            workers: 2,
            steps: 16,
            runtime_path: None,
        };
        assert!(config.validate().is_ok());
        let key = cache_key(&config, "Xin chào");
        config.workers = 4;
        assert_eq!(key, cache_key(&config, "Xin chào"));
        config.steps = 32;
        assert_ne!(key, cache_key(&config, "Xin chào"));
        config.steps = 15;
        assert!(config.validate().is_err());
        config.steps = 33;
        assert!(config.validate().is_err());
        config.steps = 16;
        config.workers = 0;
        assert!(config.validate().is_err());
        config.workers = 9;
        assert!(config.validate().is_err());
        config.workers = 1;
        config.voice = "../voice".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn removes_detached_burst_but_keeps_speech_after_a_pause() {
        let mut burst = vec![0.2; 400];
        burst.extend(vec![0.0; 100]);
        burst.extend(vec![0.8; 100]);
        clean_tail(&mut burst, 1_000);
        assert!(burst.len() < 600);
        assert_eq!(burst.last(), Some(&0.0));
        let mut speech = vec![0.2; 400];
        speech.extend(vec![0.0; 100]);
        speech.extend(vec![0.2; 100]);
        clean_tail(&mut speech, 1_000);
        assert_eq!(speech.len(), 600);
    }
}
