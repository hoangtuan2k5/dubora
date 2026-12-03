use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::ffmpeg::FfmpegPaths;
use crate::speech_plan::NaturalMode;

/// Default Azure TTS voice for Vietnamese course dubbing (Florian Dragon HD).
pub const AZURE_VOICE: &str = "de-DE-Florian:DragonHDLatestNeural";
/// Voices tuned for Dubora's Vietnamese tutorial path. Desktop pins these at the top of the picker.
pub const RECOMMENDED_AZURE_VOICES: &[&str] =
    &[AZURE_VOICE, "vi-VN-NamMinhNeural", "vi-VN-HoaiMyNeural"];
pub const DEFAULT_AZURE_REGION: &str = "southeastasia";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Azure,
    Edge,
    Vieneu,
    #[serde(rename = "vieneu-turbo")]
    VieneuTurbo,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceTiming {
    #[default]
    CaptionDerived,
    AzureFast,
}

#[derive(Clone, Debug)]
pub struct AzureConfig {
    pub key: String,
    pub region: String,
    pub voice: String,
    pub style: String,
}

#[derive(Clone, Debug)]
pub struct GeminiConfig {
    pub keys: Vec<String>,
    pub model: String,
    pub openai_base_url: Option<String>,
    pub google_translate: bool,
    pub(crate) translation_batch_size: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl GeminiConfig {
    pub fn new(keys: Vec<String>) -> Result<Self> {
        let keys: Vec<_> = keys
            .into_iter()
            .map(|key| key.trim().to_owned())
            .filter(|key| !key.is_empty())
            .collect();
        if keys.is_empty() {
            bail!("Missing GEMINI_API_KEYS. Add one or more Gemini API keys");
        }
        Ok(Self {
            keys,
            model: DEFAULT_GEMINI_MODEL.to_owned(),
            openai_base_url: None,
            google_translate: false,
            translation_batch_size: Default::default(),
        })
    }

    pub fn google_translate() -> Self {
        Self {
            keys: Vec::new(),
            model: "google-translate-gtx".to_owned(),
            openai_base_url: None,
            google_translate: true,
            translation_batch_size: Default::default(),
        }
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Result<Self> {
        let model = model.into();
        if model.trim().is_empty() {
            bail!("Model name cannot be empty");
        }
        if self.model != model.trim() {
            self.translation_batch_size = Default::default();
        }
        self.model = model.trim().to_owned();
        Ok(self)
    }

    pub fn openai_compatible(base_url: &str, model: &str, key: &str) -> Result<Self> {
        let url = reqwest::Url::parse(base_url.trim()).context("Invalid AI base URL")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            bail!("AI base URL must be an HTTP(S) URL without credentials, query, or fragment");
        }
        if key.trim().is_empty() {
            bail!("Missing OpenAI-compatible API key");
        }
        let mut config = Self::new(vec![key.trim().to_owned()])?.with_model(model)?;
        config.openai_base_url = Some(url.as_str().trim_end_matches('/').to_owned());
        Ok(config)
    }

    pub fn cache_identity(&self) -> String {
        if self.google_translate {
            return self.model.clone();
        }
        format!(
            "{}:{}",
            self.openai_base_url.as_deref().unwrap_or("gemini"),
            self.model
        )
    }

    pub fn is_empty(&self) -> bool {
        !self.google_translate && self.keys.is_empty()
    }
}

impl AzureConfig {
    pub fn new(key: impl Into<String>, region: impl Into<String>) -> Result<Self> {
        let key = key.into();
        if key.trim().is_empty() {
            bail!("Missing AZURE_KEY. Add it to <root>/.env or export it");
        }
        let region = region.into();
        let region = if region.trim().is_empty() {
            DEFAULT_AZURE_REGION.to_owned()
        } else {
            region
        };
        if !region.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        }) || region.starts_with('-')
            || region.ends_with('-')
        {
            bail!("Invalid AZURE_REGION: use lowercase letters, digits, and hyphens only");
        }
        Ok(Self {
            key,
            region,
            voice: AZURE_VOICE.to_owned(),
            style: String::new(),
        })
    }

    /// Override TTS voice. Empty / whitespace keeps the default Florian Dragon HD voice.
    pub fn with_voice(mut self, voice: impl Into<String>) -> Result<Self> {
        let voice = voice.into();
        let voice = voice.trim();
        if voice.is_empty() {
            self.voice = AZURE_VOICE.to_owned();
            return Ok(self);
        }
        validate_azure_voice(voice)?;
        self.voice = voice.to_owned();
        Ok(self)
    }

    /// Override the optional Azure voice style (for example, `chat`).
    pub fn with_style(mut self, style: impl Into<String>) -> Result<Self> {
        let style = style.into();
        let style = style.trim();
        if style.is_empty() {
            self.style.clear();
            return Ok(self);
        }
        validate_azure_voice_style(style)?;
        self.style = style.to_owned();
        Ok(self)
    }
}

/// Azure ShortName-safe characters (e.g. `de-DE-Florian:DragonHDLatestNeural`).
pub fn validate_azure_voice(voice: &str) -> Result<()> {
    if voice.is_empty() {
        bail!("Azure voice cannot be empty");
    }
    if voice.len() > 128 {
        bail!("Azure voice name is too long");
    }
    if !voice
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    {
        bail!("Invalid Azure voice name: use letters, digits, '-', '_', ':', '.' only");
    }
    Ok(())
}

