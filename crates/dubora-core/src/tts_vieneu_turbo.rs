use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    ffmpeg::FfmpegPaths,
    progress::{ProgressEvent, ProgressReporter, Stage},
    srt::{SrtSegment, parse_srt},
    tts_cache::{is_fresh_audio_file, tts_cache_key, write_tts_cache_key},
};

pub const REVISION: &str = concat!(
    "vieneu-3.8.5-model-61b85e3d937fbbacb387714180e8182823512523-",
    "codec-6aa02b01e445cc585582cf0ba480bc3ea6c8dd68-v1"
);
#[cfg(any(windows, test))]
const RUNTIME_VERSION: &str = "python-3.13.7-pytorch-2.8.0-cu128-vieneu-3.8.5-v1";
#[cfg(any(windows, test))]
const PYTHON_URL: &str = "https://www.python.org/ftp/python/3.13.7/python-3.13.7-embed-amd64.zip";
#[cfg(any(windows, test))]
const PYTHON_SHA256: &str = "f6cca216a359be84797cabb54149ce5e062afb16cc7567eb7fc51cacb2d86b65";
#[cfg(any(windows, test))]
const PYTHON_PATHS: &str = "python313.zip\n.\nLib\\site-packages\nimport site\n";
pub const VOICES: &[&str] = &[
    "Adam bựa",
    "Trúc Ly",
    "Thiện Minh",
    "Mai Anh",
    "Hải Đăng",
    "Thùy Dung",
    "Thiền Tâm Đức",
    "Ngọc Huyền",
    "Quang Sơn",
    "Ngọc Trân",
    "Minh Đức",
    "Phạm Tuyên",
    "Thái Sơn",
    "Xuân Vĩnh",
    "Thanh Bình",
    "Ngọc Linh",
    "Đoan Trang",
    "Thục Đoan",
    "Minh Triết",
    "Mỹ Duyên",
    "Quỳnh Anh",
    "Đức Trí",
    "Kim Thanh",
    "Adam",
    "Quốc Tuấn",
];
const WORKER: &str = include_str!("vieneu_turbo_worker.py");
const STARTUP_STALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug)]
pub struct TurboConfig {
    pub voice: String,
    pub batch_size: usize,
}

impl TurboConfig {
    pub fn validate(&self) -> Result<()> {
        if !VOICES.contains(&self.voice.as_str()) {
            bail!("Unknown VieNeu Turbo voice");
        }
        if !(8..=64).contains(&self.batch_size) {
            bail!("VieNeu Turbo batch size must be between 8 and 64");
        }
        Ok(())
    }
}

fn key(config: &TurboConfig, text: &str) -> String {
    tts_cache_key("vieneu-turbo", &config.voice, REVISION, text)
}

