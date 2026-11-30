// Inference and edge trimming follow VieNeu-TTS v3 Nano (Apache-2.0).
use anyhow::{Context, Result, bail};
use libloading::Library;
use ndarray::ArrayD;
use ndarray_npy::NpzReader;
use ort::{session::Session, value::Tensor};
use rand::thread_rng;
use rand_distr::{Distribution, StandardNormal};
use serde::Deserialize;
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs::File,
    path::Path,
};

#[derive(Deserialize)]
struct Config {
    vocab: HashMap<String, i64>,
    bos_id: i64,
    eos_id: i64,
    pad_id: i64,
    #[serde(default = "default_fps")]
    flow_fps: f32,
}
fn default_fps() -> f32 {
    24000.0 / 256.0 / 6.0
}

#[derive(Deserialize)]
struct Presets {
    presets: HashMap<String, Voice>,
}
#[derive(Deserialize)]
struct Voice {
    speaker_emb: Vec<f32>,
    style: Vec<Vec<f32>>,
}

pub struct Phonemizer {
    lib: Library,
    handle: *mut c_void,
}
impl Phonemizer {
    pub fn load(library: &Path, dictionary: &Path) -> Result<Self> {
        // The library is an upstream release fetched and verified by Dubora.
        let lib = unsafe { Library::new(library) }.context("load SEA-G2P")?;
        let path = CString::new(dictionary.to_string_lossy().as_bytes())?;
        let open: libloading::Symbol<unsafe extern "C" fn(*const c_char) -> *mut c_void> =
            unsafe { lib.get(b"sea_g2p_open\0")? };
        let handle = unsafe { open(path.as_ptr()) };
        if handle.is_null() {
            bail!("Could not load SEA-G2P dictionary");
        }
        Ok(Self { lib, handle })
    }
    fn transform(&self, text: &str, symbol: &[u8], punctuation: c_int) -> Result<String> {
        let input = CString::new(text)?;
        let run: libloading::Symbol<
            unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> *mut c_char,
        > = unsafe { self.lib.get(symbol)? };
        let free: libloading::Symbol<unsafe extern "C" fn(*mut c_char)> =
            unsafe { self.lib.get(b"sea_g2p_string_free\0")? };
        let ptr = unsafe { run(self.handle, input.as_ptr(), punctuation) };
        if ptr.is_null() {
            bail!("SEA-G2P failed to phonemize text");
        }
        let result = unsafe { CStr::from_ptr(ptr) }.to_str().map(str::to_owned);
        unsafe { free(ptr) };
        Ok(result?)
    }
    pub fn normalize(&self, text: &str) -> Result<String> {
        self.transform(text, b"sea_g2p_normalize\0", 0)
    }
    pub fn phonemize(&self, text: &str) -> Result<String> {
        self.transform(text, b"sea_g2p_phonemize\0", 1)
    }
}
impl Drop for Phonemizer {
    fn drop(&mut self) {
        if let Ok(close) = unsafe {
            self.lib
                .get::<unsafe extern "C" fn(*mut c_void)>(b"sea_g2p_close\0")
        } {
            unsafe { close(self.handle) };
        }
    }
}

pub struct NanoEngine {
    text: Session,
    duration: Session,
    vector: Session,
    decoder: Session,
    config: Config,
    presets: Presets,
    null_spk: Vec<f32>,
    null_style: Vec<f32>,
    null_ctx: Vec<f32>,
}
fn session(path: &Path, threads: usize) -> Result<Session> {
    Ok(Session::builder()?
        .with_intra_threads(threads)?
        .with_inter_threads(1)?
        .commit_from_file(path)?)
}

