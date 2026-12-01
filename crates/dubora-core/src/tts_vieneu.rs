use anyhow::{Result, bail};

/// Presets supplied by VieNeu-TTS v3 Nano, with recommended voices first.
pub const VOICES: &[&str] = &[
    "Hữu Quân",
    "Minh Quân",
    "Mỹ Duyên",
    "Xuân Tiên",
    "Trúc Ly",
    "Adam",
    "Ái Hân",
    "Đức Trí",
    "Mai Anh",
    "Anh Khôi",
    "Mạnh Dũng",
];

pub const RECOMMENDED_VOICES: &[&str] =
    &["Hữu Quân", "Minh Quân", "Mỹ Duyên", "Xuân Tiên", "Trúc Ly"];

pub fn validate_voice_and_steps(voice: &str, steps: usize) -> Result<()> {
    if !VOICES.contains(&voice) {
        bail!("Unknown VieNeu voice");
    }
    if !(8..=32).contains(&steps) {
        bail!("VieNeu steps must be between 8 and 32");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn presets_and_step_limits() {
        assert_eq!(VOICES.len(), 11);
        assert_eq!(VOICES.iter().collect::<HashSet<_>>().len(), 11);
        assert_eq!(
            RECOMMENDED_VOICES,
            &["Hữu Quân", "Minh Quân", "Mỹ Duyên", "Xuân Tiên", "Trúc Ly"]
        );
        for voice in VOICES {
            assert!(validate_voice_and_steps(voice, 8).is_ok());
            assert!(validate_voice_and_steps(voice, 32).is_ok());
        }
        assert!(validate_voice_and_steps("Hữu Quân", 7).is_err());
        assert!(validate_voice_and_steps("Hữu Quân", 33).is_err());
        assert!(validate_voice_and_steps("Unknown", 16).is_err());
    }

    #[test]
    fn chunks_keep_all_words_and_limit_length() {
        let text = "Một hai ba bốn năm sáu bảy tám chín mười mười một mười hai mười ba mười bốn.";
        let chunks = split_text(text);
        assert_eq!(chunks.join(" "), text);
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.split_whitespace().count() <= 12)
        );
    }

    #[test]
    fn chunks_keep_english_phonemes_together() {
        for phrase in ["<en>a p i</en>", "<EN>a p i</EN>", "<en>a</en><en>p i</en>"] {
            let text = format!(
                "trong phần tiếp theo chúng ta sẽ học cách gọi thử {phrase} để lấy dữ liệu."
            );
            let chunks = split_text(&text);
            assert_eq!(chunks.join(" "), text);
            assert!(
                chunks.iter().any(|chunk| chunk.contains(phrase)),
                "{chunks:?}"
            );
        }
    }

    #[test]
    fn synthesis_change_invalidates_old_audio() {
        let config = VieNeuConfig {
            voice: "Hữu Quân".into(),
            steps: 16,
            runtime_path: PathBuf::new(),
            g2p_path: PathBuf::new(),
        };
        let old_key = tts_cache_key(
            "vieneu-nano",
            &config.voice,
            &format!("{REVISION}:v1:{}", config.steps),
            "Xin chào",
        );
        assert_ne!(key(&config, "Xin chào"), old_key);
    }

    #[test]
    fn concurrent_downloads_do_not_remove_a_verified_asset() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let target = directory.path().join("asset");
        let mut first = tempfile::NamedTempFile::new_in(directory.path())?;
        let mut second = tempfile::NamedTempFile::new_in(directory.path())?;
        assert_ne!(first.path(), second.path());
        first.write_all(b"model")?;
        second.write_all(b"model")?;
        let expected = format!("{:x}", Sha256::digest(b"model"));
        install_verified(first, &target, &expected)?;
        install_verified(second, &target, &expected)?;
        assert_eq!(fs::read(target)?, b"model");
        Ok(())
    }
}

use crate::{
    ffmpeg::FfmpegPaths,
    progress::{ProgressEvent, ProgressReporter, Stage},
    srt::parse_srt,
    tts_cache::{is_fresh_audio_file, tts_cache_key, write_tts_cache_key},
    tts_vieneu_backend::{NanoEngine, Phonemizer},
};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