#[cfg(any(windows, test))]
async fn download(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    expected: &str,
    limit: u64,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<()> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};

    let request = client.get(url).send();
    tokio::pin!(request);
    let response = loop {
        tokio::select! {
            result = &mut request => break result?.error_for_status()?,
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if progress.is_cancelled() { bail!("Dub job cancelled"); }
            }
        }
    };
    let total = response.content_length().filter(|length| *length > 0);
    let mut body = response.bytes_stream();
    let mut file = File::create(path)?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut last_notice = std::time::Instant::now();
    loop {
        let chunk = tokio::select! {
            chunk = body.next() => Some(chunk),
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if progress.is_cancelled() { bail!("Dub job cancelled"); }
                None
            }
        };
        if let Some(chunk) = chunk {
            let Some(chunk) = chunk else { break };
            let chunk = chunk?;
            size += chunk.len() as u64;
            if size > limit {
                bail!("VieNeu Turbo runtime download is larger than expected");
            }
            hash.update(&chunk);
            file.write_all(&chunk)?;
        }
        if limit > 1_000_000_000 && last_notice.elapsed() >= Duration::from_secs(15) {
            let amount = match total {
                Some(total) => format!(
                    "{} / {} MiB ({}%)",
                    size / 1_048_576,
                    total / 1_048_576,
                    size * 100 / total
                ),
                None => format!("{} MiB", size / 1_048_576),
            };
            progress.event(ProgressEvent::new(
                Stage::Tts,
                video,
                format!("Đang tải PyTorch CUDA: {amount}"),
            ));
            last_notice = std::time::Instant::now();
        }
    }
    if format!("{:x}", hash.finalize()) != expected {
        bail!("VieNeu Turbo runtime download checksum mismatch");
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn install_command(
    command: &mut Command,
    log_path: &Path,
    message: &str,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<()> {
    let log = File::create(log_path)?;
    let mut child = ManagedChild(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()
            .context("Could not start VieNeu Turbo runtime setup")?,
    );
    let mut last_notice = std::time::Instant::now();
    loop {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        if let Some(status) = child.0.try_wait()? {
            if !status.success() {
                bail!("{message}: {}", log_tail(log_path));
            }
            return Ok(());
        }
        if last_notice.elapsed() >= Duration::from_secs(20) {
            progress.event(ProgressEvent::new(Stage::Tts, video, message));
            last_notice = std::time::Instant::now();
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(any(windows, test))]
async fn install_runtime(
    root: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<PathBuf> {
    use std::sync::OnceLock;

    if progress.is_cancelled() {
        bail!("Dub job cancelled");
    }
    static INSTALL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _guard = INSTALL_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    if progress.is_cancelled() {
        bail!("Dub job cancelled");
    }
    let models = root.join("work").join(".models");
    let runtime = models.join("vieneu-turbo-python-3.13.7-v1");
    let python = runtime.join("python.exe");
    if fs::read_to_string(runtime.join(".ready")).is_ok_and(|value| value == RUNTIME_VERSION)
        && python.is_file()
    {
        return Ok(python);
    }
    if runtime.exists() {
        fs::remove_dir_all(&runtime).with_context(|| {
            format!(
                "VieNeu Turbo runtime is incomplete at {}. Please move it aside before retrying.",
                runtime.display()
            )
        })?;
    }
    fs::create_dir_all(&runtime)?;
    let base = runtime.as_path();
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(3600))
        .build()?;
    progress.event(ProgressEvent::new(
        Stage::Tts,
        video,
        "Đang chuẩn bị Python cho VieNeu Turbo.",
    ));
    let python_zip = base.join("python.zip");
    download(
        &client,
        PYTHON_URL,
        &python_zip,
        PYTHON_SHA256,
        40_000_000,
        video,
        progress,
    )
    .await?;
    zip::ZipArchive::new(File::open(&python_zip)?)?.extract(base)?;
    let _ = fs::remove_file(&python_zip);
    let site = base.join("Lib").join("site-packages");
    fs::create_dir_all(&site)?;
    fs::write(base.join("python313._pth"), PYTHON_PATHS)?;
    let pip_whl = base.join("pip.whl");
    download(
        &client,
        "https://files.pythonhosted.org/packages/b7/3f/945ef7ab14dc4f9d7f40288d2df998d1837ee0888ec3659c813487572faa/pip-25.2-py3-none-any.whl",
        &pip_whl,
        "6d67a2b4e7f14d8b31b8b52648866fa717f45a1eb70e83002f4331d07e953717",
        10_000_000,
        video,
        progress,
    ).await?;
    zip::ZipArchive::new(File::open(&pip_whl)?)?.extract(&site)?;
    let _ = fs::remove_file(&pip_whl);
    let exe = base.join("python.exe");
    let log = base.join("install.log");
    let message = "Đang tải PyTorch CUDA cho VieNeu Turbo; lần đầu có thể mất nhiều phút.";
    progress.event(ProgressEvent::new(Stage::Tts, video, message));
    let torch_whl = base.join("torch-2.8.0+cu128-cp313-cp313-win_amd64.whl");
    download(
        &client,
        "https://download.pytorch.org/whl/cu128/torch-2.8.0%2Bcu128-cp313-cp313-win_amd64.whl?download=1",
        &torch_whl,
        "9e20646802b7fc295c1f8b45fefcfc9fb2e4ec9cbe8593443cd2b9cc307c8405",
        4_000_000_000,
        video,
        progress,
    ).await?;
    let message = "Đang cài PyTorch CUDA cho VieNeu Turbo.";
    progress.event(ProgressEvent::new(Stage::Tts, video, message));
    let mut torch = python_command(&exe);
    torch
        .args([
            "-m",
            "pip",
            "--isolated",
            "install",
            "--no-cache-dir",
            "--only-binary=:all:",
            "--disable-pip-version-check",
            "--no-warn-script-location",
            "--index-url",
            "https://download.pytorch.org/whl/cu128",
        ])
        .arg(&torch_whl)
        .arg("torchaudio==2.8.0+cu128");
    install_command(&mut torch, &log, message, video, progress)?;
    let _ = fs::remove_file(&torch_whl);
    let message = "Đang cài các thành phần VieNeu Turbo.";
    progress.event(ProgressEvent::new(Stage::Tts, video, message));
    let mut sdk = python_command(&exe);
    sdk.args([
        "-m",
        "pip",
        "--isolated",
        "install",
        "--no-cache-dir",
        "--only-binary=:all:",
        "--disable-pip-version-check",
        "--no-warn-script-location",
        "vieneu==3.8.5",
        "transformers==4.57.6",
    ]);
    install_command(&mut sdk, &log, message, video, progress)?;
    fs::write(base.join(".ready"), RUNTIME_VERSION)?;
    Ok(python)
}

#[cfg(windows)]
async fn ensure_runtime(
    root: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<PathBuf> {
    install_runtime(root, video, progress).await
}

#[cfg(not(windows))]
async fn ensure_runtime(_: &Path, _: &str, _: &dyn ProgressReporter) -> Result<PathBuf> {
    bail!("VieNeu Turbo CUDA is available on Windows only")
}

struct ManagedChild(Child);

impl Drop for ManagedChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn kill_worker_with_parent(child: &Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error()).context("Could not create VieNeu Turbo job");
    }
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    };
    if configured == 0 {
        return Err(std::io::Error::last_os_error())
            .context("Could not configure VieNeu Turbo job");
    }
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        return Err(std::io::Error::last_os_error())
            .context("Could not attach VieNeu Turbo worker");
    }
    Ok(job)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WarmSettings {
    root: PathBuf,
    batch_size: usize,
    idle_minutes: u64,
}

struct WarmControl {
    settings: Option<WarmSettings>,
    busy: bool,
    idle_since: Instant,
    status: String,
    message: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurboWarmStatus {
    pub status: String,
    pub message: String,
}

fn warm_control() -> &'static Mutex<WarmControl> {
    static CONTROL: OnceLock<Mutex<WarmControl>> = OnceLock::new();
    CONTROL.get_or_init(|| {
        Mutex::new(WarmControl {
            settings: None,
            busy: false,
            idle_since: Instant::now(),
            status: "off".into(),
            message: String::new(),
        })
    })
}

fn warm_worker() -> &'static Mutex<Option<WarmWorker>> {
    static WORKER: OnceLock<Mutex<Option<WarmWorker>>> = OnceLock::new();
    WORKER.get_or_init(|| Mutex::new(None))
}

struct WarmWorker {
    child: ManagedChild,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    stdin: ChildStdin,
    receiver: mpsc::Receiver<std::io::Result<String>>,
    directory: tempfile::TempDir,
    repair_directory: tempfile::TempDir,
    root: PathBuf,
    batch_size: usize,
}

fn repair_directory(root: &Path) -> Result<tempfile::TempDir> {
    let cache = root.join("work/.models/vieneu-turbo-hub");
    fs::create_dir_all(&cache)?;
    Ok(tempfile::Builder::new()
        .prefix(".dubora-repair-")
        .tempdir_in(cache)?)
}

fn incomplete_downloads(root: &Path, repair: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let cache = root.join("work/.models/vieneu-turbo-hub");
    let mut files = Vec::new();
    for location in [cache.as_path(), repair] {
        for repo in [
            "models--pnnbao-ump--VieNeu-TTS-v3-Turbo",
            "models--OpenMOSS-Team--MOSS-Audio-Tokenizer-Nano",
        ] {
            if let Ok(entries) = fs::read_dir(location.join(repo).join("blobs")) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_some_and(|ext| ext == "incomplete")
                        && let Ok(metadata) = File::open(&path).and_then(|file| file.metadata())
                    {
                        files.push((path, metadata.len(), metadata.modified().ok()));
                    }
                }
            }
        }
    }
    files.sort();
    files
}

fn wait_for_worker_ready(
    receiver: &mpsc::Receiver<std::io::Result<String>>,
    root: &Path,
    repair: &Path,
    log: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
    stall_timeout: Duration,
) -> Result<()> {
    let mut last_activity = Instant::now();
    let mut last_check = Instant::now();
    let mut downloads = incomplete_downloads(root, repair);
    loop {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        if last_check.elapsed() >= Duration::from_secs(1) {
            let current = incomplete_downloads(root, repair);
            if current != downloads {
                downloads = current;
                last_activity = Instant::now();
            }
            last_check = Instant::now();
        }
        if last_activity.elapsed() >= stall_timeout {
            bail!(
                "VieNeu Turbo không tiến triển trong {} giây khi nạp model. {}",
                stall_timeout.as_secs(),
                log_tail(log)
            );
        }
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                let event: serde_json::Value =
                    serde_json::from_str(&line?).context("Invalid VieNeu Turbo worker response")?;
                if let Some(message) = event.get("status").and_then(|status| status.as_str()) {
                    progress.event(ProgressEvent::new(Stage::Tts, video, message));
                    last_activity = Instant::now();
                } else if event.get("ready").and_then(|value| value.as_bool()) == Some(true) {
                    return Ok(());
                } else {
                    bail!("Invalid VieNeu Turbo startup response");
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                bail!("VieNeu Turbo failed: {}", log_tail(log));
            }
        }
    }
}

