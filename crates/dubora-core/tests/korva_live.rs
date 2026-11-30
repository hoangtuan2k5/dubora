#![cfg(unix)]

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use dubora_core::build_audio::{LiveAudioClip, build_live_clip};
use dubora_core::ffmpeg::FfmpegPaths;
use dubora_core::srt::{SrtSegment, parse_srt, time_to_seconds};
use dubora_core::{
    DubConfig, DubOptions, KorvaConfig, ProgressEvent, ProgressReporter, Provider, Stage,
    create_dubs, ensure_project_layout,
};

const REVISION: &str = "e5c8c218e93c1d8daa53bfe0e62b8fbc5a5e991d";

#[derive(Default)]
struct Preview {
    segments: Vec<SrtSegment>,
    tts_dir: PathBuf,
    ffmpeg: Option<FfmpegPaths>,
    ready: HashSet<usize>,
    clips: Vec<LiveAudioClip>,
    started: Option<Instant>,
    first_clip_after: Option<Duration>,
}

#[derive(Default)]
struct Reporter {
    preview: Mutex<Preview>,
    generation_done: AtomicBool,
    decision: AtomicU8,
    skipped: AtomicBool,
    downloaded_voice: AtomicBool,
    downloaded_model: AtomicBool,
    cancelled: AtomicBool,
    cancel_after_first_clip: bool,
    live: bool,
}

