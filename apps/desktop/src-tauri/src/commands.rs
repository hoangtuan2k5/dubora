use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use dubora_core::build_audio::{LiveAudioClip, build_live_clip};
use dubora_core::ffmpeg::FfmpegPaths;
use dubora_core::paths::{companion_output_srt, find_matching_srt, output_path};
use dubora_core::srt::{parse_srt, time_to_seconds};
use dubora_core::youtube::select_subtitle_language;
use dubora_core::{
    AZURE_VOICE, AzureConfig, AzureVoice, DubConfig, DubOptions, GeminiConfig, NaturalMode,
    ProgressEvent, ProgressReporter, Provider, SourceTiming, Stage, VideoInfo, create_dubs,
    delete_input_video, list_azure_voices, rename_input_video, repair_adjacent_youtube_subtitles,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

static DUB_RUNNING: AtomicBool = AtomicBool::new(false);
static DUB_CANCEL: AtomicBool = AtomicBool::new(false);
static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_CONFIG_TEMP_ID: AtomicU64 = AtomicU64::new(1);
static LIVE_STOP_CURRENT: AtomicBool = AtomicBool::new(false);
static LIVE_JOB: Mutex<Option<LiveJob>> = Mutex::new(None);

struct LiveJob {
    id: String,
    job_id: String,
    video: String,
    playback: VideoPlayback,
    segments: Vec<dubora_core::srt::SrtSegment>,
    tts_dir: PathBuf,
    ffmpeg: FfmpegPaths,
    ready: std::collections::HashSet<usize>,
    clips: Vec<LiveAudioClip>,
    generation_done: bool,
    save_video: bool,
    background: bool,
    decision: Option<bool>,
    playback_ended: bool,
    output_saved: bool,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayback {
    id: String,
    job_id: String,
    video: String,
    playback: VideoPlayback,
    clips: Vec<LiveAudioClip>,
    buffered_through: Option<f64>,
    generation_done: bool,
    save_video: bool,
    background: bool,
    decision_made: bool,
    output_saved: bool,
    error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub project_root: String,
    pub azure_key: String,
    pub azure_region: String,
    /// Azure TTS ShortName; empty or missing falls back to Florian Dragon HD.
    pub azure_voice: String,
    /// Optional expressive style supported by the selected Azure voice.
    pub azure_voice_style: String,
    pub tts_provider: String,
    pub vieneu_voice: String,
    pub vieneu_steps: usize,
    pub vieneu_favorites: Vec<String>,
    pub vieneu_turbo_voice: String,
    pub vieneu_turbo_batch_size: usize,
    pub vieneu_turbo_favorites: Vec<String>,
    pub vieneu_turbo_keep_loaded: bool,
    pub vieneu_turbo_idle_minutes: u64,
    pub live_playback: bool,
    pub gemini_keys: String,
    pub ai_provider: String,
    pub gemini_model: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key: String,
    pub playlists: Vec<Playlist>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub project_root: String,
    pub name: String,
    pub video_paths: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            project_root: String::new(),
            azure_key: String::new(),
            azure_region: dubora_core::config::DEFAULT_AZURE_REGION.to_owned(),
            azure_voice: AZURE_VOICE.to_owned(),
            azure_voice_style: String::new(),
            tts_provider: "azure".to_owned(),
            vieneu_voice: "Hữu Quân".to_owned(),
            vieneu_steps: 16,
            vieneu_favorites: Vec::new(),
            vieneu_turbo_voice: "Hải Đăng".to_owned(),
            vieneu_turbo_batch_size: 8,
            vieneu_turbo_favorites: Vec::new(),
            vieneu_turbo_keep_loaded: false,
            vieneu_turbo_idle_minutes: 15,
            live_playback: false,
            gemini_keys: String::new(),
            ai_provider: "gemini".to_owned(),
            gemini_model: dubora_core::config::DEFAULT_GEMINI_MODEL.to_owned(),
            ai_base_url: String::new(),
            ai_model: String::new(),
            ai_api_key: String::new(),
            playlists: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDubRequest {
    pub root: String,
    pub expected_config: AppConfig,
    pub targets: Vec<String>,
    pub force: bool,
    pub force_tts: bool,
    pub translate: bool,
    #[serde(default)]
    pub natural_voice: bool,
    #[serde(default)]
    pub natural_mode: NaturalMode,
    #[serde(default)]
    pub source_timing: SourceTiming,
    #[serde(default)]
    pub duck_original: bool,
    #[serde(default)]
    pub loudness_normalize: bool,
    #[serde(default)]
    pub voiceover_eq: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DubProgressEvent {
    pub job_id: String,
    #[serde(flatten)]
    pub event: ProgressEvent,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub ready: bool,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeImportRequest {
    pub root: String,
    pub url: String,
    #[serde(default)]
    pub quality: YoutubeQuality,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum YoutubeQuality {
    Lowest,
    #[serde(rename = "144p")]
    P144,
    #[serde(rename = "240p")]
    P240,
    #[serde(rename = "360p")]
    P360,
    #[serde(rename = "480p")]
    P480,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[default]
    Highest,
}

impl YoutubeQuality {
    fn format(&self) -> &'static str {
        match self {
            Self::Lowest => "worstvideo[ext=mp4]+worstaudio[ext=m4a]/worst[ext=mp4]",
            Self::P144 => {
                "bestvideo[ext=mp4][height<=144]+bestaudio[ext=m4a]/best[ext=mp4][height<=144]"
            }
            Self::P240 => {
                "bestvideo[ext=mp4][height<=240]+bestaudio[ext=m4a]/best[ext=mp4][height<=240]"
            }
            Self::P360 => {
                "bestvideo[ext=mp4][height<=360]+bestaudio[ext=m4a]/best[ext=mp4][height<=360]"
            }
            Self::P480 => {
                "bestvideo[ext=mp4][height<=480]+bestaudio[ext=m4a]/best[ext=mp4][height<=480]"
            }
            Self::P720 => {
                "bestvideo[ext=mp4][height<=720]+bestaudio[ext=m4a]/best[ext=mp4][height<=720]"
            }
            Self::P1080 => {
                "bestvideo[ext=mp4][height<=1080]+bestaudio[ext=m4a]/best[ext=mp4][height<=1080]"
            }
            Self::Highest => "bestvideo[ext=mp4]+bestaudio[ext=m4a]/best[ext=mp4]",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeImportResult {
    pub relative_path: String,
    pub subtitle_language: String,
    pub videos: Vec<VideoInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameVideoRequest {
    pub root: String,
    pub relative_path: String,
    pub new_stem: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMutationResult {
    pub videos: Vec<VideoInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameVideoResult {
    pub videos: Vec<VideoInfo>,
    pub config: AppConfig,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoPlayback {
    pub video_path: String,
    pub cues: Vec<SubtitleCue>,
}

#[tauri::command]
pub fn get_live_playback(job_id: String) -> Result<Option<LivePlayback>, String> {
    let current = LIVE_JOB
        .lock()
        .map_err(|_| "Không thể đọc trạng thái phát trực tiếp")?;
    let Some(job) = current.as_ref().filter(|job| job.job_id == job_id) else {
        return Ok(None);
    };
    let buffered_through = job
        .segments
        .get(job.clips.len())
        .map(|segment| time_to_seconds(&segment.start))
        .transpose()
        .map_err(|error| format!("{error:#}"))?;
    Ok(Some(LivePlayback {
        id: job.id.clone(),
        job_id: job.job_id.clone(),
        video: job.video.clone(),
        playback: job.playback.clone(),
        clips: job.clips.clone(),
        buffered_through,
        generation_done: job.generation_done,
        save_video: job.save_video,
        background: job.background,
        decision_made: job.decision.is_some(),
        output_saved: job.output_saved,
        error: job.error.clone(),
    }))
}

#[tauri::command]
pub fn set_live_save(live_id: String, save: bool) -> Result<(), String> {
    let mut current = LIVE_JOB
        .lock()
        .map_err(|_| "Không thể cập nhật lựa chọn lưu")?;
    let job = current
        .as_mut()
        .filter(|job| job.id == live_id)
        .ok_or("Tác vụ phát trực tiếp không còn hoạt động")?;
    if job.decision.is_some() {
        return Err("Đã chốt lựa chọn lưu video".to_owned());
    }
    job.save_video = save;
    Ok(())
}

#[tauri::command]
pub fn decide_live_save(live_id: String, save: bool) -> Result<(), String> {
    let mut current = LIVE_JOB
        .lock()
        .map_err(|_| "Không thể cập nhật lựa chọn lưu")?;
    let job = current
        .as_mut()
        .filter(|job| job.id == live_id)
        .ok_or("Tác vụ phát trực tiếp không còn hoạt động")?;
    if !job.generation_done {
        return Err("Video chưa tạo xong giọng nói".to_owned());
    }
    if job.decision.is_some() {
        return Err("Đã chốt lựa chọn lưu video".to_owned());
    }
    job.save_video = save;
    job.decision = Some(save);
    Ok(())
}

#[tauri::command]
pub fn close_live_playback(live_id: String, keep_processing: bool) -> Result<(), String> {
    let mut current = LIVE_JOB.lock().map_err(|_| "Không thể đóng trình phát")?;
    let job = current
        .as_mut()
        .filter(|job| job.id == live_id)
        .ok_or("Tác vụ phát trực tiếp không còn hoạt động")?;
    job.background = true;
    if !keep_processing && !job.output_saved {
        LIVE_STOP_CURRENT.store(true, Ordering::Release);
    }
    Ok(())
}

#[tauri::command]
pub fn finish_live_playback(live_id: String) -> Result<(), String> {
    let mut current = LIVE_JOB
        .lock()
        .map_err(|_| "Không thể cập nhật trình phát")?;
    let job = current
        .as_mut()
        .filter(|job| job.id == live_id)
        .ok_or("Tác vụ phát trực tiếp không còn hoạt động")?;
    job.playback_ended = true;
    Ok(())
}

async fn wait_for_saved_live_viewer(job_id: &str, video: &str) {
    loop {
        let watching_saved = LIVE_JOB.lock().ok().is_some_and(|current| {
            current.as_ref().is_some_and(|job| {
                job.job_id == job_id
                    && job.video == video
                    && job.output_saved
                    && !job.background
                    && !job.playback_ended
            })
        });
        if !watching_saved
            || DUB_CANCEL.load(Ordering::Acquire)
            || LIVE_STOP_CURRENT.load(Ordering::Acquire)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[derive(Deserialize)]
struct YoutubeMetadata {
    #[serde(default)]
    subtitles: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    automatic_captions: std::collections::BTreeMap<String, serde_json::Value>,
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> Result<AppConfig, String> {
    read_config(&config_path(&app)?)
}

fn configure_turbo_warm(config: &AppConfig) -> Result<(), String> {
    let root = (config.tts_provider == "vieneu-turbo"
        && config.vieneu_turbo_keep_loaded
        && !config.project_root.trim().is_empty())
    .then(|| PathBuf::from(config.project_root.trim()));
    dubora_core::tts_vieneu_turbo::configure_keep_loaded(
        root,
        config.vieneu_turbo_batch_size,
        config.vieneu_turbo_idle_minutes,
    )
    .map_err(|error| format!("{error:#}"))
}

pub fn initialize_turbo_warm(app: &AppHandle) {
    if let Ok(path) = config_path(app)
        && let Ok(config) = read_config(&path)
    {
        let _ = configure_turbo_warm(&config);
    }
}

#[tauri::command]
pub fn get_turbo_warm_status() -> dubora_core::tts_vieneu_turbo::TurboWarmStatus {
    dubora_core::tts_vieneu_turbo::turbo_warm_status()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveConfigResult {
    pub created_dirs: Vec<String>,
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    config: AppConfig,
    expected_config: AppConfig,
) -> Result<SaveConfigResult, String> {
    let root = config.project_root.trim();
    if root.is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    if !matches!(
        config.tts_provider.as_str(),
        "azure" | "vieneu" | "vieneu-turbo"
    ) {
        return Err("Nhà cung cấp giọng nói không hợp lệ".to_owned());
    }
    dubora_core::tts_vieneu::validate_voice_and_steps(&config.vieneu_voice, config.vieneu_steps)
        .map_err(|e| format!("{e:#}"))?;
    if config
        .vieneu_favorites
        .iter()
        .any(|v| !dubora_core::tts_vieneu::VOICES.contains(&v.as_str()))
    {
        return Err("Giọng yêu thích không hợp lệ".into());
    }
    dubora_core::tts_vieneu_turbo::TurboConfig {
        voice: config.vieneu_turbo_voice.clone(),
        batch_size: config.vieneu_turbo_batch_size,
    }
    .validate()
    .map_err(|e| format!("{e:#}"))?;
    if !(5..=60).contains(&config.vieneu_turbo_idle_minutes) {
        return Err("Thời gian giữ model phải từ 5 đến 60 phút".into());
    }
    if config
        .vieneu_turbo_favorites
        .iter()
        .any(|v| !dubora_core::tts_vieneu_turbo::VOICES.contains(&v.as_str()))
    {
        return Err("Giọng Turbo yêu thích không hợp lệ".into());
    }
    let created_dirs = dubora_core::ensure_project_layout(Path::new(root))
        .map_err(|error| format!("{error:#}"))?;
    write_config_if_current(&config_path(&app)?, &expected_config, &config)?;
    configure_turbo_warm(&config)?;
    Ok(SaveConfigResult { created_dirs })
}

#[tauri::command]
pub fn remove_deleted_from_playlists(
    app: AppHandle,
    root: String,
    paths: Vec<String>,
) -> Result<AppConfig, String> {
    update_deleted_playlists(&config_path(&app)?, &root, &paths)
}

#[tauri::command]
pub async fn scan_videos(root: String) -> Result<Vec<VideoInfo>, String> {
    if root.trim().is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    let path = Path::new(root.trim());
    dubora_core::ensure_project_layout(path).map_err(|error| format!("{error:#}"))?;
    repair_adjacent_youtube_subtitles(path).map_err(|error| format!("{error:#}"))?;
    dubora_core::scan_videos(path).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn rename_video(
    app: AppHandle,
    request: RenameVideoRequest,
) -> Result<RenameVideoResult, String> {
    let config = rename_video_and_update_playlists(&config_path(&app)?, &request)?;
    let videos = dubora_core::scan_videos(Path::new(request.root.trim()))
        .map_err(|error| format!("{error:#}"))?;
    Ok(RenameVideoResult { videos, config })
}

fn rename_video_and_update_playlists(
    path: &Path,
    request: &RenameVideoRequest,
) -> Result<AppConfig, String> {
    if request.root.trim().is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    let root = Path::new(request.root.trim());
    let _lock = lock_config(path)?;
    let mut config = read_config_unlocked(path)?;
    let original_video = root
        .join("assets/video")
        .join(&request.relative_path)
        .canonicalize()
        .map_err(|error| format!("Không tìm thấy video: {error}"))?;
    let original_srt = find_matching_srt(root, &original_video).ok();
    let new_path = rename_input_video(root, Path::new(&request.relative_path), &request.new_stem)
        .map_err(|error| format!("{error:#}"))?;
    let new_path_text = new_path.to_string_lossy().into_owned();
    for playlist in &mut config.playlists {
        if playlist.project_root == request.root {
            for video in &mut playlist.video_paths {
                if *video == request.relative_path {
                    *video = new_path_text.clone();
                }
            }
        }
    }
    if let Err(error) = write_config_unlocked(path, &config) {
        let rollback = (|| -> std::io::Result<()> {
            if original_video.exists() || original_srt.as_ref().is_some_and(|srt| srt.exists()) {
                return Err(std::io::Error::other("Đường dẫn gốc đã tồn tại"));
            }
            fs::rename(root.join("assets/video").join(&new_path), &original_video)?;
            if let Some(srt) = &original_srt {
                fs::rename(
                    srt.with_file_name(format!("{}.srt", request.new_stem.trim())),
                    srt,
                )?;
            }
            Ok(())
        })();
        return match rollback {
            Ok(_) => Err(format!(
                "Không thể cập nhật playlist; đã hoàn tác đổi tên: {error}"
            )),
            Err(rollback) => Err(format!(
                "Video đã đổi tên nhưng không thể cập nhật playlist hoặc hoàn tác: {error}; {rollback:#}"
            )),
        };
    }
    Ok(config)
}

#[tauri::command]
pub fn delete_video(root: String, relative_path: String) -> Result<LibraryMutationResult, String> {
    if root.trim().is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    let root = Path::new(root.trim());
    delete_input_video(root, Path::new(&relative_path)).map_err(|error| format!("{error:#}"))?;
    let videos = dubora_core::scan_videos(root).map_err(|error| format!("{error:#}"))?;
    Ok(LibraryMutationResult { videos })
}

#[tauri::command]
pub fn get_video_playback(root: String, relative_path: String) -> Result<VideoPlayback, String> {
    if root.trim().is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    let root = PathBuf::from(root.trim());
    let relative = Path::new(relative_path.trim());
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Đường dẫn video không hợp lệ".to_owned());
    }

    let video_dir = root
        .join("assets/video")
        .canonicalize()
        .map_err(|error| format!("Không thể mở thư mục video: {error}"))?;
    let video = video_dir
        .join(relative)
        .canonicalize()
        .map_err(|_| "Không tìm thấy video".to_owned())?;
    if !video.starts_with(&video_dir) || !video.is_file() {
        return Err("Video phải nằm trong assets/video".to_owned());
    }

    // Prefer the Vietnamese dubbed output when it exists; source is the fallback for previews.
    let relative = video.strip_prefix(&video_dir).unwrap_or(relative);
    let output = output_path(&root, &video, relative).map_err(|error| format!("{error:#}"))?;
    let (playback_video, subtitle) = if output.is_file() {
        let subtitle = companion_output_srt(&output);
        (output, subtitle)
    } else {
        let subtitle = find_matching_srt(&root, &video).unwrap_or_default();
        (video, subtitle)
    };

    let cues = parse_srt(&subtitle)
        .ok()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|segment| {
            Some(SubtitleCue {
                start: time_to_seconds(&segment.start).ok()?,
                end: time_to_seconds(&segment.end).ok()?,
                text: segment.text,
            })
        })
        .collect();

    Ok(VideoPlayback {
        video_path: playback_video.display().to_string(),
        cues,
    })
}

#[tauri::command]
pub async fn import_youtube(
    app: AppHandle,
    request: YoutubeImportRequest,
) -> Result<YoutubeImportResult, String> {
    tauri::async_runtime::spawn_blocking(move || import_youtube_blocking(&app, request))
        .await
        .map_err(|error| format!("Không khởi chạy được yt-dlp: {error}"))?
}

fn import_youtube_blocking(
    app: &AppHandle,
    request: YoutubeImportRequest,
) -> Result<YoutubeImportResult, String> {
    let url = request.url.trim();
    if !is_youtube_url(url) {
        return Err("Chỉ hỗ trợ link youtube.com hoặc youtu.be hợp lệ".to_owned());
    }

    let root = PathBuf::from(request.root.trim());
    if request.root.trim().is_empty() {
        return Err("Chọn và lưu thư mục dự án trước khi tải từ YouTube".to_owned());
    }
    dubora_core::ensure_project_layout(&root).map_err(|error| format!("{error:#}"))?;

    let yt_dlp = yt_dlp_path(app);
    let metadata = run_yt_dlp(
        &yt_dlp,
        [
            "--dump-single-json",
            "--skip-download",
            "--no-playlist",
            "--no-warnings",
        ],
        url,
    )?;
    let metadata: YoutubeMetadata = serde_json::from_slice(&metadata.stdout)
        .map_err(|error| format!("yt-dlp không trả metadata hợp lệ: {error}"))?;
    let language = select_subtitle_language(
        metadata
            .subtitles
            .keys()
            .chain(metadata.automatic_captions.keys())
            .filter(|language| language.as_str() != "live_chat")
            .cloned(),
    )
    .ok_or("Video này không có phụ đề để tải")?;

    let video_dir = root.join("assets").join("video");
    let srt_dir = root.join("assets").join("srt");
    let output_template = video_dir.join("%(title)s [%(id)s].%(ext)s");
    let ffmpeg = FfmpegPaths::resolve(app.path().resource_dir().ok().as_deref());
    let ffmpeg_dir = ffmpeg.ffmpeg.parent().unwrap_or(Path::new("."));
    let output = yt_dlp_command(&yt_dlp)
        .args([
            "--no-playlist",
            "--no-warnings",
            "--format",
            request.quality.format(),
            "--merge-output-format",
            "mp4",
        ])
        .args([
            "--write-subs",
            "--write-auto-subs",
            "--sub-langs",
            &language,
            "--sub-format",
            "srt",
            "--convert-subs",
            "srt",
        ])
        .arg("--output")
        .arg(output_template)
        .arg("--ffmpeg-location")
        .arg(ffmpeg_dir)
        .args(["--print", "after_move:filepath", "--"])
        .arg(url)
        .output()
        .map_err(|error| format!("Không chạy được {}: {error}", yt_dlp.display()))?;
    if !output.status.success() {
        return Err(yt_dlp_error(&output));
    }

    let video = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .next_back()
        .map(PathBuf::from)
        .filter(|path| {
            path.is_file()
                && path.extension().and_then(|extension| extension.to_str()) == Some("mp4")
        })
        .ok_or("yt-dlp tải xong nhưng không tìm thấy file video")?;
    let video_stem = video
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Tên video không hợp lệ")?;
    let subtitle = [srt_dir.as_path(), video_dir.as_path()]
        .into_iter()
        .find_map(|directory| {
            fs::read_dir(directory)
                .ok()?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| {
                    path.extension().and_then(|extension| extension.to_str()) == Some("srt")
                        && path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| {
                                name.starts_with(&format!("{video_stem}.{language}"))
                            })
                })
        })
        .ok_or("yt-dlp không tải được SRT đã chọn")?;
    let companion = srt_dir.join(format!("{video_stem}.srt"));
    if companion.exists() {
        fs::remove_file(&companion).map_err(|error| format!("Không thể thay SRT cũ: {error}"))?;
    }
    fs::rename(&subtitle, &companion).map_err(|error| format!("Không thể đổi tên SRT: {error}"))?;

    let relative_path = video
        .strip_prefix(&video_dir)
        .unwrap_or(&video)
        .to_string_lossy()
        .replace('\\', "/");
    let videos = dubora_core::scan_videos(&root).map_err(|error| format!("{error:#}"))?;
    Ok(YoutubeImportResult {
        relative_path,
        subtitle_language: language,
        videos,
    })
}

fn is_youtube_url(url: &str) -> bool {
    [
        "https://youtube.com/",
        "https://www.youtube.com/",
        "https://m.youtube.com/",
        "https://youtu.be/",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
}

fn yt_dlp_path(app: &AppHandle) -> PathBuf {
    let binary = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    app.path()
        .resource_dir()
        .ok()
        .map(|directory| directory.join("yt-dlp").join(binary))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(binary))
}

fn yt_dlp_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

fn run_yt_dlp<const N: usize>(
    yt_dlp: &Path,
    args: [&str; N],
    url: &str,
) -> Result<std::process::Output, String> {
    let output = yt_dlp_command(yt_dlp)
        .args(args)
        .args(["--", url])
        .output()
        .map_err(|error| format!("Không chạy được {}: {error}", yt_dlp.display()))?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(yt_dlp_error(&output))
    }
}

fn yt_dlp_error(output: &std::process::Output) -> String {
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if message.is_empty() {
        "yt-dlp không thể tải video này".to_owned()
    } else {
        message
    }
}

#[cfg(test)]
mod youtube_quality_tests {
    use super::YoutubeQuality;

    #[test]
    fn youtube_quality_uses_mp4_formats() {
        for quality in [
            YoutubeQuality::Lowest,
            YoutubeQuality::P144,
            YoutubeQuality::P240,
            YoutubeQuality::P360,
            YoutubeQuality::P480,
            YoutubeQuality::P720,
            YoutubeQuality::P1080,
            YoutubeQuality::Highest,
        ] {
            assert!(quality.format().contains("ext=mp4"));
        }
        assert!(YoutubeQuality::Highest.format().starts_with("bestvideo"));
        let selected: YoutubeQuality = serde_json::from_str("\"1080p\"").unwrap();
        assert!(selected.format().contains("height<=1080"));
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListVoicesRequest {
    pub azure_key: String,
    pub azure_region: String,
}

#[tauri::command]
pub async fn list_voices(request: ListVoicesRequest) -> Result<Vec<AzureVoice>, String> {
    list_azure_voices(&request.azure_key, &request.azure_region)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn default_azure_voice() -> String {
    AZURE_VOICE.to_owned()
}

fn vieneu_config(
    app: &AppHandle,
    voice: String,
    steps: usize,
) -> Result<dubora_core::tts_vieneu::VieNeuConfig, String> {
    let resource = app.path().resource_dir().map_err(|e| e.to_string())?;
    let runtime_path = std::env::var_os("ORT_DYLIB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            resource.join("onnxruntime").join(if cfg!(windows) {
                "onnxruntime.dll"
            } else {
                "libonnxruntime.so"
            })
        });
    let g2p_path = std::env::var_os("VIENEU_G2P")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            resource.join("sea-g2p").join(if cfg!(windows) {
                "sea_g2p_rs.dll"
            } else {
                "libsea_g2p_rs.so"
            })
        });
    let config = dubora_core::tts_vieneu::VieNeuConfig {
        voice,
        steps,
        runtime_path,
        g2p_path,
    };
    config.validate().map_err(|e| format!("{e:#}"))?;
    Ok(config)
}

#[tauri::command]
pub async fn preview_vieneu(
    app: AppHandle,
    root: String,
    voice: String,
    steps: usize,
) -> Result<Vec<u8>, String> {
    if root.trim().is_empty() {
        return Err("Hãy chọn thư mục dự án trước khi nghe thử".into());
    }
    let config = vieneu_config(&app, voice, steps)?;
    let root = PathBuf::from(root.trim());
    let ffmpeg = FfmpegPaths::resolve(app.path().resource_dir().ok().as_deref());
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        let preview_root = root.join("work/.voice-preview");
        fs::create_dir_all(&preview_root)?;
        let directory = tempfile::Builder::new().prefix("sample-").tempdir_in(&preview_root)?;
        let input = directory.path().join("preview.srt");
        fs::write(&input, "1\n00:00:00,000 --> 00:00:15,000\nXin chào các bạn. Trong bài học này, chúng ta sẽ tạo ứng dụng Spring Boot và gọi REST API.\n")?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        rt.block_on(dubora_core::tts_vieneu::generate_all_tts(&config, &root, &ffmpeg, &input, directory.path(), "preview", &dubora_core::progress::NoopProgress))?;
        Ok(fs::read(directory.path().join("seg_1.mp3"))?)
    }).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn start_dub(app: AppHandle, request: StartDubRequest) -> Result<String, String> {
    let saved = read_config(&config_path(&app)?)?;
    if saved.project_root.trim().is_empty() {
        return Err("Chưa chọn thư mục dự án".to_owned());
    }
    if saved.project_root.trim() != request.root.trim() {
        return Err("Dự án đã đổi ở cửa sổ khác. Hãy tải lại thiết lập trước khi dub.".to_owned());
    }
    if saved != request.expected_config {
        return Err("Thiết lập đã thay đổi ở cửa sổ khác. Hãy tải lại trước khi dub.".to_owned());
    }
    let live_enabled = saved.live_playback;
    if live_enabled && request.targets.is_empty() {
        return Err("Hãy chọn video để xem trực tiếp.".to_owned());
    }
    if live_enabled && request.natural_voice {
        return Err(
            "Xem trực tiếp hiện cần chế độ giọng tiêu chuẩn; hãy tắt Natural Voice.".to_owned(),
        );
    }

    let root = PathBuf::from(saved.project_root.trim());
    dubora_core::ensure_project_layout(&root).map_err(|error| format!("{error:#}"))?;

    let resource_dir = app.path().resource_dir().ok();
    let provider = match saved.tts_provider.as_str() {
        "azure" => Provider::Azure,
        "vieneu" => Provider::Vieneu,
        "vieneu-turbo" => Provider::VieneuTurbo,
        _ => return Err("Nhà cung cấp giọng nói không hợp lệ".to_owned()),
    };
    if matches!(provider, Provider::Vieneu | Provider::VieneuTurbo) && request.natural_voice {
        return Err(
            "Natural Voice hiện cần Azure Speech; hãy tắt tùy chọn này khi dùng giọng cục bộ."
                .to_owned(),
        );
    }
    let azure = if provider == Provider::Azure {
        Some(
            AzureConfig::new(saved.azure_key, saved.azure_region)
                .and_then(|config| config.with_voice(saved.azure_voice))
                .and_then(|config| config.with_style(saved.azure_voice_style))
                .map_err(|error| format!("{error:#}"))?,
        )
    } else {
        None
    };
    let config = DubConfig {
        root,
        provider,
        azure,
        vieneu: if provider == Provider::Vieneu {
            Some(vieneu_config(&app, saved.vieneu_voice, saved.vieneu_steps)?)
        } else {
            None
        },
        vieneu_turbo: if provider == Provider::VieneuTurbo {
            Some(dubora_core::tts_vieneu_turbo::TurboConfig {
                voice: saved.vieneu_turbo_voice,
                batch_size: saved.vieneu_turbo_batch_size,
            })
        } else {
            None
        },
        gemini: (request.translate || request.natural_voice)
            .then(|| match saved.ai_provider.as_str() {
                "gemini" => GeminiConfig::new(dubora_core::translate_gemini::parse_keys(
                    &saved.gemini_keys,
                ))?
                .with_model(&saved.gemini_model),
                "openai-compatible" => GeminiConfig::openai_compatible(
                    &saved.ai_base_url,
                    &saved.ai_model,
                    &saved.ai_api_key,
                ),
                "google-translate" => Ok(GeminiConfig::google_translate()),
                _ => anyhow::bail!("Unknown AI provider"),
            })
            .transpose()
            .map_err(|error| format!("{error:#}"))?,
        ffmpeg: FfmpegPaths::resolve(resource_dir.as_deref()),
    };

    if DUB_RUNNING.swap(true, Ordering::AcqRel) {
        return Err("Một tác vụ lồng tiếng khác đang chạy".to_owned());
    }
    dubora_core::tts_vieneu_turbo::set_dub_active(true);
    DUB_CANCEL.store(false, Ordering::Release);
    LIVE_STOP_CURRENT.store(false, Ordering::Release);
    if let Ok(mut current) = LIVE_JOB.lock() {
        *current = None;
    }

    let job_id = format!("job-{}", NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed));
    let task_job_id = job_id.clone();

    // Run the full pipeline on a dedicated OS thread + private Tokio runtime so
    // heavy FFmpeg / ffprobe work never starves the Tauri/WebView2 event loop
    // (that starvation often shows up as a solid black window on Windows).
    let spawn_result = std::thread::Builder::new()
        .name("dubora-job".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .thread_name("dubora-worker")
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    dubora_core::tts_vieneu_turbo::set_dub_active(false);
                    DUB_RUNNING.store(false, Ordering::Release);
                    DUB_CANCEL.store(false, Ordering::Release);
                    let _ = app.emit(
                        "dub-progress",
                        DubProgressEvent {
                            job_id: task_job_id,
                            event: ProgressEvent::new(
                                Stage::Error,
                                "",
                                format!("Không tạo được runtime xử lý: {error}"),
                            ),
                        },
                    );
                    return;
                }
            };

            runtime.block_on(async move {
                struct JobProgress {
                    app: AppHandle,
                    job_id: String,
                    live_enabled: bool,
                }
                impl ProgressReporter for JobProgress {
                    fn event(&self, event: ProgressEvent) {
                        if !matches!(event.stage, Stage::Done | Stage::Error | Stage::Skip) {
                            dubora_core::tts_vieneu_turbo::set_dub_active(true);
                        }
                        let _ = self.app.emit(
                            "dub-progress",
                            DubProgressEvent {
                                job_id: self.job_id.clone(),
                                event,
                            },
                        );
                    }
                    fn is_cancelled(&self) -> bool {
                        DUB_CANCEL.load(Ordering::Acquire)
                            || LIVE_STOP_CURRENT.load(Ordering::Acquire)
                    }
                    fn live_enabled(&self) -> bool {
                        self.live_enabled
                    }
                    fn live_begin(
                        &self,
                        video: &Path,
                        subtitle: &Path,
                        tts_dir: &Path,
                        label: &str,
                        ffmpeg: &FfmpegPaths,
                    ) -> anyhow::Result<()> {
                        let segments = parse_srt(subtitle)?;
                        if segments.is_empty() {
                            anyhow::bail!("Không có phụ đề để phát trực tiếp");
                        }
                        let mut cues = Vec::with_capacity(segments.len());
                        let mut previous_start = 0.0;
                        for segment in &segments {
                            let start = time_to_seconds(&segment.start)?;
                            let end = time_to_seconds(&segment.end)?;
                            if start < previous_start || end < start {
                                anyhow::bail!("Thời gian phụ đề không hợp lệ cho phát trực tiếp");
                            }
                            previous_start = start;
                            cues.push(SubtitleCue {
                                start,
                                end,
                                text: segment.text.clone(),
                            });
                        }
                        let job = LiveJob {
                            id: format!("live-{}", NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed)),
                            job_id: self.job_id.clone(),
                            video: label.to_owned(),
                            playback: VideoPlayback {
                                video_path: video.display().to_string(),
                                cues,
                            },
                            segments,
                            tts_dir: tts_dir.to_path_buf(),
                            ffmpeg: ffmpeg.clone(),
                            ready: std::collections::HashSet::new(),
                            clips: Vec::new(),
                            generation_done: false,
                            save_video: false,
                            background: false,
                            decision: None,
                            playback_ended: false,
                            output_saved: false,
                            error: None,
                        };
                        *LIVE_JOB
                            .lock()
                            .map_err(|_| anyhow::anyhow!("Không thể bắt đầu phát trực tiếp"))? =
                            Some(job);
                        Ok(())
                    }
                    fn live_segment_ready(&self, index: usize) -> anyhow::Result<()> {
                        if !self.live_enabled {
                            return Ok(());
                        }
                        {
                            let mut current = LIVE_JOB
                                .lock()
                                .map_err(|_| anyhow::anyhow!("Không thể cập nhật đoạn giọng"))?;
                            let job = current
                                .as_mut()
                                .filter(|job| job.job_id == self.job_id)
                                .ok_or_else(|| anyhow::anyhow!("Không tìm thấy video đang phát"))?;
                            job.ready.insert(index);
                        }
                        loop {
                            let next = {
                                let current = LIVE_JOB.lock().map_err(|_| {
                                    anyhow::anyhow!("Không thể cập nhật đoạn giọng")
                                })?;
                                let job = current
                                    .as_ref()
                                    .filter(|job| job.job_id == self.job_id)
                                    .ok_or_else(|| {
                                        anyhow::anyhow!("Không tìm thấy video đang phát")
                                    })?;
                                let position = job.clips.len();
                                job.segments
                                    .get(position)
                                    .filter(|segment| job.ready.contains(&segment.index))
                                    .map(|segment| {
                                        (
                                            job.id.clone(),
                                            segment.clone(),
                                            job.segments.get(position + 1).cloned(),
                                            job.tts_dir.clone(),
                                            job.ffmpeg.clone(),
                                        )
                                    })
                            };
                            let Some((id, segment, next_segment, tts_dir, ffmpeg)) = next else {
                                break;
                            };
                            let clip = build_live_clip(
                                &ffmpeg,
                                &segment,
                                next_segment.as_ref(),
                                &tts_dir,
                                &tts_dir
                                    .parent()
                                    .ok_or_else(|| anyhow::anyhow!("Thiếu thư mục làm việc"))?
                                    .join("live"),
                            )?;
                            let mut current = LIVE_JOB
                                .lock()
                                .map_err(|_| anyhow::anyhow!("Không thể cập nhật đoạn giọng"))?;
                            let job = current
                                .as_mut()
                                .filter(|job| job.id == id)
                                .ok_or_else(|| anyhow::anyhow!("Video đang phát đã thay đổi"))?;
                            job.clips.push(clip);
                        }
                        Ok(())
                    }
                    fn live_generation_done(&self) {
                        dubora_core::tts_vieneu_turbo::set_dub_active(false);
                        if let Ok(mut current) = LIVE_JOB.lock()
                            && let Some(job) =
                                current.as_mut().filter(|job| job.job_id == self.job_id)
                        {
                            job.generation_done = true;
                        }
                    }
                    fn live_save_decision(&self) -> Option<bool> {
                        LIVE_JOB.lock().ok().and_then(|current| {
                            current
                                .as_ref()
                                .filter(|job| job.job_id == self.job_id)
                                .and_then(|job| job.decision)
                        })
                    }
                }

                let reporter = JobProgress {
                    app: app.clone(),
                    job_id: task_job_id.clone(),
                    live_enabled,
                };
                let options = DubOptions {
                    force: request.force,
                    force_tts: request.force_tts,
                    translate: request.translate,
                    natural_mode: request.natural_voice.then_some(request.natural_mode),
                    source_timing: request.source_timing,
                    pause_fit: DubOptions::default().pause_fit,
                    duck_original: request.duck_original,
                    loudness_normalize: request.loudness_normalize,
                    voiceover_eq: request.voiceover_eq,
                };

                let result = if request.targets.is_empty() {
                    create_dubs(&config, None, options, &reporter)
                        .await
                        .map(|_| ())
                } else {
                    let mut result = Ok(());
                    let mut failures = Vec::new();
                    for target in request.targets {
                        if reporter.is_cancelled() {
                            result = Err(anyhow::anyhow!("Dub job cancelled"));
                            break;
                        }
                        let video_result =
                            create_dubs(&config, Some(Path::new(&target)), options, &reporter)
                                .await;
                        if let Ok(outputs) = &video_result
                            && !outputs.is_empty()
                            && let Ok(mut current) = LIVE_JOB.lock()
                            && let Some(job) = current.as_mut().filter(|job| {
                                job.job_id == task_job_id
                                    && job.video == target
                                    && job.decision == Some(true)
                            })
                        {
                            job.output_saved = true;
                        }
                        // Keep the current preview until it ends or moves to the background.
                        wait_for_saved_live_viewer(&task_job_id, &target).await;
                        if DUB_CANCEL.load(Ordering::Acquire) {
                            result = Err(anyhow::anyhow!("Dub job cancelled"));
                            break;
                        }
                        if video_result.is_ok() && LIVE_STOP_CURRENT.swap(false, Ordering::AcqRel) {
                            reporter.event(ProgressEvent::new(
                                Stage::Skip,
                                &target,
                                format!("Đã dừng video {target}"),
                            ));
                            continue;
                        }
                        if let Err(error) = video_result {
                            let detail = format!("{error:#}");
                            if LIVE_STOP_CURRENT.swap(false, Ordering::AcqRel)
                                && !DUB_CANCEL.load(Ordering::Acquire)
                            {
                                reporter.event(ProgressEvent::new(
                                    Stage::Skip,
                                    &target,
                                    format!("Đã dừng video {target}"),
                                ));
                                continue;
                            }
                            if reporter.is_cancelled() || detail.contains("cancelled") {
                                result = Err(error);
                                break;
                            }
                            failures.push(format!("{target}: {detail}"));
                        }
                    }
                    if result.is_ok() && !failures.is_empty() {
                        result = Err(anyhow::anyhow!(
                            "Đã xử lý xong danh sách với {} video lỗi hoặc cần kiểm tra:\n- {}",
                            failures.len(),
                            failures.join("\n- ")
                        ));
                    }
                    result
                };

                let event = match result {
                    Ok(()) => ProgressEvent::new(Stage::Done, "", "Tác vụ lồng tiếng đã hoàn tất"),
                    Err(error) if format!("{error:#}").contains("cancelled") => {
                        ProgressEvent::new(Stage::Error, "", "Đã hủy tác vụ lồng tiếng".to_owned())
                    }
                    Err(error) => ProgressEvent::new(Stage::Error, "", format!("{error:#}")),
                };
                if event.stage == Stage::Error
                    && let Ok(mut current) = LIVE_JOB.lock()
                    && let Some(job) = current.as_mut().filter(|job| job.job_id == task_job_id)
                {
                    job.error = Some(event.message.clone());
                }
                dubora_core::tts_vieneu_turbo::set_dub_active(false);
                DUB_RUNNING.store(false, Ordering::Release);
                DUB_CANCEL.store(false, Ordering::Release);
                reporter.event(event);
            });
        });

    if let Err(error) = spawn_result {
        dubora_core::tts_vieneu_turbo::set_dub_active(false);
        DUB_RUNNING.store(false, Ordering::Release);
        DUB_CANCEL.store(false, Ordering::Release);
        return Err(format!("Không khởi chạy được job dub: {error}"));
    }

    Ok(job_id)
}

#[tauri::command]
pub fn cancel_dub() -> Result<(), String> {
    if !DUB_RUNNING.load(Ordering::Acquire) {
        return Err("Không có tác vụ lồng tiếng đang chạy".to_owned());
    }
    DUB_CANCEL.store(true, Ordering::Release);
    Ok(())
}

#[tauri::command]
pub async fn get_ffmpeg_status(app: AppHandle) -> FfmpegStatus {
    let resource_dir = app.path().resource_dir().ok();
    let ffmpeg = FfmpegPaths::resolve(resource_dir.as_deref());
    let path = ffmpeg.ffmpeg.display().to_string();
    match ffmpeg.verify() {
        Ok(()) => FfmpegStatus {
            ready: true,
            path,
            message: "FFmpeg đã sẵn sàng với rubberband".to_owned(),
        },
        Err(error) => FfmpegStatus {
            ready: false,
            path,
            message: format!("{error:#}"),
        },
    }
}

#[tauri::command]
pub fn open_path(path: PathBuf) -> Result<(), String> {
    // Normalize mixed / and \ from the webview so exists()/Explorer see a real path.
    let path = normalize_user_path(&path);
    if !path.exists() {
        return Err(format!("Không tìm thấy đường dẫn: {}", path.display()));
    }

    #[cfg(windows)]
    {
        open_in_explorer(&path)
    }
    #[cfg(not(windows))]
    {
        open_path_unix(&path)
    }
}

/// Collapse mixed separators from the UI into a clean OS path.
fn normalize_user_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    // Keep Windows drive prefix (D:) intact; rewrite all separators via Path components.
    let unified = raw.replace('\\', "/");
    let mut normalized = PathBuf::new();
    for component in Path::new(&unified).components() {
        normalized.push(component.as_os_str());
    }
    if normalized.exists() {
        normalized.canonicalize().unwrap_or(normalized)
    } else {
        normalized
    }
}

#[cfg(windows)]
fn open_in_explorer(path: &Path) -> Result<(), String> {
    // Prefer absolute Windows path with backslashes for Explorer.
    let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let display = absolute.to_string_lossy().replace('/', "\\");
    // Strip UNC long-path prefix \\?\ if present — Explorer dislikes it.
    let display = display
        .strip_prefix(r"\\?\")
        .unwrap_or(display.as_str())
        .to_owned();

    let mut command = std::process::Command::new("explorer.exe");
    if absolute.is_file() {
        // Open the parent folder and select the output file.
        // Two-arg form is more reliable with spaces than `/select,path` as one string.
        command.arg("/select,").arg(&display);
    } else {
        command.arg(&display);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Không thể mở Explorer: {error}"))
}

#[cfg(not(windows))]
fn open_path_unix(path: &Path) -> Result<(), String> {
    // Dev/fallback: open the folder (or parent of a file).
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Không thể mở đường dẫn: {error}"))
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("config.json"))
        .map_err(|error| error.to_string())
}

fn read_config(path: &Path) -> Result<AppConfig, String> {
    let _lock = lock_config(path)?;
    read_config_unlocked(path)
}

fn read_config_unlocked(path: &Path) -> Result<AppConfig, String> {
    match fs::read(path) {
        Ok(contents) => {
            let value: serde_json::Value = serde_json::from_slice(&contents)
                .map_err(|error| format!("Không thể đọc {}: {error}", path.display()))?;
            let legacy_steps = if value.get("vieneuSteps").is_none() {
                value
                    .get("korvaSteps")
                    .and_then(|steps| steps.as_u64())
                    .and_then(|steps| usize::try_from(steps).ok())
                    .filter(|steps| (8..=32).contains(steps))
            } else {
                None
            };
            let mut config: AppConfig = serde_json::from_value(value)
                .map_err(|error| format!("Không thể đọc {}: {error}", path.display()))?;
            if config.tts_provider == "korva" {
                config.tts_provider = "vieneu".to_owned();
                if let Some(steps) = legacy_steps {
                    config.vieneu_steps = steps;
                }
            }
            Ok(config)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(error) => Err(format!("Không thể đọc {}: {error}", path.display())),
    }
}

#[cfg(test)]
fn write_config(path: &Path, config: &AppConfig) -> Result<(), String> {
    let _lock = lock_config(path)?;
    write_config_unlocked(path, config)
}

fn write_config_if_current(
    path: &Path,
    expected: &AppConfig,
    config: &AppConfig,
) -> Result<(), String> {
    let _lock = lock_config(path)?;
    if read_config_unlocked(path)? != *expected {
        return Err("Thiết lập đã thay đổi ở cửa sổ khác. Hãy tải lại trước khi lưu.".to_owned());
    }
    write_config_unlocked(path, config)
}

fn lock_config(path: &Path) -> Result<fs::File, String> {
    fs::create_dir_all(path.parent().ok_or("Đường dẫn config không hợp lệ")?)
        .map_err(|error| format!("Không thể tạo thư mục config: {error}"))?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|error| format!("Không thể mở khóa config: {error}"))?;
    lock.lock()
        .map_err(|error| format!("Không thể khóa config: {error}"))?;
    Ok(lock)
}

fn write_config_unlocked(path: &Path, config: &AppConfig) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(config)
        .map_err(|error| format!("Không thể mã hóa config: {error}"))?;
    let temp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        NEXT_CONFIG_TEMP_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| format!("Không thể lưu config: {error}"))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(&contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| format!("Không thể lưu config: {error}"))
}

fn update_deleted_playlists(
    path: &Path,
    root: &str,
    paths: &[String],
) -> Result<AppConfig, String> {
    let _lock = lock_config(path)?;
    let mut config = read_config_unlocked(path)?;
    for playlist in &mut config.playlists {
        if playlist.project_root == root {
            playlist.video_paths.retain(|video| !paths.contains(video));
        }
    }
    write_config_unlocked(path, &config)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[tokio::test]
    async fn early_save_keeps_player_open_until_finished_or_closed() {
        DUB_CANCEL.store(false, Ordering::Release);
        LIVE_STOP_CURRENT.store(false, Ordering::Release);
        *LIVE_JOB.lock().unwrap() = Some(LiveJob {
            id: "live-test".into(),
            job_id: "job-test".into(),
            video: "one.mp4".into(),
            playback: VideoPlayback {
                video_path: "one.mp4".into(),
                cues: Vec::new(),
            },
            segments: Vec::new(),
            tts_dir: PathBuf::new(),
            ffmpeg: FfmpegPaths::resolve(None),
            ready: std::collections::HashSet::new(),
            clips: Vec::new(),
            generation_done: true,
            save_video: true,
            background: false,
            decision: Some(true),
            playback_ended: false,
            output_saved: true,
            error: None,
        });
        let mut wait = Box::pin(wait_for_saved_live_viewer("job-test", "one.mp4"));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), &mut wait)
                .await
                .is_err()
        );
        finish_live_playback("live-test".into()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), wait)
            .await
            .unwrap();

        LIVE_JOB.lock().unwrap().as_mut().unwrap().playback_ended = false;
        let mut wait = Box::pin(wait_for_saved_live_viewer("job-test", "one.mp4"));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), &mut wait)
                .await
                .is_err()
        );
        close_live_playback("live-test".into(), false).unwrap();
        assert!(!LIVE_STOP_CURRENT.load(Ordering::Acquire));
        tokio::time::timeout(std::time::Duration::from_secs(1), wait)
            .await
            .unwrap();

        LIVE_JOB.lock().unwrap().as_mut().unwrap().background = false;
        tokio::time::timeout(
            std::time::Duration::from_millis(150),
            wait_for_saved_live_viewer("job-test", "another.mp4"),
        )
        .await
        .unwrap();
        let mut wait = Box::pin(wait_for_saved_live_viewer("job-test", "one.mp4"));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), &mut wait)
                .await
                .is_err()
        );
        DUB_CANCEL.store(true, Ordering::Release);
        tokio::time::timeout(std::time::Duration::from_secs(1), wait)
            .await
            .unwrap();
        DUB_CANCEL.store(false, Ordering::Release);
        *LIVE_JOB.lock().unwrap() = None;
    }

    #[cfg(unix)]
    #[test]
    fn config_write_keeps_private_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-config-permissions-{unique}"));
        let path = directory.join("config.json");
        write_config(&path, &AppConfig::default()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write_config(&path, &AppConfig::default()).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn failed_config_write_restores_exact_original_filename() {
        if let Some(directory) = std::env::var_os("DUBORA_TEST_RENAME_DIR") {
            let directory = PathBuf::from(directory);
            let root = directory.join("project");
            let request = RenameVideoRequest {
                root: root.to_string_lossy().into_owned(),
                relative_path: " lesson.mp4".into(),
                new_stem: "new".into(),
            };
            assert!(
                rename_video_and_update_playlists(&directory.join("config.json"), &request)
                    .is_err()
            );
            assert!(root.join("assets/video/ lesson.mp4").is_file());
            assert!(root.join("assets/srt/ lesson.srt").is_file());
            assert!(!root.join("assets/video/lesson.mp4").exists());
            assert!(!root.join("assets/video/new.mp4").exists());
            return;
        }
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-rename-limit-{unique}"));
        let root = directory.join("project");
        fs::create_dir_all(root.join("assets/video")).unwrap();
        fs::create_dir_all(root.join("assets/srt")).unwrap();
        fs::write(root.join("assets/video/ lesson.mp4"), b"video").unwrap();
        fs::write(root.join("assets/srt/ lesson.srt"), b"srt").unwrap();
        let config = AppConfig {
            azure_key: "x".repeat(16_384),
            ..AppConfig::default()
        };
        write_config(&directory.join("config.json"), &config).unwrap();
        let name = std::thread::current().name().unwrap().to_owned();
        let status = std::process::Command::new("sh")
            .args([
                "-c",
                "trap '' XFSZ; ulimit -f 1; exec \"$1\" --exact \"$2\" --nocapture",
                "sh",
            ])
            .arg(std::env::current_exe().unwrap())
            .arg(name)
            .env("DUBORA_TEST_RENAME_DIR", &directory)
            .status()
            .unwrap();
        assert!(status.success());
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn failed_config_write_keeps_previous_contents() {
        if let Some(directory) = std::env::var_os("DUBORA_TEST_CONFIG_DIR") {
            let path = PathBuf::from(directory).join("config.json");
            let before = fs::read(&path).unwrap();
            let mut config = read_config(&path).unwrap();
            config.azure_key = "x".repeat(16_384);
            assert!(write_config(&path, &config).is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
            return;
        }
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-config-limit-{unique}"));
        let path = directory.join("config.json");
        write_config(&path, &AppConfig::default()).unwrap();
        let test_name = std::thread::current().name().unwrap().to_owned();
        let status = std::process::Command::new("sh")
            .args([
                "-c",
                "trap '' XFSZ; ulimit -f 1; exec \"$1\" --exact \"$2\" --nocapture",
                "sh",
            ])
            .arg(std::env::current_exe().unwrap())
            .arg(test_name)
            .env("DUBORA_TEST_CONFIG_DIR", &directory)
            .status()
            .unwrap();
        assert!(status.success());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rename_updates_only_matching_project_playlists_on_latest_config() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-rename-{unique}"));
        let root = directory.join("project-a");
        fs::create_dir_all(root.join("assets/video")).unwrap();
        fs::create_dir_all(root.join("assets/srt")).unwrap();
        fs::write(root.join("assets/video/old.mp4"), b"video").unwrap();
        fs::write(root.join("assets/srt/old.srt"), b"srt").unwrap();
        let root_text = root.to_string_lossy().into_owned();
        let path = directory.join("config.json");
        let config = AppConfig {
            project_root: "project-b".into(),
            playlists: vec![
                Playlist {
                    id: "a".into(),
                    project_root: root_text.clone(),
                    name: "A".into(),
                    video_paths: vec!["old.mp4".into()],
                },
                Playlist {
                    id: "b".into(),
                    project_root: "project-b".into(),
                    name: "B".into(),
                    video_paths: vec!["old.mp4".into()],
                },
            ],
            ..AppConfig::default()
        };
        write_config(&path, &config).unwrap();
        let result = rename_video_and_update_playlists(
            &path,
            &RenameVideoRequest {
                root: root_text,
                relative_path: "old.mp4".into(),
                new_stem: "new".into(),
            },
        )
        .unwrap();
        assert_eq!(result.project_root, "project-b");
        assert_eq!(result.playlists[0].video_paths, ["new.mp4"]);
        assert_eq!(result.playlists[1].video_paths, ["old.mp4"]);
        assert!(root.join("assets/video/new.mp4").is_file());
        assert!(root.join("assets/srt/new.srt").is_file());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn playlist_cleanup_reads_latest_config_under_lock() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-playlist-{unique}"));
        let path = directory.join("config.json");
        let mut config = AppConfig {
            project_root: "project-a".into(),
            playlists: vec![Playlist {
                id: "p".into(),
                project_root: "project-a".into(),
                name: "test".into(),
                video_paths: vec!["one.mp4".into(), "two.mp4".into()],
            }],
            ..AppConfig::default()
        };
        write_config(&path, &config).unwrap();
        let guard = lock_config(&path).unwrap();
        let worker_path = path.clone();
        let worker = std::thread::spawn(move || {
            update_deleted_playlists(&worker_path, "project-a", &["one.mp4".into()]).unwrap()
        });
        config.project_root = "project-b".into();
        config.azure_voice = "new-voice".into();
        write_config_unlocked(&path, &config).unwrap();
        drop(guard);
        let updated = worker.join().unwrap();
        assert_eq!(updated.project_root, "project-b");
        assert_eq!(updated.azure_voice, "new-voice");
        assert_eq!(updated.playlists[0].video_paths, ["two.mp4"]);
        assert_eq!(read_config(&path).unwrap(), updated);
        assert!(write_config_if_current(&path, &AppConfig::default(), &config).is_err());
        assert_eq!(read_config(&path).unwrap(), updated);
        write_config_if_current(&path, &updated, &config).unwrap();
        assert_eq!(read_config(&path).unwrap(), config);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn config_defaults_and_round_trips() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("dubora-app-{unique}"));
        let path = directory.join("config.json");
        assert_eq!(read_config(&path).unwrap(), AppConfig::default());
        assert_eq!(AppConfig::default().vieneu_turbo_batch_size, 8);
        assert!(!AppConfig::default().vieneu_turbo_keep_loaded);
        assert_eq!(AppConfig::default().vieneu_turbo_idle_minutes, 15);

        let config = AppConfig {
            project_root: "C:\\Videos".to_owned(),
            azure_key: "secret".to_owned(),
            azure_region: "southeastasia".to_owned(),
            azure_voice: AZURE_VOICE.to_owned(),
            azure_voice_style: "chat".to_owned(),
            tts_provider: "vieneu".to_owned(),
            vieneu_voice: "Mỹ Duyên".to_owned(),
            vieneu_steps: 24,
            vieneu_favorites: vec!["Mỹ Duyên".to_owned()],
            vieneu_turbo_voice: "Trúc Ly".to_owned(),
            vieneu_turbo_batch_size: 64,
            vieneu_turbo_favorites: vec!["Trúc Ly".to_owned()],
            vieneu_turbo_keep_loaded: true,
            vieneu_turbo_idle_minutes: 30,
            live_playback: true,
            gemini_keys: "key1,key2".to_owned(),
            ai_provider: "openai-compatible".to_owned(),
            gemini_model: "another-gemini".to_owned(),
            ai_base_url: "http://localhost:20128/v1".to_owned(),
            ai_model: "provider/model".to_owned(),
            ai_api_key: "router-key".to_owned(),
            playlists: Vec::new(),
        };
        write_config(&path, &config).unwrap();
        assert_eq!(read_config(&path).unwrap(), config);

        // Old configs without azureVoice still deserialize and get the default.
        let legacy = br#"{"projectRoot":"D:\\x","azureKey":"k","azureRegion":"eastus"}"#;
        let legacy_path = directory.join("legacy.json");
        fs::write(&legacy_path, legacy).unwrap();
        let loaded = read_config(&legacy_path).unwrap();
        assert!(!loaded.vieneu_turbo_keep_loaded);
        assert_eq!(loaded.vieneu_turbo_idle_minutes, 15);
        assert_eq!(loaded.azure_voice, AZURE_VOICE);
        assert!(loaded.azure_voice_style.is_empty());
        assert_eq!(loaded.ai_provider, "gemini");
        assert_eq!(loaded.tts_provider, "azure");
        assert_eq!(loaded.vieneu_turbo_batch_size, 8);
        fs::write(&legacy_path, br#"{"ttsProvider":"korva","korvaSteps":24}"#).unwrap();
        let migrated = read_config(&legacy_path).unwrap();
        assert_eq!(migrated.tts_provider, "vieneu");
        assert_eq!(migrated.vieneu_steps, 24);
        write_config(&legacy_path, &migrated).unwrap();
        assert_eq!(read_config(&legacy_path).unwrap().vieneu_steps, 24);
        fs::write(
            &legacy_path,
            br#"{"ttsProvider":"korva","korvaSteps":24,"vieneuSteps":8}"#,
        )
        .unwrap();
        assert_eq!(read_config(&legacy_path).unwrap().vieneu_steps, 8);
        assert!(!loaded.live_playback);
        assert_eq!(
            loaded.gemini_model,
            dubora_core::config::DEFAULT_GEMINI_MODEL
        );
        assert!(loaded.ai_api_key.is_empty());
        assert!(loaded.playlists.is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
}