impl WarmWorker {
    fn start(
        python: &Path,
        settings: &WarmSettings,
        worker: &str,
        video: &str,
        progress: &dyn ProgressReporter,
        stall_timeout: Duration,
    ) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let repair_directory = repair_directory(&settings.root)?;
        let script = directory.path().join("worker.py");
        let manifest = directory.path().join("model.json");
        let log = File::create(directory.path().join("worker.log"))?;
        fs::write(&script, worker)?;
        fs::write(
            &manifest,
            serde_json::to_vec(&serde_json::json!({
                "batch_size": settings.batch_size,
                "model_cache": settings.root.join("work/.models/vieneu-turbo-hub"),
                "repair_dir": repair_directory.path(),
            }))?,
        )?;
        let mut child = ManagedChild(
            python_command(python)
                .args(["-X", "utf8", "-u"])
                .arg(&script)
                .arg("--persistent")
                .arg(&manifest)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::from(log))
                .spawn()
                .context("Could not start VieNeu Turbo")?,
        );
        #[cfg(windows)]
        let job = kill_worker_with_parent(&child.0)?;
        let stdin = child.0.stdin.take().context("Missing VieNeu Turbo input")?;
        let stdout = child
            .0
            .stdout
            .take()
            .context("Missing VieNeu Turbo output")?;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let result = Self {
            child,
            #[cfg(windows)]
            _job: job,
            stdin,
            receiver,
            directory,
            repair_directory,
            root: settings.root.clone(),
            batch_size: settings.batch_size,
        };
        wait_for_worker_ready(
            &result.receiver,
            &result.root,
            result.repair_directory.path(),
            &result.directory.path().join("worker.log"),
            video,
            progress,
            stall_timeout,
        )?;
        Ok(result)
    }
}

struct PreloadProgress(WarmSettings);

impl ProgressReporter for PreloadProgress {
    fn event(&self, event: ProgressEvent) {
        if let Ok(mut state) = warm_control().lock()
            && state.settings.as_ref() == Some(&self.0)
        {
            state.message = event.message;
        }
    }

    fn is_cancelled(&self) -> bool {
        warm_control()
            .lock()
            .map_or(true, |state| state.settings.as_ref() != Some(&self.0))
    }
}

fn lock_warm_worker(
    progress: &dyn ProgressReporter,
) -> Result<std::sync::MutexGuard<'static, Option<WarmWorker>>> {
    loop {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        match warm_worker().try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(200))
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                bail!("VieNeu Turbo worker lock is unavailable")
            }
        }
    }
}

fn prepare_warm_worker<'a>(
    pool: &'a mut Option<WarmWorker>,
    python: &Path,
    settings: &WarmSettings,
    video: &str,
    progress: &dyn ProgressReporter,
) -> Result<&'a mut WarmWorker> {
    if progress.is_cancelled() {
        bail!("Dub job cancelled");
    }
    if let Some(worker) = pool.as_mut()
        && (worker.root != settings.root
            || worker.batch_size != settings.batch_size
            || worker.child.0.try_wait()?.is_some())
    {
        *pool = None;
    }
    if pool.is_none() {
        if let Ok(mut state) = warm_control().lock()
            && state.settings.as_ref() == Some(settings)
        {
            state.status = "loading".into();
            state.message =
                "Đang tải hoặc nạp model VieNeu Turbo vào GPU; lần đầu có thể mất nhiều phút."
                    .into();
        }
        *pool = Some(WarmWorker::start(
            python,
            settings,
            WORKER,
            video,
            progress,
            STARTUP_STALL_TIMEOUT,
        )?);
    }
    if let Ok(mut state) = warm_control().lock()
        && state.settings.as_ref() == Some(settings)
    {
        state.idle_since = Instant::now();
        state.status = "ready".into();
        state.message = "VieNeu Turbo đã sẵn sàng.".into();
    }
    Ok(pool.as_mut().expect("worker was initialized"))
}

fn expire_idle_worker(pool: &mut Option<WarmWorker>, state: &mut WarmControl) {
    if !state.busy && pool.is_some() {
        let expired = state.settings.as_ref().is_none_or(|settings| {
            state.idle_since.elapsed() >= Duration::from_secs(settings.idle_minutes * 60)
        });
        if expired {
            *pool = None;
            state.status = if state.settings.is_some() {
                "idle"
            } else {
                "off"
            }
            .into();
            state.message = if state.settings.is_some() {
                "Đã giải phóng model do không sử dụng."
            } else {
                ""
            }
            .into();
        }
    }
}

/// Configure model preloading for the desktop process. `None` disables it.
pub fn configure_keep_loaded(
    root: Option<PathBuf>,
    batch_size: usize,
    idle_minutes: u64,
) -> Result<()> {
    if root.is_some() && (!(8..=64).contains(&batch_size) || !(5..=60).contains(&idle_minutes)) {
        bail!("VieNeu Turbo batch size or idle timeout is invalid");
    }
    let settings = root.map(|root| WarmSettings {
        root,
        batch_size,
        idle_minutes,
    });
    {
        let mut state = warm_control()
            .lock()
            .map_err(|_| anyhow::anyhow!("VieNeu Turbo state is unavailable"))?;
        if state.settings == settings {
            return Ok(());
        }
        state.settings = settings.clone();
        state.idle_since = Instant::now();
        state.status = if settings.is_some() { "loading" } else { "off" }.into();
        state.message = if settings.is_some() {
            "Đang chuẩn bị VieNeu Turbo."
        } else {
            ""
        }
        .into();
    }
    static TIMER: OnceLock<()> = OnceLock::new();
    TIMER.get_or_init(|| {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let Ok(mut pool) = warm_worker().try_lock() else {
                    continue;
                };
                let Ok(mut state) = warm_control().lock() else {
                    continue;
                };
                expire_idle_worker(&mut pool, &mut state);
            }
        });
    });
    if let Some(settings) = settings {
        std::thread::spawn(move || {
            let progress = PreloadProgress(settings.clone());
            let result = (|| -> Result<()> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                let python = runtime.block_on(ensure_runtime(&settings.root, "", &progress))?;
                progress.event(ProgressEvent::new(
                    Stage::Tts,
                    "",
                    "Đang tải hoặc nạp model VieNeu Turbo vào GPU; lần đầu có thể mất nhiều phút.",
                ));
                let mut pool = lock_warm_worker(&progress)?;
                prepare_warm_worker(&mut pool, &python, &settings, "", &progress)?;
                Ok(())
            })();
            if let Err(error) = result
                && let Ok(mut state) = warm_control().lock()
                && state.settings.as_ref() == Some(&settings)
            {
                state.status = "error".into();
                state.message = format!("Không thể nạp VieNeu Turbo: {error:#}");
            }
        });
    }
    Ok(())
}