impl ProgressReporter for Reporter {
    fn event(&self, event: ProgressEvent) {
        if event.stage == Stage::Skip {
            self.skipped.store(true, Ordering::Release);
        }
        if event
            .message
            .contains("Downloading KorvaTTS model: voice_styles/hoang_nam.json")
        {
            self.downloaded_voice.store(true, Ordering::Release);
        }
        if event
            .message
            .contains("Downloading KorvaTTS model: onnx/duration_predictor.onnx")
        {
            self.downloaded_model.store(true, Ordering::Release);
        }
    }
    fn live_enabled(&self) -> bool {
        self.live
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn live_begin(
        &self,
        _: &Path,
        subtitle: &Path,
        tts_dir: &Path,
        _: &str,
        ffmpeg: &FfmpegPaths,
    ) -> Result<()> {
        let mut preview = self.preview.lock().unwrap();
        preview.segments = parse_srt(subtitle)?;
        preview.tts_dir = tts_dir.to_owned();
        preview.ffmpeg = Some(ffmpeg.clone());
        preview.started = Some(Instant::now());
        Ok(())
    }
    fn live_segment_ready(&self, index: usize) -> Result<()> {
        if !self.live {
            return Ok(());
        }
        let mut preview = self.preview.lock().unwrap();
        preview.ready.insert(index);
        loop {
            let position = preview.clips.len();
            let Some(segment) = preview
                .segments
                .get(position)
                .filter(|segment| preview.ready.contains(&segment.index))
            else {
                break;
            };
            let clip = build_live_clip(
                preview.ffmpeg.as_ref().unwrap(),
                segment,
                preview.segments.get(position + 1),
                &preview.tts_dir,
                &preview.tts_dir.parent().unwrap().join("live"),
            )?;
            if preview.first_clip_after.is_none() {
                preview.first_clip_after = preview.started.map(|started| started.elapsed());
            }
            preview.clips.push(clip);
            if self.cancel_after_first_clip {
                self.cancelled.store(true, Ordering::Release);
                break;
            }
        }
        Ok(())
    }
    fn live_generation_done(&self) {
        self.generation_done.store(true, Ordering::Release);
    }
    fn live_save_decision(&self) -> Option<bool> {
        match self.decision.load(Ordering::Acquire) {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
}

async fn wait_for_generation(
    reporter: &Reporter,
    job: &tokio::task::JoinHandle<Result<Vec<PathBuf>>>,
) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(180), async {
        while !reporter.generation_done.load(Ordering::Acquire) {
            if job.is_finished() {
                anyhow::bail!("Dub job failed before live generation finished");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("KorvaTTS did not finish generating")??;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires a downloaded KorvaTTS model, ONNX Runtime and FFmpeg"]
async fn live_waits_for_save_choice_and_preserves_previous_output() -> Result<()> {
    let model = PathBuf::from(std::env::var("DUBORA_KORVA_TEST_MODEL")?);
    let runtime = PathBuf::from(std::env::var("ORT_DYLIB_PATH")?);
    let root = std::env::temp_dir().join(format!(
        "dubora-korva-test-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    ensure_project_layout(&root)?;
    let model_dir = root.join("work/.models");
    let asset_dir = model_dir.join(format!("korvatts-{REVISION}"));
    fs::create_dir_all(asset_dir.join("onnx"))?;
    for name in [
        "text_encoder.onnx",
        "vector_estimator.onnx",
        "vocoder.onnx",
        "tts.json",
        "unicode_indexer.json",
    ] {
        std::os::unix::fs::symlink(
            model.join("onnx").join(name),
            asset_dir.join("onnx").join(name),
        )?;
    }
    let video = root.join("assets/video/lesson.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=navy:s=320x180:r=10:d=14",
            "-c:v",
            "mpeg4",
        ])
        .arg(&video)
        .status()?;
    assert!(status.success());
    fs::write(
        root.join("assets/srt/lesson.srt"),
        "1\n00:00:00,000 --> 00:00:05,000\nXin chào mọi người. Hôm nay chúng ta sẽ cùng tìm hiểu về lập trình.\n\n2\n00:00:08,000 --> 00:00:13,000\nBài học tiếp theo sẽ trình bày một ví dụ đơn giản và dễ hiểu.\n",
    )?;
    let output = root.join("outputs/lesson.vi-dub.mp4");
    let subtitle = output.with_extension("srt");
    fs::write(&output, b"previous video")?;
    fs::write(&subtitle, b"previous subtitle")?;
    let config = DubConfig {
        vieneu: None,
        root: root.clone(),
        provider: Provider::Korva,
        azure: None,
        korva: Some(KorvaConfig {
            voice: "hoang_nam".into(),
            workers: 2,
            steps: 16,
            runtime_path: Some(runtime),
        }),
        gemini: None,
        ffmpeg: FfmpegPaths::resolve(None),
    };
    let reporter = Arc::new(Reporter {
        live: true,
        ..Default::default()
    });
    let task_reporter = Arc::clone(&reporter);
    let task_config = config.clone();
    let job = tokio::spawn(async move {
        create_dubs(
            &task_config,
            Some(Path::new("lesson.mp4")),
            DubOptions::default(),
            task_reporter.as_ref(),
        )
        .await
    });
    wait_for_generation(&reporter, &job).await?;
    assert!(reporter.downloaded_voice.load(Ordering::Acquire));
    assert!(reporter.downloaded_model.load(Ordering::Acquire));
    assert!(
        !job.is_finished(),
        "the job must wait for the user's choice"
    );
    assert_eq!(fs::read(&output)?, b"previous video");
    assert_eq!(fs::read(&subtitle)?, b"previous subtitle");
    {
        let preview = reporter.preview.lock().unwrap();
        assert!(preview.clips.len() >= 2);
        assert_eq!(preview.clips.len(), preview.segments.len());
        println!(
            "First preview clip: {:?}; all {} clips: {:?}; source video: 14 s",
            preview.first_clip_after,
            preview.clips.len(),
            preview.started.map(|started| started.elapsed())
        );
        for (position, (clip, segment)) in preview.clips.iter().zip(&preview.segments).enumerate() {
            assert_eq!(clip.index, segment.index);
            assert!(config.ffmpeg.is_valid_audio(&clip.path));
            assert!((clip.start - time_to_seconds(&segment.start)?).abs() < 0.001);
            assert!(
                (config.ffmpeg.audio_duration(&clip.path)? - (clip.end - clip.start)).abs() < 0.08
            );
            if let Some(next) = preview.segments.get(position + 1) {
                assert!(clip.end <= time_to_seconds(&next.start)? + 0.1);
            }
        }
    }
    reporter.decision.store(2, Ordering::Release);
    assert!(job.await??.is_empty());
    assert_eq!(fs::read(&output)?, b"previous video");
    assert_eq!(fs::read(&subtitle)?, b"previous subtitle");

    let stopped = Arc::new(Reporter {
        live: true,
        cancel_after_first_clip: true,
        ..Default::default()
    });
    assert!(
        create_dubs(
            &config,
            Some(Path::new("lesson.mp4")),
            DubOptions::default(),
            stopped.as_ref()
        )
        .await
        .is_err()
    );
    assert!(stopped.cancelled.load(Ordering::Acquire));
    assert_eq!(fs::read(&output)?, b"previous video");
    assert_eq!(fs::read(&subtitle)?, b"previous subtitle");

    let reporter = Arc::new(Reporter {
        live: true,
        ..Default::default()
    });
    let task_reporter = Arc::clone(&reporter);
    let task_config = config.clone();
    let job = tokio::spawn(async move {
        create_dubs(
            &task_config,
            Some(Path::new("lesson.mp4")),
            DubOptions::default(),
            task_reporter.as_ref(),
        )
        .await
    });
    wait_for_generation(&reporter, &job).await?;
    assert_eq!(fs::read(&output)?, b"previous video");
    reporter.decision.store(1, Ordering::Release);
    assert_eq!(job.await??, vec![output.clone()]);
    assert_ne!(fs::read(&subtitle)?, b"previous subtitle");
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
        .arg(&output)
        .output()?;
    assert!(probe.status.success());
    assert!(String::from_utf8_lossy(&probe.stdout).contains("TAG:language=vie"));

    let normal = Reporter::default();
    create_dubs(
        &config,
        Some(Path::new("lesson.mp4")),
        DubOptions::default(),
        &normal,
    )
    .await?;
    assert!(normal.skipped.load(Ordering::Acquire));
    fs::remove_dir_all(root)?;
    Ok(())
}
