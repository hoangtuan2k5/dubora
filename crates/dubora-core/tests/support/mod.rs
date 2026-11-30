use anyhow::Result;
use dubora_core::tts_vieneu::{REVISION, VieNeuConfig};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

pub fn seed_vieneu(root: &Path, skip: &[&str]) -> Result<()> {
    let target = root
        .join("work/.models")
        .join(format!("vieneu-nano-{REVISION}"));
    fs::create_dir_all(&target)?;
    let model = PathBuf::from(std::env::var("VIENEU_MODEL")?);
    for name in [
        "text_encoder.onnx",
        "duration_predictor.onnx",
        "vector_estimator.onnx",
        "codec_decoder.onnx",
        "config.json",
        "constants.npz",
        "voices.json",
        "sea_g2p.bin",
    ] {
        if skip.contains(&name) {
            continue;
        }
        let source = match name {
            "voices.json" => PathBuf::from(std::env::var("VIENEU_VOICES")?),
            "sea_g2p.bin" => PathBuf::from(std::env::var("VIENEU_DICT")?),
            _ => model.join(name),
        };
        symlink(source, target.join(name))?;
    }
    Ok(())
}

pub fn config() -> Result<VieNeuConfig> {
    Ok(VieNeuConfig {
        voice: "Hữu Quân".into(),
        steps: 8,
        runtime_path: std::env::var("ORT_DYLIB_PATH")?.into(),
        g2p_path: std::env::var("VIENEU_G2P")?.into(),
    })
}
