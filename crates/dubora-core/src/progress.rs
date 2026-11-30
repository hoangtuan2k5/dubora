use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::ffmpeg::FfmpegPaths;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Clean,
    Translate,
    Tts,
    Audio,
    Video,
    Done,
    Error,
    Skip,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub stage: Stage,
    pub video: String,
    pub current: Option<u32>,
    pub total: Option<u32>,
    pub message: String,
}

impl ProgressEvent {
    pub fn new(stage: Stage, video: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage,
            video: video.into(),
            current: None,
            total: None,
            message: message.into(),
        }
    }

    pub fn progress(mut self, current: usize, total: usize) -> Self {
        self.current = Some(current as u32);
        self.total = Some(total as u32);
        self
    }
}

pub trait ProgressReporter: Send + Sync {
    fn event(&self, event: ProgressEvent);

    /// Return true when the user requested cancellation.
    fn is_cancelled(&self) -> bool {
        false
    }

    fn live_enabled(&self) -> bool {
        false
    }

    fn live_begin(
        &self,
        _video: &Path,
        _subtitle: &Path,
        _tts_dir: &Path,
        _label: &str,
        _ffmpeg: &FfmpegPaths,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    fn live_segment_ready(&self, _index: usize) -> anyhow::Result<()> {
        Ok(())
    }

    fn live_generation_done(&self) {}

    fn live_save_decision(&self) -> Option<bool> {
        None
    }
}

impl<F> ProgressReporter for F
where
    F: Fn(ProgressEvent) + Send + Sync,
{
    fn event(&self, event: ProgressEvent) {
        self(event);
    }
}

pub struct NoopProgress;

impl ProgressReporter for NoopProgress {
    fn event(&self, _: ProgressEvent) {}
}