fn trim_and_fade(samples: Vec<f32>) -> Vec<f32> {
    const WINDOW: usize = 240;
    const KEEP: usize = 960;
    const FADE: usize = 360;
    let threshold = 10_f32.powf(-45.0 / 20.0);
    let active: Vec<_> = samples
        .chunks_exact(WINDOW)
        .enumerate()
        .filter_map(|(i, window)| {
            (window.iter().map(|x| x.abs()).sum::<f32>() / WINDOW as f32 > threshold).then_some(i)
        })
        .collect();
    let Some(&first) = active.first() else {
        return samples;
    };
    let last = active[active.len() - 1];
    let start = (first * WINDOW).saturating_sub(KEEP);
    let end = ((last + 1) * WINDOW + KEEP).min(samples.len());
    let mut trimmed = samples[start..end].to_vec();
    let fade = FADE.min(trimmed.len() / 2);
    if fade > 1 {
        let len = trimmed.len();
        for i in 0..fade {
            let gain = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / (fade - 1) as f32).cos();
            trimmed[i] *= gain;
            trimmed[len - 1 - i] *= gain;
        }
    }
    trimmed
}
impl NanoEngine {
    pub fn load(model: &Path, voices: &Path, threads: usize) -> Result<Self> {
        let config: Config = serde_json::from_reader(File::open(model.join("config.json"))?)?;
        let presets: Presets = serde_json::from_reader(File::open(voices)?)?;
        let mut npz = NpzReader::new(File::open(model.join("constants.npz"))?)?;
        let null_spk: ArrayD<f32> = npz.by_name("null_spk.npy")?;
        let null_style: ArrayD<f32> = npz.by_name("null_style.npy")?;
        let null_spk: Vec<_> = null_spk.iter().copied().collect();
        let null_style: Vec<_> = null_style.iter().copied().collect();
        if null_spk.len() != 192 || null_style.len() != 50 * 256 {
            bail!("Invalid VieNeu constants");
        }
        let mut text = session(&model.join("text_encoder.onnx"), threads)?;
        let ids = Tensor::from_array(([1usize, 2], vec![config.bos_id, config.eos_id]))?;
        let style = Tensor::from_array(([1usize, 50, 256], null_style.clone()))?;
        let outputs = text.run(ort::inputs!["ids" => &ids,"style" => &style])?;
        let (_, ctx) = outputs["ctx"].try_extract_tensor::<f32>()?;
        let null_ctx = ctx.to_vec();
        drop(outputs);
        Ok(Self {
            text,
            duration: session(&model.join("duration_predictor.onnx"), threads)?,
            vector: session(&model.join("vector_estimator.onnx"), threads)?,
            decoder: session(&model.join("codec_decoder.onnx"), threads)?,
            config,
            presets,
            null_spk,
            null_style,
            null_ctx,
        })
    }
    pub fn synthesize(&mut self, phones: &str, voice: &str, steps: usize) -> Result<Vec<f32>> {
        super::tts_vieneu::validate_voice_and_steps(voice, steps)?;
        let preset = self
            .presets
            .presets
            .get(voice)
            .context("VieNeu voice data missing")?;
        let spk = preset.speaker_emb.clone();
        let style: Vec<f32> = preset.style.iter().flatten().copied().collect();
        if spk.len() != 192 || style.len() != 50 * 256 {
            bail!("Invalid VieNeu voice dimensions");
        }
        let mut ids = vec![self.config.bos_id];
        for c in phones.chars() {
            if let Some(id) = self.config.vocab.get(&c.to_string()) {
                ids.push(*id);
            }
        }
        ids.push(self.config.eos_id);
        let l = ids.len();
        let mask: Vec<bool> = ids.iter().map(|id| *id != self.config.pad_id).collect();
        let ids = Tensor::from_array(([1usize, l], ids))?;
        let mask = Tensor::from_array(([1usize, l], mask))?;
        let spk = Tensor::from_array(([1usize, 192], spk))?;
        let style = Tensor::from_array(([1usize, 50, 256], style))?;
        let out = self.text.run(ort::inputs!["ids"=>&ids,"style"=>&style])?;
        let (shape, ctx) = out["ctx"].try_extract_tensor::<f32>()?;
        let ctx = Tensor::from_array((shape.to_vec(), ctx.to_vec()))?;
        drop(out);
        let out = self
            .duration
            .run(ort::inputs!["ctx"=>&ctx,"ctx_mask"=>&mask,"spk"=>&spk])?;
        let (_, seconds) = out["log_seconds"].try_extract_tensor::<f32>()?;
        let frames = ((seconds[0].exp().min(15.0) * self.config.flow_fps).round() as usize).max(2);
        drop(out);
        let mut rng = thread_rng();
        let mut data: Vec<f32> = (0..144 * frames)
            .map(|_| StandardNormal.sample(&mut rng))
            .collect();
        let null_ctx = Tensor::from_array(([1usize, 2, 256], self.null_ctx.clone()))?;
        let null_mask = Tensor::from_array(([1usize, 2], vec![true, true]))?;
        let null_spk = Tensor::from_array(([1usize, 192], self.null_spk.clone()))?;
        let null_style = Tensor::from_array(([1usize, 50, 256], self.null_style.clone()))?;
        let sway = if steps == 8 { -1.0 } else { 0.0 };
        let time = |i: usize| {
            let u = i as f32 / steps as f32;
            u + sway * ((std::f32::consts::FRAC_PI_2 * u).cos() - 1.0 + u)
        };
        for i in 0..steps {
            let x = Tensor::from_array(([1usize, 144, frames], data.clone()))?;
            let t = Tensor::from_array(([1usize], vec![time(i)]))?;
            let out=self.vector.run(ort::inputs!["x"=>&x,"t"=>&t,"ctx"=>&ctx,"ctx_mask"=>&mask,"spk"=>&spk,"style"=>&style])?;
            let (_, v) = out["v"].try_extract_tensor::<f32>()?;
            let v = v.to_vec();
            drop(out);
            let out=self.vector.run(ort::inputs!["x"=>&x,"t"=>&t,"ctx"=>&null_ctx,"ctx_mask"=>&null_mask,"spk"=>&null_spk,"style"=>&null_style])?;
            let (_, unconditional) = out["v"].try_extract_tensor::<f32>()?;
            let dt = time(i + 1) - time(i);
            for ((x, a), b) in data.iter_mut().zip(v.iter()).zip(unconditional.iter()) {
                *x += dt * (b + 3.0 * (a - b));
            }
        }
        let x = Tensor::from_array(([1usize, 144, frames], data))?;
        let out = self.decoder.run(ort::inputs!["x"=>&x])?;
        let (_, samples) = out["wav"].try_extract_tensor::<f32>()?;
        if samples.iter().any(|x| !x.is_finite()) {
            bail!("VieNeu produced non-finite audio");
        }
        Ok(trim_and_fade(
            samples.iter().map(|x| x.clamp(-1.0, 1.0)).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trims_silent_edges_without_cutting_speech() {
        let samples = [vec![0.0; 2400], vec![0.5; 4800], vec![0.0; 2400]].concat();
        let trimmed = trim_and_fade(samples);
        assert_eq!(trimmed.len(), 4800 + 2 * 960);
        assert_eq!(trimmed[0], 0.0);
        assert_eq!(trimmed[trimmed.len() - 1], 0.0);
        assert_eq!(trimmed[trimmed.len() / 2], 0.5);
    }
    #[test]
    #[ignore = "requires local VieNeu Nano files and ONNX Runtime"]
    fn native_synthesis_smoke() -> Result<()> {
        let model = std::env::var("VIENEU_MODEL")?;
        let runtime = std::env::var("ORT_DYLIB_PATH")?;
        ort::init_from(runtime).commit()?;
        let phonemizer = Phonemizer::load(
            Path::new(&std::env::var("VIENEU_G2P")?),
            Path::new(&std::env::var("VIENEU_DICT")?),
        )?;
        let normalized =
            phonemizer.normalize("Số lượng mà chúng ta cần chuẩn bị cho lớp là 1 000 bản.")?;
        assert!(normalized.contains("một nghìn"), "{normalized}");
        let phones =
            phonemizer.phonemize("Xin chào các bạn. Chúng ta dùng Spring Boot và REST API.")?;
        let mut engine = NanoEngine::load(
            Path::new(&model),
            Path::new(&std::env::var("VIENEU_VOICES")?),
            2,
        )?;
        for (voice, steps) in [("Hữu Quân", 8), ("Mỹ Duyên", 16), ("Trúc Ly", 32)] {
            let samples = engine.synthesize(&phones, voice, steps)?;
            assert!(samples.len() > 24000);
            assert!(samples.iter().all(|x| x.is_finite()));
            assert!(samples.iter().any(|x| x.abs() > 0.01));
        }
        Ok(())
    }
}
