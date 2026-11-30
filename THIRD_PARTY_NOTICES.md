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

The Windows x86 installer bundles the GPL win32 build
`ffmpeg-n9.0.3-1-g968749fb26-win32-gpl-9.0.zip`:

- SHA-256: `979b5feb73fcaaf602f1900622594bf596595f7925a1c3f2b5fe29b8d2a3a39d`
- Binary and build scripts: <https://github.com/defisym/FFmpeg-Builds-Win32/releases/tag/autobuild-2026-11-28-19-44>
- FFmpeg source revision: <https://github.com/FFmpeg/FFmpeg/commit/968749fb26>
- Includes `librubberband`.

Both builds are distributed under GNU GPL version 3. The `LICENSE` and
`README.txt` are included beside the executables in the application resources.
When publishing an installer, publish or otherwise provide the corresponding
source alongside it as required by the GPL. The upstream FFmpeg tree alone is
not a complete source package for this build: include the exact linked library
sources, patches, license texts, and build instructions/configuration as well.

## yt-dlp

The Windows installers bundle the pinned `2026.11.23` x64 `yt-dlp.exe` or
x86 `yt-dlp_x86.exe` downloaded from the
[official yt-dlp release](https://github.com/yt-dlp/yt-dlp/releases). The build
script verifies it against the release's `SHA2-256SUMS` file. The standalone
executable includes GPLv3+ components; its corresponding source and notices
are available from the yt-dlp project. The installer includes the pinned
`LICENSE`, `THIRD_PARTY_LICENSES.txt`, and `BUILD-INFO.txt` alongside the binary.

## Upstream source links

- FFmpeg: <https://github.com/FFmpeg/FFmpeg>
- yt-dlp: <https://github.com/yt-dlp/yt-dlp>
- ONNX Runtime: <https://github.com/microsoft/onnxruntime>
- Supertonic Rust runtime: <https://github.com/TheoSlater/supertonic-rs>
- KorvaTTS: <https://github.com/dogenthq/KorvaTTS>
- SEA-G2P: <https://github.com/pnnbao97/sea-g2p>
- VieNeu-TTS: <https://github.com/pnnbao97/VieNeu-TTS>

VieNeu-TTS v3 Nano model and preset voices are downloaded at pinned revisions.
The VieNeu Nano inference and audio edge-trimming implementation follows
VieNeu-TTS (Apache-2.0); its license is included in `third_party/vieneu/LICENSE`.
SEA-G2P is Apache-2.0 licensed; its license is included in
`third_party/sea-g2p/LICENSE` and its Windows library is bundled with the app.

KorvaTTS model files are downloaded from the model author's Hugging Face
repository at a pinned revision and verified by SHA-256. The author describes
the model and voice styles as Apache-2.0 and lists PhoAudiobook as a training
source; see the upstream model license and dataset terms.
The ONNX adapter in Dubora is derived from `supertonic-ort-backend` 0.1.1
(MIT, Supertonic contributors). Tail cleanup is adapted from KorvaTTS 0.1.3;
its Apache-2.0 license and NOTICE are included in `third_party/korvatts/`.
Microsoft ONNX Runtime is MIT licensed and its license is included beside the
runtime in Windows builds.

### Supertonic Rust runtime — MIT License

Copyright (c) Supertonic contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

These are upstream project links. Complete corresponding source for the exact
bundled binaries and all dependencies has not been verified. Existing releases
use different binary versions and must be assessed separately.
