# Bundled FFmpeg

Run this from the repository root on Windows before building the installer:

```powershell
.\scripts\prepare-ffmpeg-windows.ps1 -Architecture x64  # or x86
```

The script downloads a pinned FFmpeg build for the requested architecture,
verifies its SHA-256 checksum, copies
`ffmpeg.exe`, `ffprobe.exe`, `LICENSE`, and `README.txt` here, then asserts that
the `rubberband` filter is present.

Do not commit the downloaded binaries; they are gitignored.
