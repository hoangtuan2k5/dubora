#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use dubora_core::ffmpeg::FfmpegPaths;
use dubora_core::srt::parse_srt;
use dubora_core::{
    DubConfig, DubOptions, GeminiConfig, KorvaConfig, ProgressEvent, ProgressReporter, Provider,
    create_dubs, ensure_project_layout,
};

struct Reporter;
impl ProgressReporter for Reporter {
    fn event(&self, _: ProgressEvent) {}
}

#[tokio::test]
#[ignore = "requires a downloaded KorvaTTS model, ONNX Runtime and FFmpeg"]
async fn translation_recovers_from_small_model_output_and_builds_video() -> Result<()> {
    let model = std::env::var("DUBORA_KORVA_TEST_MODEL")?;
    let runtime = std::env::var("ORT_DYLIB_PATH")?;
    let root = std::env::temp_dir().join(format!(
        "dubora-ai-pipeline-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    ensure_project_layout(&root)?;
    let asset_dir = root.join("work/.models/korvatts-e5c8c218e93c1d8daa53bfe0e62b8fbc5a5e991d");
    for name in [
        "onnx/duration_predictor.onnx",
        "onnx/text_encoder.onnx",
        "onnx/vector_estimator.onnx",
        "onnx/vocoder.onnx",
        "onnx/tts.json",
        "onnx/unicode_indexer.json",
        "voice_styles/hoang_nam.json",
    ] {
        let target = asset_dir.join(name);
        fs::create_dir_all(target.parent().unwrap())?;
        std::os::unix::fs::symlink(Path::new(&model).join(name), target)?;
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
            "color=c=navy:s=160x90:r=10:d=28",
            "-c:v",
            "mpeg4",
        ])
        .arg(&video)
        .status()?;
    assert!(status.success());
    fs::write(
        root.join("assets/srt/lesson.srt"),
        concat!(
            "1\n00:00:00,000 --> 00:00:06,000\nWelcome to the lesson today.\n\n",
            "2\n00:00:10,000 --> 00:00:16,000\nWe will explore this simple example.\n\n",
            "3\n00:00:20,000 --> 00:00:26,000\nThank you for watching this lesson.\n"
        ),
    )?;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let base = format!("http://{}/v1", listener.local_addr()?);
    let worker = std::thread::spawn(move || -> Result<Vec<usize>> {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut sizes = Vec::new();
        while sizes.len() < 5 {
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(client) => break client,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut header = Vec::new();
            let mut byte = [0_u8; 1];
            while !header.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte)?;
                header.push(byte[0]);
            }
            let header = String::from_utf8(header)?;
            assert!(
                header
                    .to_ascii_lowercase()
                    .contains("accept: application/json")
            );
            let length: usize = header
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .context("Missing Content-Length")?;
            let mut body = vec![0; length];
            stream.read_exact(&mut body)?;
            let request: serde_json::Value = serde_json::from_slice(&body)?;
            assert_eq!(request["stream"], false);
            assert_eq!(request["response_format"]["type"], "json_object");
            let input: serde_json::Value =
                serde_json::from_str(request["messages"][1]["content"].as_str().unwrap())?;
            let segments = input["segments"].as_array().context("Missing segments")?;
            sizes.push(segments.len());
            let translated = segments
                .iter()
                .map(|segment| {
                    serde_json::json!({
                        "index": segment["index"], "text": "Đây là một ví dụ đơn giản."
                    })
                })
                .collect::<Vec<_>>();
            let finish = if segments.len() > 1 { "length" } else { "stop" };
            let output = serde_json::json!({"properties": {"segments": translated}, "required": ["segments"]});
            let response = serde_json::json!({"choices":[{"finish_reason":finish,"message":{"content":output.to_string()}}]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(sizes)
    });

    let config = DubConfig {
        vieneu: None,
        root: root.clone(),
        provider: Provider::Korva,
        azure: None,
        korva: Some(KorvaConfig {
            voice: "hoang_nam".into(),
            workers: 1,
            steps: 16,
            runtime_path: Some(runtime.into()),
        }),
        gemini: Some(GeminiConfig::openai_compatible(
            &base,
            "nim/test-model",
            "fake-key",
        )?),
        ffmpeg: FfmpegPaths::resolve(None),
    };
    let options = DubOptions {
        translate: true,
        ..Default::default()
    };
    let result = create_dubs(&config, Some(Path::new("lesson.mp4")), options, &Reporter).await?;
    assert_eq!(result.len(), 1);
    let sizes = worker.join().unwrap()?;
    assert_eq!(sizes, [3, 1, 2, 1, 1]);
    let subtitles = parse_srt(&result[0].with_extension("srt"))?;
    assert_eq!(subtitles.len(), 3);
    assert!(
        subtitles
            .iter()
            .all(|segment| segment.text == "Đây là một ví dụ đơn giản.")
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
        .arg(&result[0])
        .output()?;
    if !probe.status.success() {
        bail!("ffprobe failed");
    }
    assert!(String::from_utf8_lossy(&probe.stdout).contains("TAG:language=vie"));
    fs::remove_dir_all(root)?;
    Ok(())
}
