use std::sync::Mutex;

use anyhow::Result;
use dubora_core::srt::parse_srt;
use dubora_core::translate_gemini::translate_srt_with_progress;
use dubora_core::{GeminiConfig, ProgressEvent, Stage};

#[cfg(unix)]
mod support;

async fn check_live_model(model: &str) -> Result<()> {
    let root = tempfile::tempdir()?;
    let input = root.path().join("input.srt");
    let output = root.path().join("output.srt");
    std::fs::write(
        &input,
        concat!(
            "1\n00:00:00,000 --> 00:00:04,000\nDocker packages applications into containers.\n\n",
            "2\n00:00:05,000 --> 00:00:09,000\nThis video explains how Docker works.\n"
        ),
    )?;
    let config = GeminiConfig::openai_compatible(
        &std::env::var("DUBORA_TEST_AI_BASE")?,
        model,
        &std::env::var("DUBORA_TEST_AI_KEY")?,
    )?;
    let events = Mutex::new(Vec::<ProgressEvent>::new());
    let reporter = |event| events.lock().unwrap().push(event);
    translate_srt_with_progress(&config, &input, &output, "sample.mp4", &reporter).await?;
    let source = parse_srt(&input)?;
    let translated = parse_srt(&output)?;
    assert_eq!(translated.len(), source.len());
    for (source, translated) in source.iter().zip(&translated) {
        assert_eq!(
            (translated.index, &translated.start, &translated.end),
            (source.index, &source.start, &source.end)
        );
        assert!(!translated.text.trim().is_empty());
        assert_ne!(translated.text, source.text);
    }
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.stage == Stage::Translate
                && event.current == Some(2)
                && event.total == Some(2))
    );
    println!(
        "{model}: dịch {} đoạn, bảo toàn thời gian và có tiến độ",
        translated.len()
    );
    for segment in translated {
        println!("{}: {}", segment.index, segment.text);
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires a configured OpenAI-compatible endpoint and API key"]
async fn live_riva_translation() -> Result<()> {
    check_live_model("nim/nvidia/riva-translate-4b-instruct-v2").await
}

#[tokio::test]
#[ignore = "requires a configured OpenAI-compatible endpoint, API key, and Gemini model"]
async fn live_gemini_translation() -> Result<()> {
    check_live_model(&std::env::var("DUBORA_TEST_GEMINI_MODEL")?).await
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a live router, VieNeu Nano assets, SEA-G2P, ONNX Runtime and FFmpeg"]
async fn live_riva_and_vieneu_build_video() -> Result<()> {
    use std::path::Path;
    use std::process::Command;

    use dubora_core::ffmpeg::FfmpegPaths;
    use dubora_core::{DubConfig, DubOptions, Provider, create_dubs, ensure_project_layout};

    let root = tempfile::tempdir()?;
    ensure_project_layout(root.path())?;
    support::seed_vieneu(root.path(), &[])?;
    let video = root.path().join("assets/video/docker.mp4");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=navy:s=160x90:r=10:d=14",
                "-c:v",
                "mpeg4"
            ])
            .arg(&video)
            .status()?
            .success()
    );
    std::fs::write(
        root.path().join("assets/srt/docker.srt"),
        concat!(
            "1\n00:00:00,000 --> 00:00:05,000\nDocker packages applications into containers.\n\n",
            "2\n00:00:08,000 --> 00:00:13,000\nThis video explains how Docker works.\n"
        ),
    )?;
    let config = DubConfig {
        root: root.path().to_owned(),
        provider: Provider::Vieneu,
        azure: None,
        vieneu: Some(support::config()?),
        vieneu_turbo: None,
        gemini: Some(GeminiConfig::openai_compatible(
            &std::env::var("DUBORA_TEST_AI_BASE")?,
            "nim/nvidia/riva-translate-4b-instruct-v2",
            &std::env::var("DUBORA_TEST_AI_KEY")?,
        )?),
        ffmpeg: FfmpegPaths::resolve(None),
    };
    let events = Mutex::new(Vec::<ProgressEvent>::new());
    let reporter = |event| events.lock().unwrap().push(event);
    let output = create_dubs(
        &config,
        Some(Path::new("docker.mp4")),
        DubOptions {
            translate: true,
            ..Default::default()
        },
        &reporter,
    )
    .await?;
    assert_eq!(output.len(), 1);
    let subtitles = parse_srt(&output[0].with_extension("srt"))?;
    assert_eq!(subtitles.len(), 2);
    assert!(
        subtitles
            .iter()
            .all(|segment| !segment.text.trim().is_empty())
    );
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.stage == Stage::Translate
                && event.current == Some(2)
                && event.total == Some(2))
    );
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream_tags=language",
            "-of",
            "default=nw=1",
        ])
        .arg(&output[0])
        .output()?;
    assert!(probe.status.success());
    assert!(String::from_utf8_lossy(&probe.stdout).contains("TAG:language=vie"));
    Ok(())
}