pub fn set_dub_active(active: bool) {
    if let Ok(mut state) = warm_control().lock() {
        state.busy = active;
        if !active {
            state.idle_since = Instant::now();
        }
    }
}

pub fn shutdown_keep_loaded() {
    if let Ok(mut state) = warm_control().lock() {
        state.settings = None;
        state.busy = false;
    }
    if let Ok(mut pool) = warm_worker().lock() {
        *pool = None;
    }
}

pub fn turbo_warm_status() -> TurboWarmStatus {
    if let Ok(mut pool) = warm_worker().try_lock()
        && pool
            .as_mut()
            .is_some_and(|worker| worker.child.0.try_wait().ok().flatten().is_some())
    {
        *pool = None;
        if let Ok(mut state) = warm_control().lock()
            && state.settings.is_some()
        {
            state.status = "error".into();
            state.message = "VieNeu Turbo đã dừng; model sẽ được nạp lại khi cần.".into();
        }
    }
    warm_control()
        .lock()
        .map(|state| TurboWarmStatus {
            status: state.status.clone(),
            message: state.message.clone(),
        })
        .unwrap_or(TurboWarmStatus {
            status: "error".into(),
            message: "Không thể đọc trạng thái VieNeu Turbo.".into(),
        })
}

fn python_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.arg("-I");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(not(windows))]
    {
        command
    }
}

fn log_tail(path: &Path) -> String {
    let mut bytes = Vec::new();
    if let Ok(mut file) = File::open(path) {
        let _ = file.read_to_end(&mut bytes);
    }
    let tail = &bytes[bytes.len().saturating_sub(3000)..];
    String::from_utf8_lossy(tail).trim().to_owned()
}

#[derive(Deserialize)]
struct ReadySegment {
    ordinal: usize,
}

fn run_worker(
    config: &TurboConfig,
    root: &Path,
    ffmpeg: &FfmpegPaths,
    output: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
    missing: &[SrtSegment],
    python: &Path,
    worker: &str,
) -> Result<()> {
    let staging = tempfile::Builder::new()
        .prefix("turbo-job-")
        .tempdir_in(output)?;
    let base = staging.path();
    let repair_directory = repair_directory(root)?;
    let manifest = base.join("job.json");
    let script = base.join("worker.py");
    let log_path = base.join("worker.log");
    let segments: Vec<_> = missing
        .iter()
        .enumerate()
        .map(|(ordinal, segment)| serde_json::json!({"ordinal": ordinal, "text": segment.text}))
        .collect();
    fs::write(
        &manifest,
        serde_json::to_vec(&serde_json::json!({
            "voice": config.voice,
            "batch_size": config.batch_size,
            "model_cache": root.join("work").join(".models").join("vieneu-turbo-hub"),
            "repair_dir": repair_directory.path(),
            "segments": segments,
        }))?,
    )?;

    let settings = warm_control()
        .lock()
        .ok()
        .and_then(|state| state.settings.clone())
        .filter(|settings| settings.root == root && settings.batch_size == config.batch_size);
    if let Some(settings) = settings {
        let mut pool = lock_warm_worker(progress)?;
        let result = (|| -> Result<()> {
            let warm = prepare_warm_worker(&mut pool, python, &settings, video, progress)?;
            serde_json::to_writer(
                &mut warm.stdin,
                &serde_json::json!({
                    "manifest": manifest, "output": base,
                }),
            )?;
            writeln!(warm.stdin)?;
            warm.stdin.flush()?;
            let count = consume_segments(
                config,
                ffmpeg,
                output,
                video,
                progress,
                missing,
                base,
                &warm.receiver,
                true,
            )
            .with_context(|| {
                format!(
                    "VieNeu Turbo worker: {}",
                    log_tail(&warm.directory.path().join("worker.log"))
                )
            })?;
            if count != missing.len() {
                bail!("VieNeu Turbo did not generate every subtitle segment");
            }
            Ok(())
        })();
        if result.is_err() {
            *pool = None;
            let cancelled = progress.is_cancelled();
            if let Ok(mut state) = warm_control().lock() {
                if state.settings.is_none() {
                    state.status = "off".into();
                    state.message.clear();
                } else if cancelled {
                    state.status = "idle".into();
                    state.message = "Đã dừng VieNeu Turbo; model sẽ được nạp lại khi cần.".into();
                } else {
                    state.status = "error".into();
                    state.message = "VieNeu Turbo đã dừng; sẽ nạp lại khi cần.".into();
                }
            }
        }
        return result;
    }

    let mut inactive_pool = lock_warm_worker(progress)?;
    *inactive_pool = None;
    let result = (|| -> Result<()> {
        fs::write(&script, worker)?;
        let log = File::create(&log_path)?;
        let mut child = ManagedChild(
            python_command(python)
                .args(["-X", "utf8", "-u"])
                .arg(&script)
                .arg(&manifest)
                .arg(base)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::from(log))
                .spawn()
                .context("Could not start VieNeu Turbo")?,
        );
        #[cfg(windows)]
        let _job = kill_worker_with_parent(&child.0)?;
        let stdout = child
            .0
            .stdout
            .take()
            .context("Missing VieNeu Turbo output")?;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        wait_for_worker_ready(
            &receiver,
            root,
            repair_directory.path(),
            &log_path,
            video,
            progress,
            STARTUP_STALL_TIMEOUT,
        )?;
        let count = consume_segments(
            config, ffmpeg, output, video, progress, missing, base, &receiver, false,
        )?;
        let status = child.0.wait()?;
        if !status.success() {
            bail!("VieNeu Turbo failed: {}", log_tail(&log_path));
        }
        if count != missing.len() {
            bail!("VieNeu Turbo did not generate every subtitle segment");
        }
        Ok(())
    })();
    drop(repair_directory);
    drop(staging);
    drop(inactive_pool);
    result
}

