fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        assert_eq!(
            std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
            Ok("x86_64"),
            "Windows builds require target x86_64-pc-windows-msvc"
        );
        for name in ["ffmpeg.exe", "ffprobe.exe", "LICENSE", "README.txt"] {
            let path = std::path::Path::new("resources/ffmpeg").join(name);
            assert!(
                path.is_file(),
                "missing {}; run scripts/prepare-ffmpeg-windows.ps1 first",
                path.display()
            );
        }
        assert!(
            std::path::Path::new("resources/sea-g2p/sea_g2p_rs.dll").is_file(),
            "missing SEA-G2P DLL; run scripts/prepare-sea-g2p-windows.ps1 first"
        );
        for name in ["onnxruntime.dll", "LICENSE"] {
            let path = std::path::Path::new("resources/onnxruntime").join(name);
            assert!(
                path.is_file(),
                "missing {}; run scripts/prepare-onnxruntime-windows.ps1 first",
                path.display()
            );
        }
    }
    tauri_build::build()
}