pub const REVISION: &str = "aba295eb96a6fa6003ebe417cc1f2802a7adc1dc";
pub const SYNTHESIS_VERSION: &str = "v2";
const MODEL_BASE: &str = "https://huggingface.co/pnnbao-ump/VieNeu-TTS-v3-Nano/resolve/aba295eb96a6fa6003ebe417cc1f2802a7adc1dc/";
const ASSETS: &[(&str, &str, &str)] = &[
    (
        "text_encoder.onnx",
        "",
        "204f02cccae1f16ccb2d3840f05721a37fe250b82cbd456337a0ccb49615e4bf",
    ),
    (
        "duration_predictor.onnx",
        "",
        "20fd7fa60006d0a48ee82e0451b3f920d2052588c083c756cce669f3947c0a68",
    ),
    (
        "vector_estimator.onnx",
        "",
        "c6c1d4398ca35d3ad1bd3f0459413d1b975d09e7f2f3a2b4493a7b92bbf6ce93",
    ),
    (
        "codec_decoder.onnx",
        "",
        "b0ab15e7828a39d53679e25b1ba4ba415a61311307202a6323130b9e1cc3029d",
    ),
    (
        "config.json",
        "",
        "3762f1716fd8d7a1451ddf2e051c03b0a341e8adda4f1dbd0db0ae9777514e56",
    ),
    (
        "constants.npz",
        "",
        "7c011938effe41687a9af85107a31a040dfcf0fb3d0f048ec10f4fb65c1a8829",
    ),
    (
        "voices.json",
        "https://raw.githubusercontent.com/pnnbao97/VieNeu-TTS/2e3532fd65c00fc1862cf8ba89f309899453b4f7/src/vieneu/assets/voices_v3_nano.json",
        "2ca4cbf475409e61fda662fbd3fb3a3ac3e980bbc3925fedb4d1199c4ccac3e7",
    ),
    (
        "sea_g2p.bin",
        "https://github.com/pnnbao97/sea-g2p/releases/download/v0.11.0/sea_g2p.bin",
        "4346e690d0711ebc5231e7a42c5c88aaf6e40377e894b4617c018fd81c6f4096",
    ),
];

#[derive(Clone, Debug)]
pub struct VieNeuConfig {
    pub voice: String,
    pub steps: usize,
    pub runtime_path: PathBuf,
    pub g2p_path: PathBuf,
}
impl VieNeuConfig {
    pub fn validate(&self) -> Result<()> {
        validate_voice_and_steps(&self.voice, self.steps)
    }
}