pub fn validate_azure_voice_style(style: &str) -> Result<()> {
    if style.is_empty() || style.len() > 64 {
        bail!("Azure voice style must contain 1 to 64 characters");
    }
    if !style.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("Invalid Azure voice style: use letters, digits, and hyphens only");
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct DubConfig {
    pub root: PathBuf,
    pub provider: Provider,
    pub azure: Option<AzureConfig>,
    pub vieneu: Option<crate::tts_vieneu::VieNeuConfig>,
    pub vieneu_turbo: Option<crate::tts_vieneu_turbo::TurboConfig>,
    pub gemini: Option<GeminiConfig>,
    pub ffmpeg: FfmpegPaths,
}

#[derive(Clone, Copy, Debug)]
pub struct DubOptions {
    pub force: bool,
    pub force_tts: bool,
    pub translate: bool,
    /// Opt-in Natural Voice processing. `None` preserves the legacy pipeline.
    pub natural_mode: Option<NaturalMode>,
    pub source_timing: SourceTiming,
    pub pause_fit: bool,
    pub duck_original: bool,
    pub loudness_normalize: bool,
    pub voiceover_eq: bool,
}

impl Default for DubOptions {
    fn default() -> Self {
        Self {
            force: false,
            force_tts: false,
            translate: false,
            natural_mode: None,
            source_timing: SourceTiming::CaptionDerived,
            pause_fit: true,
            duck_original: false,
            loudness_normalize: false,
            voiceover_eq: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_model_and_endpoint_are_validated_and_separate_cache_entries() {
        let gemini = GeminiConfig::new(vec!["key".into()]).unwrap();
        assert_eq!(gemini.model, DEFAULT_GEMINI_MODEL);
        assert!(gemini.clone().with_model(" ").is_err());
        let different_model = gemini.clone().with_model("another-model").unwrap();
        assert_ne!(gemini.cache_identity(), different_model.cache_identity());
        let router =
            GeminiConfig::openai_compatible("http://localhost:20128/v1/", "provider/model", "key")
                .unwrap();
        assert_eq!(
            router.openai_base_url.as_deref(),
            Some("http://localhost:20128/v1")
        );
        assert_ne!(gemini.cache_identity(), router.cache_identity());
        assert!(
            GeminiConfig::openai_compatible("http://user:pass@localhost/v1", "model", "key")
                .is_err()
        );
        assert!(
            GeminiConfig::openai_compatible("http://localhost/v1?key=secret", "model", "key")
                .is_err()
        );
        assert!(GeminiConfig::openai_compatible("http://localhost/v1", "model", " ").is_err());
    }

    #[test]
    fn validates_region_before_it_can_enter_the_azure_url() {
        assert!(AzureConfig::new("key", "southeastasia").is_ok());
        assert!(AzureConfig::new("key", "westus2").is_ok());
        assert!(AzureConfig::new("key", "attacker.example#").is_err());
        assert!(AzureConfig::new("key", "evil@host").is_err());
    }

    #[test]
    fn default_voice_is_florian_dragon_hd() {
        let config = AzureConfig::new("key", "southeastasia").unwrap();
        assert_eq!(config.voice, AZURE_VOICE);
        assert_eq!(config.voice, "de-DE-Florian:DragonHDLatestNeural");
    }

    #[test]
    fn recommended_voices_pin_florian_and_the_vietnamese_pair() {
        assert_eq!(RECOMMENDED_AZURE_VOICES[0], AZURE_VOICE);
        assert!(RECOMMENDED_AZURE_VOICES.contains(&"vi-VN-NamMinhNeural"));
        assert!(RECOMMENDED_AZURE_VOICES.contains(&"vi-VN-HoaiMyNeural"));
        assert_eq!(RECOMMENDED_AZURE_VOICES.len(), 3);
    }

    #[test]
    fn empty_voice_keeps_default() {
        let config = AzureConfig::new("key", "southeastasia")
            .unwrap()
            .with_voice("  ")
            .unwrap();
        assert_eq!(config.voice, AZURE_VOICE);
    }

    #[test]
    fn accepts_hd_voice_short_names() {
        let config = AzureConfig::new("key", "southeastasia")
            .unwrap()
            .with_voice("vi-VN-HoaiMyNeural")
            .unwrap();
        assert_eq!(config.voice, "vi-VN-HoaiMyNeural");
        assert!(
            AzureConfig::new("key", "southeastasia")
                .unwrap()
                .with_voice("de-DE-Florian:DragonHDLatestNeural")
                .is_ok()
        );
        assert!(
            AzureConfig::new("key", "southeastasia")
                .unwrap()
                .with_voice("bad voice!")
                .is_err()
        );
    }

    #[test]
    fn serializes_source_timing_for_desktop_requests() {
        assert_eq!(
            serde_json::to_string(&SourceTiming::AzureFast).unwrap(),
            "\"azure-fast\""
        );
        assert_eq!(
            serde_json::from_str::<SourceTiming>("\"caption-derived\"").unwrap(),
            SourceTiming::CaptionDerived
        );
    }

    #[test]
    fn accepts_or_clears_voice_style() {
        let config = AzureConfig::new("key", "southeastasia")
            .unwrap()
            .with_style("chat")
            .unwrap();
        assert_eq!(config.style, "chat");
        assert!(
            AzureConfig::new("key", "southeastasia")
                .unwrap()
                .with_style("bad style!")
                .is_err()
        );
        assert!(config.with_style(" ").unwrap().style.is_empty());
    }

    #[test]
    fn audio_polish_is_opt_in() {
        let options = DubOptions::default();
        assert!(!options.duck_original);
        assert!(!options.loudness_normalize);
        assert!(!options.voiceover_eq);
        assert!(options.pause_fit);
    }
}