fn consume_segments(
    config: &TurboConfig,
    ffmpeg: &FfmpegPaths,
    output: &Path,
    video: &str,
    progress: &dyn ProgressReporter,
    missing: &[SrtSegment],
    base: &Path,
    receiver: &mpsc::Receiver<std::io::Result<String>>,
    persistent: bool,
) -> Result<usize> {
    let mut completed = HashSet::new();
    loop {
        if progress.is_cancelled() {
            bail!("Dub job cancelled");
        }
        match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                let line = line?;
                let event: serde_json::Value =
                    serde_json::from_str(&line).context("Invalid VieNeu Turbo worker response")?;
                if let Some(message) = event.get("status").and_then(|status| status.as_str()) {
                    progress.event(ProgressEvent::new(Stage::Tts, video, message));
                    continue;
                }
                if persistent && event["done"] == true {
                    break;
                }
                let ready: ReadySegment = serde_json::from_value(event)
                    .context("Invalid VieNeu Turbo worker response")?;
                let segment = missing
                    .get(ready.ordinal)
                    .context("Unexpected VieNeu Turbo segment")?;
                if !completed.insert(ready.ordinal) {
                    bail!("Duplicate VieNeu Turbo segment");
                }
                let wav = base.join(format!("{}.wav", ready.ordinal));
                let target = output.join(format!("seg_{}.mp3", segment.index));
                let encoded = tempfile::Builder::new()
                    .suffix(".mp3")
                    .tempfile_in(output)?;
                let mut command = ffmpeg.ffmpeg_command();
                command
                    .args(["-y", "-i"])
                    .arg(&wav)
                    .args(["-vn", "-codec:a", "libmp3lame", "-q:a", "2", "-f", "mp3"])
                    .arg(encoded.path());
                ffmpeg.checked(&mut command, "encode VieNeu Turbo audio")?;
                if !ffmpeg.is_valid_audio(encoded.path()) {
                    bail!("Invalid VieNeu Turbo audio");
                }
                if progress.is_cancelled() {
                    bail!("Dub job cancelled");
                }
                encoded.persist(&target).map_err(|error| error.error)?;
                write_tts_cache_key(&target, &key(config, &segment.text))?;
                let _ = fs::remove_file(&wav);
                progress.live_segment_ready(segment.index)?;
                progress.event(
                    ProgressEvent::new(
                        Stage::Tts,
                        video,
                        format!(
                            "Generated {}/{} with VieNeu Turbo",
                            completed.len(),
                            missing.len()
                        ),
                    )
                    .progress(completed.len(), missing.len()),
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) if persistent => {
                bail!("VieNeu Turbo worker stopped unexpectedly")
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(completed.len())
}

pub async fn generate_all_tts(
    config: &TurboConfig,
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
    let mut indexes = HashSet::new();
    let mut missing = Vec::new();
    for segment in segments {
        if !indexes.insert(segment.index) {
            bail!("Duplicate subtitle index {}", segment.index);
        }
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
    let python = ensure_runtime(root, video, progress).await?;
    progress.event(ProgressEvent::new(
        Stage::Tts,
        video,
        "Đang tải model VieNeu Turbo và tạo giọng.",
    ));
    run_worker(
        config, root, ffmpeg, output, video, progress, &missing, &python, WORKER,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::NoopProgress;

    fn pool_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn closing_job_terminates_worker() -> Result<()> {
        let mut child = ManagedChild(
            python_command(Path::new("python"))
                .args(["-c", "import time; time.sleep(30)"])
                .spawn()?,
        );
        let job = kill_worker_with_parent(&child.0)?;
        drop(job);
        let start = Instant::now();
        loop {
            if child.0.try_wait()?.is_some() {
                break;
            }
            if start.elapsed() >= Duration::from_secs(5) {
                bail!("Worker did not exit after its job handle closed");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    #[test]
    fn python_ignores_user_packages_and_pythonpath() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let python = if cfg!(windows) { "python" } else { "python3" };
        let user_base = directory.path().join("user");
        let user_site = Command::new(python)
            .env("PYTHONUSERBASE", &user_base)
            .args(["-c", "import site; print(site.getusersitepackages())"])
            .output()?;
        assert!(user_site.status.success());
        let user_site = PathBuf::from(String::from_utf8(user_site.stdout)?.trim());
        fs::create_dir_all(&user_site)?;
        fs::write(user_site.join("dubora_user_probe.py"), "")?;
        let injected_path = directory.path().join("pythonpath");
        fs::create_dir_all(&injected_path)?;
        fs::write(injected_path.join("dubora_path_probe.py"), "")?;
        let unisolated = Command::new(python)
            .env("PYTHONUSERBASE", &user_base)
            .env("PYTHONPATH", &injected_path)
            .env_remove("PYTHONNOUSERSITE")
            .args(["-c", "import dubora_user_probe, dubora_path_probe"])
            .output()?;
        assert!(
            unisolated.status.success(),
            "{}",
            String::from_utf8_lossy(&unisolated.stderr)
        );
        let probe = "import importlib.util, sys; assert sys.flags.no_user_site; assert importlib.util.find_spec('dubora_user_probe') is None; assert importlib.util.find_spec('dubora_path_probe') is None";
        let output = python_command(Path::new(python))
            .env("PYTHONUSERBASE", &user_base)
            .env("PYTHONPATH", &injected_path)
            .args(["-c", probe])
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn embedded_python_ignores_user_packages() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let base = directory.path().join("runtime");
        fs::create_dir_all(&base)?;
        let archive = directory.path().join("python.zip");
        download(
            &reqwest::Client::new(),
            PYTHON_URL,
            &archive,
            PYTHON_SHA256,
            40_000_000,
            "test",
            &NoopProgress,
        )
        .await?;
        zip::ZipArchive::new(File::open(archive)?)?.extract(&base)?;
        let site = base.join("Lib").join("site-packages");
        fs::create_dir_all(&site)?;
        fs::write(base.join("python313._pth"), PYTHON_PATHS)?;
        fs::write(site.join("dubora_local_probe.py"), "")?;

        let appdata = directory.path().join("appdata");
        let user_site = appdata
            .join("Python")
            .join("Python313")
            .join("site-packages");
        fs::create_dir_all(&user_site)?;
        fs::write(
            user_site.join("torchvision.py"),
            "raise RuntimeError('user package loaded')",
        )?;
        let python = base.join("python.exe");
        let unisolated = Command::new(&python)
            .env("APPDATA", &appdata)
            .env_remove("PYTHONUSERBASE")
            .args(["-c", "import torchvision"])
            .output()?;
        assert!(!unisolated.status.success());
        assert!(String::from_utf8_lossy(&unisolated.stderr).contains("user package loaded"));
        let isolated = python_command(&python)
            .env("APPDATA", &appdata)
            .env_remove("PYTHONUSERBASE")
            .args(["-c", "import importlib.util, sys, dubora_local_probe; assert sys.flags.no_user_site; assert importlib.util.find_spec('torchvision') is None"])
            .output()?;
        assert!(
            isolated.status.success(),
            "{}",
            String::from_utf8_lossy(&isolated.stderr)
        );
        Ok(())
    }

    #[tokio::test]
    async fn completed_runtime_is_reused() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let runtime = directory
            .path()
            .join("work/.models/vieneu-turbo-python-3.13.7-v1");
        fs::create_dir_all(&runtime)?;
        fs::write(runtime.join(".ready"), RUNTIME_VERSION)?;
        fs::write(runtime.join("python.exe"), b"existing")?;
        assert_eq!(
            install_runtime(directory.path(), "test", &NoopProgress).await?,
            runtime.join("python.exe")
        );
        assert_eq!(fs::read(runtime.join("python.exe"))?, b"existing");
        Ok(())
    }

    #[test]
    fn stalled_preload_stops_and_reports_worker_log() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let python = if cfg!(windows) { "python" } else { "python3" };
        let settings = WarmSettings {
            root: directory.path().to_path_buf(),
            batch_size: 8,
            idle_minutes: 15,
        };
        let worker = r#"
import json, pathlib, sys, time
config = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding='utf-8'))
(pathlib.Path(config['repair_dir']) / 'partial').write_bytes(b'incomplete')
print('model load stuck', file=sys.stderr, flush=True)
time.sleep(30)
"#;
        let start = Instant::now();
        let error = match WarmWorker::start(
            Path::new(python),
            &settings,
            worker,
            "test",
            &NoopProgress,
            Duration::from_secs(1),
        ) {
            Ok(_) => panic!("stalled worker unexpectedly became ready"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("không tiến triển"));
        assert!(error.to_string().contains("model load stuck"));
        assert!(start.elapsed() < Duration::from_secs(10));
        let cache = directory.path().join("work/.models/vieneu-turbo-hub");
        assert_eq!(fs::read_dir(cache)?.count(), 0);
        Ok(())
    }

    #[test]
    fn closed_worker_output_cannot_block_preload() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let python = if cfg!(windows) { "python" } else { "python3" };
        let settings = WarmSettings {
            root: directory.path().to_path_buf(),
            batch_size: 8,
            idle_minutes: 15,
        };
        let worker = "import os, sys, time\nos.close(sys.stdout.fileno())\ntime.sleep(30)";
        let start = Instant::now();
        assert!(
            WarmWorker::start(
                Path::new(python),
                &settings,
                worker,
                "test",
                &NoopProgress,
                Duration::from_secs(1),
            )
            .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(10));
        Ok(())
    }

    #[test]
    fn cancelled_startup_removes_only_its_repair_directory() -> Result<()> {
        let _test_guard = pool_test_lock();
        use std::sync::atomic::{AtomicBool, Ordering};
        struct CancelOnDownload(AtomicBool);
        impl ProgressReporter for CancelOnDownload {
            fn event(&self, event: ProgressEvent) {
                if event.message == "Downloading test file" {
                    self.0.store(true, Ordering::Release);
                }
            }
            fn is_cancelled(&self) -> bool {
                self.0.load(Ordering::Acquire)
            }
        }
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let output = root.join("tts");
        fs::create_dir_all(&output)?;
        let cache = root.join("work/.models/vieneu-turbo-hub");
        let untouched = cache.join(".dubora-repair-untouched");
        fs::create_dir_all(&untouched)?;
        fs::write(untouched.join("keep"), b"user data")?;
        let python = if cfg!(windows) { "python" } else { "python3" };
        let worker = r#"
import json, pathlib, sys, time
job = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'))
(pathlib.Path(job['repair_dir']) / 'partial').write_bytes(b'incomplete')
print(json.dumps({'status': 'Downloading test file'}), flush=True)
time.sleep(30)
"#;
        let config = TurboConfig {
            voice: "Hải Đăng".into(),
            batch_size: 8,
        };
        let segments = [SrtSegment {
            index: 1,
            start: "".into(),
            end: "".into(),
            text: "test".into(),
        }];
        let error = run_worker(
            &config,
            root,
            &FfmpegPaths::resolve(None),
            &output,
            "test",
            &CancelOnDownload(AtomicBool::new(false)),
            &segments,
            Path::new(python),
            worker,
        )
        .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert_eq!(fs::read(untouched.join("keep"))?, b"user data");
        assert_eq!(fs::read_dir(&cache)?.count(), 1);
        Ok(())
    }

    #[test]
    fn growing_download_keeps_preload_alive() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let python = if cfg!(windows) { "python" } else { "python3" };
        let settings = WarmSettings {
            root: directory.path().to_path_buf(),
            batch_size: 8,
            idle_minutes: 15,
        };
        let worker = r#"
import json, pathlib, sys, time
config = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding='utf-8'))
paths = [pathlib.Path(config[key]) / 'models--pnnbao-ump--VieNeu-TTS-v3-Turbo' / 'blobs' / 'test.incomplete'
         for key in ('model_cache', 'repair_dir')]
print(json.dumps({'status': 'Downloading model'}), flush=True)
for path in paths:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('wb', buffering=0) as download:
        for i in range(3):
            download.write(b'x')
            time.sleep(0.6)
print(json.dumps({'ready': True}), flush=True)
sys.stdin.readline()
"#;
        let start = Instant::now();
        let _warm = WarmWorker::start(
            Path::new(python),
            &settings,
            worker,
            "test",
            &NoopProgress,
            Duration::from_secs(2),
        )?;
        assert!(start.elapsed() >= Duration::from_secs(3));
        Ok(())
    }

    #[test]
    fn shutdown_waits_for_preload_cancellation_and_cleanup() -> Result<()> {
        let _test_guard = pool_test_lock();
        let directory = tempfile::tempdir()?;
        let settings = WarmSettings {
            root: directory.path().to_path_buf(),
            batch_size: 8,
            idle_minutes: 15,
        };
        warm_control().lock().unwrap().settings = Some(settings.clone());
        let (sender, receiver) = mpsc::channel();
        struct SignalProgress(mpsc::Sender<()>);
        impl ProgressReporter for SignalProgress {
            fn event(&self, event: ProgressEvent) {
                if event.message == "Repair started" {
                    let _ = self.0.send(());
                }
            }
            fn is_cancelled(&self) -> bool {
                warm_control().lock().unwrap().settings.is_none()
            }
        }
        let worker = r#"
import json, pathlib, sys, time
config = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding='utf-8'))
(pathlib.Path(config['repair_dir']) / 'partial').write_bytes(b'incomplete')
print(json.dumps({'status': 'Repair started'}), flush=True)
time.sleep(30)
"#;
        let task_settings = settings.clone();
        let task = std::thread::spawn(move || {
            let _pool = warm_worker().lock().unwrap();
            let python = if cfg!(windows) { "python" } else { "python3" };
            WarmWorker::start(
                Path::new(python),
                &task_settings,
                worker,
                "test",
                &SignalProgress(sender),
                Duration::from_secs(30),
            )
            .is_err()
        });
        let started = receiver.recv_timeout(Duration::from_secs(10));
        shutdown_keep_loaded();
        assert!(task.join().unwrap());
        assert!(started.is_ok(), "worker did not begin repairing");
        assert_eq!(
            fs::read_dir(directory.path().join("work/.models/vieneu-turbo-hub"))?.count(),
            0
        );
        Ok(())
    }

    #[test]
    fn shutdown_waits_for_one_shot_cancellation_and_cleanup() -> Result<()> {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let _test_guard = pool_test_lock();
        let directory = tempfile::tempdir()?;
        let root = directory.path().to_path_buf();
        let output = root.join("tts");
        fs::create_dir_all(&output)?;
        let (sender, receiver) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        struct SignalProgress {
            sender: mpsc::Sender<()>,
            cancelled: Arc<AtomicBool>,
        }
        impl ProgressReporter for SignalProgress {
            fn event(&self, event: ProgressEvent) {
                if event.message == "Repair started" {
                    let _ = self.sender.send(());
                }
            }
            fn is_cancelled(&self) -> bool {
                self.cancelled.load(Ordering::Acquire)
            }
        }
        let worker = r#"
import json, pathlib, sys, time
config = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'))
(pathlib.Path(config['repair_dir']) / 'partial').write_bytes(b'incomplete')
print(json.dumps({'status': 'Repair started'}), flush=True)
time.sleep(30)
"#;
        let task_root = root.clone();
        let task_output = output.clone();
        let task_cancelled = cancelled.clone();
        let task = std::thread::spawn(move || {
            let python = if cfg!(windows) { "python" } else { "python3" };
            let config = TurboConfig {
                voice: "Hải Đăng".into(),
                batch_size: 8,
            };
            let segments = [SrtSegment {
                index: 1,
                start: "".into(),
                end: "".into(),
                text: "test".into(),
            }];
            run_worker(
                &config,
                &task_root,
                &FfmpegPaths::resolve(None),
                &task_output,
                "test",
                &SignalProgress {
                    sender,
                    cancelled: task_cancelled,
                },
                &segments,
                Path::new(python),
                worker,
            )
            .is_err()
        });
        let started = receiver.recv_timeout(Duration::from_secs(10));
        cancelled.store(true, Ordering::Release);
        shutdown_keep_loaded();
        assert!(task.join().unwrap());
        assert!(started.is_ok(), "worker did not begin repairing");
        assert_eq!(
            fs::read_dir(root.join("work/.models/vieneu-turbo-hub"))?.count(),
            0
        );
        assert_eq!(fs::read_dir(output)?.count(), 0);
        Ok(())
    }

    #[test]
    fn persistent_worker_serves_two_jobs_and_expires_only_when_idle() -> Result<()> {
        let _test_guard = pool_test_lock();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                if let Ok(mut pool) = warm_worker().lock() {
                    *pool = None;
                }
                if let Ok(mut state) = warm_control().lock() {
                    state.settings = None;
                    state.busy = false;
                }
            }
        }
        let _reset = Reset;
        let directory = tempfile::tempdir()?;
        let python = if cfg!(windows) {
            Path::new("python")
        } else {
            Path::new("/usr/bin/python3")
        };
        let root = directory.path();
        let output = root.join("tts");
        fs::create_dir_all(&output)?;
        let settings = WarmSettings {
            root: root.to_path_buf(),
            batch_size: 8,
            idle_minutes: 5,
        };
        let worker = r#"