fn file_hash(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn install_verified(temporary: tempfile::NamedTempFile, path: &Path, expected: &str) -> Result<()> {
    if file_hash(path).is_ok_and(|hash| hash == expected) {
        return Ok(());
    }
    match temporary.persist(path) {
        Ok(_) => Ok(()),
        Err(error) if file_hash(path).is_ok_and(|hash| hash == expected) => {
            drop(error);
            Ok(())
        }
        Err(error) => Err(error.error.into()),
    }
}
async fn ensure_assets(
    root: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<PathBuf> {
    static DOWNLOAD_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _guard = DOWNLOAD_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let dir = root
        .join("work/.models")
        .join(format!("vieneu-nano-{REVISION}"));
    fs::create_dir_all(&dir)?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .build()?;
    for &(name, url, expected) in ASSETS {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        let path = dir.join(name);
        if file_hash(&path).is_ok_and(|hash| hash == expected) {
            continue;
        }
        progress.event(ProgressEvent::new(
            Stage::Tts,
            video,
            format!("Downloading VieNeu Nano: {name}"),
        ));
        let mut temporary = tempfile::NamedTempFile::new_in(&dir)?;
        let url = if url.is_empty() {
            format!("{MODEL_BASE}{name}")
        } else {
            url.to_owned()
        };
        let result = async {
            let request = client.get(url).send();
            tokio::pin!(request);
            let response = loop {
                tokio::select! {
                    response = &mut request => break response?.error_for_status()?,
                    _ = tokio::time::sleep(Duration::from_millis(200)) => {
                        if progress.is_cancelled() { bail!("Dub job cancelled"); }
                    }
                }
            };
            let mut stream = response.bytes_stream();
            let mut hash = Sha256::new();
            let mut size = 0usize;
            loop {
                if progress.is_cancelled() {
                    bail!("Dub job cancelled");
                }
                let chunk = tokio::select! {
                    chunk = stream.next() => match chunk { Some(chunk) => chunk?, None => break },
                    _ = tokio::time::sleep(Duration::from_millis(200)) => continue,
                };
                size += chunk.len();
                if size > 300 * 1024 * 1024 {
                    bail!("VieNeu model file too large");
                }
                hash.update(&chunk);
                temporary.write_all(&chunk)?;
            }
            temporary.flush()?;
            if format!("{:x}", hash.finalize()) != expected {
                bail!("VieNeu asset checksum mismatch: {name}");
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        result?;
        install_verified(temporary, &path, expected)?;
    }
    Ok(dir)
}
fn split_text(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut chunk = Vec::new();
    let mut in_english = false;
    for word in text.split_whitespace() {
        for tag in word
            .split('<')
            .skip(1)
            .filter_map(|part| part.split_once('>').map(|(tag, _)| tag))
        {
            if tag.eq_ignore_ascii_case("en") {
                in_english = true;
            } else if tag.eq_ignore_ascii_case("/en") {
                in_english = false;
            }
        }
        chunk.push(word);
        if !in_english
            && (chunk.len() >= 12 || (chunk.len() >= 5 && word.ends_with(['.', '?', '!'])))
        {
            result.push(chunk.join(" "));
            chunk.clear();
        }
    }
    if !chunk.is_empty() {
        result.push(chunk.join(" "));
    }
    result
}
fn synthesize(
    engine: &mut NanoEngine,
    phonemizer: &Phonemizer,
    config: &VieNeuConfig,
    text: &str,
) -> Result<Vec<f32>> {
    let normalized = phonemizer.normalize(text)?;
    let chunks = split_text(&normalized);
    if chunks.is_empty() {
        bail!("Empty VieNeu text");
    }
    let mut audio = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        if i > 0 {
            audio.extend(std::iter::repeat_n(0.0, 3600));
        }
        let phones = phonemizer.phonemize(chunk)?;
        audio.extend(engine.synthesize(&phones, &config.voice, config.steps)?);
    }
    Ok(audio)
}
fn key(config: &VieNeuConfig, text: &str) -> String {
    tts_cache_key(
        "vieneu-nano",
        &config.voice,
        &format!("{REVISION}:{SYNTHESIS_VERSION}:{}", config.steps),
        text,
    )
}

pub async fn generate_all_tts(
    config: &VieNeuConfig,
    root: &Path,
    ffmpeg: &FfmpegPaths,
    srt: &Path,
    output: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<()> {
    config.validate()?;
    let segments = parse_srt(srt)?;
    if segments.is_empty() {
        bail!("No Vietnamese subtitle segments were found");
    }
    fs::create_dir_all(output)?;
    let mut missing = Vec::new();
    for segment in segments {
        let path = output.join(format!("seg_{}.mp3", segment.index));
        if is_fresh_audio_file(ffmpeg, &path, &key(config, &segment.text)) {
            progress.live_segment_ready(segment.index)?;
        } else {
            missing.push(segment);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let dir = ensure_assets(root, video, progress).await?;
    std::panic::catch_unwind(|| ort::init_from(config.runtime_path.to_string_lossy()).commit())
        .map_err(|_| anyhow::anyhow!("Could not load ONNX Runtime"))??;
    let mut engine = NanoEngine::load(
        &dir,
        &dir.join("voices.json"),
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(4),
    )?;
    let phonemizer = Phonemizer::load(&config.g2p_path, &dir.join("sea_g2p.bin"))?;
    let total = missing.len();
    for (pos, segment) in missing.iter().enumerate() {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        let samples = synthesize(&mut engine, &phonemizer, config, &segment.text)?;
        let target = output.join(format!("seg_{}.mp3", segment.index));
        let wav = output.join(format!("seg_{}.pending.wav", segment.index));
        let encoded = output.join(format!("seg_{}.pending.mp3", segment.index));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 24000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav, spec)?;
        for sample in &samples {
            writer.write_sample((sample.clamp(-1.0, 1.0) * 32767.0) as i16)?;
        }
        writer.finalize()?;
        let mut command = ffmpeg.ffmpeg_command();
        command
            .args(["-y", "-i"])
            .arg(&wav)
            .args(["-vn", "-codec:a", "libmp3lame", "-q:a", "2"])
            .arg(&encoded);
        let result = ffmpeg.checked(&mut command, "encode VieNeu audio");
        let _ = fs::remove_file(&wav);
        if let Err(e) = result {
            let _ = fs::remove_file(&encoded);
            return Err(e);
        }
        if !ffmpeg.is_valid_audio(&encoded) {
            let _ = fs::remove_file(&encoded);
            bail!("Invalid VieNeu audio");
        }
        if target.exists() {
            fs::remove_file(&target)?;
        }
        fs::rename(&encoded, &target)?;
        write_tts_cache_key(&target, &key(config, &segment.text))?;
        progress.live_segment_ready(segment.index)?;
        progress.event(
            ProgressEvent::new(
                Stage::Tts,
                video,
                format!("Generated {}/{} with VieNeu Nano", pos + 1, total),
            )
            .progress(pos + 1, total),
        );
    }
    Ok(())
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires local VieNeu assets, SEA-G2P, ONNX Runtime and FFmpeg"]
    async fn generates_segment_and_reuses_cache() -> Result<()> {
        let root = std::env::temp_dir().join(format!("dubora-vieneu-smoke-{}", std::process::id()));
        let model = root
            .join("work/.models")
            .join(format!("vieneu-nano-{REVISION}"));
        fs::create_dir_all(&model)?;
        #[cfg(unix)]
        if std::env::var_os("VIENEU_DOWNLOAD_SMOKE").is_none() {
            use std::os::unix::fs::symlink;
            let source = PathBuf::from(std::env::var("VIENEU_MODEL")?);
            for (name, _, _) in ASSETS {
                let path = match *name {
                    "voices.json" => PathBuf::from(std::env::var("VIENEU_VOICES")?),
                    "sea_g2p.bin" => PathBuf::from(std::env::var("VIENEU_DICT")?),
                    _ => source.join(name),
                };
                symlink(path, model.join(name))?;
            }
        }
        #[cfg(not(unix))]
        if std::env::var_os("VIENEU_DOWNLOAD_SMOKE").is_none() {
            bail!("Set VIENEU_DOWNLOAD_SMOKE to download the model for this test");
        }
        let input = root.join("input.srt");
        fs::write(
            &input,
            "1\n00:00:00,000 --> 00:00:10,000\nXin chào các bạn. Chúng ta dùng Spring Boot.\n",
        )?;
        let output = root.join("tts");
        let config = VieNeuConfig {
            voice: "Hữu Quân".into(),
            steps: 8,
            runtime_path: std::env::var("ORT_DYLIB_PATH")?.into(),
            g2p_path: std::env::var("VIENEU_G2P")?.into(),
        };
        let ffmpeg = FfmpegPaths::resolve(None);
        generate_all_tts(
            &config,
            &root,
            &ffmpeg,
            &input,
            &output,
            "smoke",
            &crate::progress::NoopProgress,
        )
        .await?;
        let phonemizer = Phonemizer::load(&config.g2p_path, &model.join("sea_g2p.bin"))?;
        for phrase in ["API", "<EN>a p i</EN>", "<en>a</en><en>p i</en>"] {
            let normalized = phonemizer.normalize(&format!(
                "Trong phần tiếp theo chúng ta sẽ học cách gọi thử {phrase} để lấy dữ liệu."
            ))?;
            let chunks = split_text(&normalized);
            let api_phones = phonemizer.phonemize("<en>a p i</en>")?;
            assert!(
                chunks.iter().any(|chunk| {
                    phonemizer
                        .phonemize(chunk)
                        .is_ok_and(|phones| phones.contains(&api_phones))
                }),
                "{chunks:?}"
            );
        }
        let path = output.join("seg_1.mp3");
        assert!(ffmpeg.is_valid_audio(&path));
        let before = fs::metadata(&path)?.modified()?;
        generate_all_tts(
            &config,
            &root,
            &ffmpeg,
            &input,
            &output,
            "smoke",
            &crate::progress::NoopProgress,
        )
        .await?;
        assert_eq!(before, fs::metadata(&path)?.modified()?);
        crate::ensure_project_layout(&root)?;
        let video = root.join("assets/video/lesson.mp4");
        let status = std::process::Command::new(&ffmpeg.ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=navy:s=320x180:r=10:d=10",
                "-c:v",
                "mpeg4",
            ])
            .arg(&video)
            .status()?;
        assert!(status.success());
        fs::copy(&input, root.join("assets/srt/lesson.srt"))?;
        let dub = crate::DubConfig {
            root: root.clone(),
            provider: crate::Provider::Vieneu,
            azure: None,
            vieneu: Some(config),
            vieneu_turbo: None,
            gemini: None,
            ffmpeg: ffmpeg.clone(),
        };
        let outputs = crate::create_dubs(
            &dub,
            Some(Path::new("lesson.mp4")),
            crate::DubOptions::default(),
            &crate::progress::NoopProgress,
        )
        .await?;
        assert_eq!(outputs.len(), 1);
        assert!(ffmpeg.has_audio_stream(&outputs[0])?);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
