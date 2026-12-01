# Third-Party Notices

## FFmpeg

The Windows x64 installer bundles the Gyan FFmpeg 9.1 essentials build:

- Build: `ffmpeg-9.1-essentials_build.zip`
- SHA-256: `b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`
- Binary mirror: <https://github.com/GyanD/codexffmpeg/releases/tag/9.1>
- Catalog: <https://www.gyan.dev/ffmpeg/builds/>
- FFmpeg source commit recorded in the verified vendor archive's `README.txt`:
  <https://github.com/FFmpeg/FFmpeg/commit/74e4393595>
- Source snapshot: <https://github.com/FFmpeg/FFmpeg/archive/74e4393595.tar.gz>
- Includes `librubberband` (required for tempo adjustment)

The build is distributed under GNU GPL version 3. The `LICENSE` and
`README.txt` are included beside the executables in the application resources.
When publishing an installer, publish or otherwise provide the corresponding
source alongside it as required by the GPL. The upstream FFmpeg tree alone is
not a complete source package for this build: include the exact linked library
sources, patches, license texts, and build instructions/configuration as well.

## yt-dlp

The Windows installer bundles the pinned `2026.11.23` x64 `yt-dlp.exe` downloaded from the
[official yt-dlp release](https://github.com/yt-dlp/yt-dlp/releases). The build
script verifies it against the release's `SHA2-256SUMS` file. The standalone
executable includes GPLv3+ components; its corresponding source and notices
are available from the yt-dlp project. The installer includes the pinned
`LICENSE`, `THIRD_PARTY_LICENSES.txt`, and `BUILD-INFO.txt` alongside the binary.

## Upstream source links

- FFmpeg: <https://github.com/FFmpeg/FFmpeg>
- yt-dlp: <https://github.com/yt-dlp/yt-dlp>
- ONNX Runtime: <https://github.com/microsoft/onnxruntime>
- SEA-G2P: <https://github.com/pnnbao97/sea-g2p>
- VieNeu-TTS: <https://github.com/pnnbao97/VieNeu-TTS>
- PyTorch: <https://github.com/pytorch/pytorch>
- MOSS Audio Tokenizer: <https://huggingface.co/OpenMOSS-Team/MOSS-Audio-Tokenizer-Nano>
- Hound WAV library: <https://github.com/ruuda/hound>
- zip: <https://github.com/zip-rs/zip2>

VieNeu-TTS v3 Nano model and preset voices are downloaded at pinned revisions.
The VieNeu Nano inference and audio edge-trimming implementation follows
VieNeu-TTS (Apache-2.0); its license is included in `third_party/vieneu/LICENSE`.
SEA-G2P is Apache-2.0 licensed; its license is included in
`third_party/sea-g2p/LICENSE` and its Windows library is bundled with the app.
Hound is Apache-2.0 licensed; its license is included in `third_party/hound/LICENSE`.
The zip library is MIT licensed; its license is included in `third_party/zip/LICENSE`.

VieNeu Turbo downloads Python, PyTorch 2.8 CUDA wheels, VieNeu-TTS 3.8.5 and
their dependencies from their upstream package repositories on first use. It
also downloads pinned VieNeu Turbo and MOSS Audio Tokenizer model revisions.
License files supplied by those packages remain in the private runtime.

Microsoft ONNX Runtime is MIT licensed and its license is included beside the
runtime in Windows builds.

These are upstream project links. Complete corresponding source for the exact
bundled binaries and all dependencies has not been verified. Existing releases
use different binary versions and must be assessed separately.