import json, pathlib, sys, wave
config = json.loads(pathlib.Path(sys.argv[2]).read_text())
marker = pathlib.Path(config['model_cache']).parent / 'started'
marker.parent.mkdir(parents=True, exist_ok=True)
with marker.open('ab') as f: f.write(b'started\n')
print(json.dumps({'ready': True}), flush=True)
for line in sys.stdin:
    request = json.loads(line)
    job = json.loads(pathlib.Path(request['manifest']).read_text())
    for segment in job['segments']:
        with wave.open(str(pathlib.Path(request['output']) / (str(segment['ordinal']) + '.wav')), 'wb') as audio:
            audio.setnchannels(1); audio.setsampwidth(2); audio.setframerate(48000)
            audio.writeframes(b'\x00\x10' * 4800)
        print(json.dumps({'ordinal': segment['ordinal']}), flush=True)
    print(json.dumps({'done': True}), flush=True)
"#;
        let warm = WarmWorker::start(
            python,
            &settings,
            worker,
            "test",
            &NoopProgress,
            STARTUP_STALL_TIMEOUT,
        )?;
        *warm_worker().lock().unwrap() = Some(warm);
        {
            let mut state = warm_control().lock().unwrap();
            state.settings = Some(settings.clone());
            state.busy = true;
        }
        let config = TurboConfig {
            voice: "Hải Đăng".into(),
            batch_size: 8,
        };
        let ffmpeg = FfmpegPaths::resolve(None);
        for index in 1..=2 {
            let segments = vec![SrtSegment {
                index,
                start: "00:00:00,000".into(),
                end: "00:00:01,000".into(),
                text: format!("Đoạn {index}"),
            }];
            run_worker(
                &config,
                root,
                &ffmpeg,
                &output,
                "test",
                &NoopProgress,
                &segments,
                python,
                worker,
            )?;
            assert!(is_fresh_audio_file(
                &ffmpeg,
                &output.join(format!("seg_{index}.mp3")),
                &key(&config, &segments[0].text)
            ));
        }
        assert_eq!(
            fs::read_to_string(root.join("work/.models/started"))?,
            "started\n"
        );
        let mut pool = warm_worker().lock().unwrap();
        let mut state = warm_control().lock().unwrap();
        state.idle_since = Instant::now() - Duration::from_secs(301);
        expire_idle_worker(&mut pool, &mut state);
        assert!(pool.is_some());
        state.busy = false;
        expire_idle_worker(&mut pool, &mut state);
        assert!(pool.is_none());
        assert_eq!(state.status, "idle");
        drop(state);
        drop(pool);

        use std::sync::atomic::{AtomicBool, Ordering};
        struct CancelAfterFirst(AtomicBool);
        impl ProgressReporter for CancelAfterFirst {
            fn event(&self, event: ProgressEvent) {
                if event.stage == Stage::Tts && event.current == Some(1) {
                    self.0.store(true, Ordering::Release);
                }
            }
            fn is_cancelled(&self) -> bool {
                self.0.load(Ordering::Acquire)
            }
        }
        *warm_worker().lock().unwrap() = Some(WarmWorker::start(
            python,
            &settings,
            worker,
            "test",
            &NoopProgress,
            STARTUP_STALL_TIMEOUT,
        )?);
        warm_control().lock().unwrap().busy = true;
        let segments = vec![
            SrtSegment {
                index: 3,
                start: "00:00:00,000".into(),
                end: "00:00:01,000".into(),
                text: "Ba".into(),
            },
            SrtSegment {
                index: 4,
                start: "00:00:01,000".into(),
                end: "00:00:02,000".into(),
                text: "Bốn".into(),
            },
        ];
        let progress = CancelAfterFirst(AtomicBool::new(false));
        assert!(
            run_worker(
                &config, root, &ffmpeg, &output, "test", &progress, &segments, python, worker
            )
            .is_err()
        );
        assert!(warm_worker().lock().unwrap().is_none());
        assert!(output.join("seg_3.mp3").is_file());
        assert!(!output.join("seg_4.mp3").exists());
        Ok(())
    }

    #[test]
    fn voices_batch_limits_and_cache_identity() -> Result<()> {
        let displayed: Vec<String> = serde_json::from_str(include_str!(
            "../../../apps/desktop/src/assets/vieneu-turbo-previews/voices.json"
        ))?;
        assert_eq!(displayed, VOICES);
        let mut config = TurboConfig {
            voice: "Hải Đăng".into(),
            batch_size: 8,
        };
        config.validate()?;
        let original = key(&config, "Xin chào");
        config.batch_size = 64;
        config.validate()?;
        assert_eq!(original, key(&config, "Xin chào"));
        config.batch_size = 7;
        assert!(config.validate().is_err());
        config.batch_size = 65;
        assert!(config.validate().is_err());
        config.batch_size = 24;
        config.voice = "Không tồn tại".into();
        assert!(config.validate().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_setup_does_not_download_or_create_runtime() -> Result<()> {
        struct AlreadyCancelled;
        impl ProgressReporter for AlreadyCancelled {
            fn event(&self, _: ProgressEvent) {}
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        let directory = tempfile::tempdir()?;
        let error = install_runtime(directory.path(), "test", &AlreadyCancelled)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert!(!directory.path().join("work").exists());
        Ok(())
    }

    #[tokio::test]
    async fn runtime_download_checks_hash_and_size() -> Result<()> {
        use sha2::{Digest, Sha256};
        use std::net::TcpListener;

        fn serve() -> Result<String> {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let address = listener.local_addr()?;
            std::thread::spawn(move || {
                if let Ok((mut socket, _)) = listener.accept() {
                    let mut request = [0; 1024];
                    let _ = socket.read(&mut request);
                    let _ = socket.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest",
                    );
                }
            });
            Ok(format!("http://{address}/asset"))
        }

        let directory = tempfile::tempdir()?;
        let client = reqwest::Client::builder().no_proxy().build()?;
        let hash = format!("{:x}", Sha256::digest(b"test"));
        let path = directory.path().join("asset");
        download(&client, &serve()?, &path, &hash, 4, "test", &NoopProgress).await?;
        assert_eq!(fs::read(&path)?, b"test");
        assert!(
            download(&client, &serve()?, &path, "wrong", 4, "test", &NoopProgress)
                .await
                .is_err()
        );
        assert!(
            download(&client, &serve()?, &path, &hash, 3, "test", &NoopProgress)
                .await
                .is_err()
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn worker_creates_audio_and_preserves_existing_audio_on_failure() -> Result<()> {
        let _test_guard = pool_test_lock();
        let directory = tempfile::Builder::new().prefix("[Turbo] thử ").tempdir()?;
        let root = directory.path();
        let output = root.join("tts");
        fs::create_dir_all(&output)?;
        let config = TurboConfig {
            voice: "Hải Đăng".into(),
            batch_size: 24,
        };
        let ffmpeg = FfmpegPaths::resolve(None);
        let segments = vec![
            SrtSegment {
                index: 1,
                start: "00:00:00,000".into(),
                end: "00:00:01,000".into(),
                text: "Xin chào".into(),
            },
            SrtSegment {
                index: 2,
                start: "00:00:01,000".into(),
                end: "00:00:02,000".into(),
                text: "Spring Boot".into(),
            },
        ];
        let worker = r#"
import json, pathlib, sys, wave
job = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
print(json.dumps({"ready": True}), flush=True)
for segment in job["segments"]:
    with wave.open(str(pathlib.Path(sys.argv[2]) / (str(segment["ordinal"]) + ".wav")), "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(48000)
        audio.writeframes(b"\x00\x10" * 4800)
    print(json.dumps({"ordinal": segment["ordinal"]}), flush=True)
"#;
        run_worker(
            &config,
            root,
            &ffmpeg,
            &output,
            "test",
            &NoopProgress,
            &segments,
            Path::new("/usr/bin/python3"),
            worker,
        )?;
        for segment in &segments {
            let path = output.join(format!("seg_{}.mp3", segment.index));
            assert!(is_fresh_audio_file(
                &ffmpeg,
                &path,
                &key(&config, &segment.text)
            ));
        }
        let previous = fs::read(output.join("seg_1.mp3"))?;
        let bad_worker = "print('{\"ordinal\": 999}', flush=True)";
        assert!(
            run_worker(
                &config,
                root,
                &ffmpeg,
                &output,
                "test",
                &NoopProgress,
                &segments,
                Path::new("/usr/bin/python3"),
                bad_worker
            )
            .is_err()
        );
        assert_eq!(fs::read(output.join("seg_1.mp3"))?, previous);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_keeps_completed_audio_and_does_not_replace_remaining_audio() -> Result<()> {
        let _test_guard = pool_test_lock();
        use std::sync::atomic::{AtomicBool, Ordering};

        struct CancelAfterFirst(AtomicBool);
        impl ProgressReporter for CancelAfterFirst {
            fn event(&self, event: ProgressEvent) {
                if event.stage == Stage::Tts && event.current == Some(1) {
                    self.0.store(true, Ordering::Release);
                }
            }
            fn is_cancelled(&self) -> bool {
                self.0.load(Ordering::Acquire)
            }
        }
        let directory = tempfile::tempdir()?;
        let output = directory.path().join("tts");
        fs::create_dir_all(&output)?;
        fs::write(output.join("seg_2.mp3"), b"previous audio")?;
        let config = TurboConfig {
            voice: "Hải Đăng".into(),
            batch_size: 24,
        };
        let segments = vec![
            SrtSegment {
                index: 1,
                start: "".into(),
                end: "".into(),
                text: "Một".into(),
            },
            SrtSegment {
                index: 2,
                start: "".into(),
                end: "".into(),
                text: "Hai".into(),
            },
        ];
        let worker = r#"
import json, pathlib, sys, time, wave
print(json.dumps({"ready": True}), flush=True)
with wave.open(str(pathlib.Path(sys.argv[2]) / "0.wav"), "wb") as audio:
    audio.setnchannels(1)
    audio.setsampwidth(2)
    audio.setframerate(48000)
    audio.writeframes(b"\x00\x10" * 4800)
print(json.dumps({"ordinal": 0}), flush=True)
time.sleep(30)
"#;
        let reporter = CancelAfterFirst(AtomicBool::new(false));
        let ffmpeg = FfmpegPaths::resolve(None);
        let result = run_worker(
            &config,
            directory.path(),
            &ffmpeg,
            &output,
            "test",
            &reporter,
            &segments,
            Path::new("/usr/bin/python3"),
            worker,
        );
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        assert!(is_fresh_audio_file(
            &ffmpeg,
            &output.join("seg_1.mp3"),
            &key(&config, "Một")
        ));
        assert_eq!(fs::read(output.join("seg_2.mp3"))?, b"previous audio");
        Ok(())
    }
}
