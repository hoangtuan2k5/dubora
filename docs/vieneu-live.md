# VieNeu Nano and live playback

In desktop settings, select **VieNeu Nano** to generate Vietnamese speech locally
without an Azure key. The first use downloads approximately 330 MiB of model
files from Hugging Face into `<project root>/work/.models/`; subsequent runs
reuse them. Dubora pins and verifies each file with SHA-256. An internet
connection is needed for the initial download.

Select any of the 11 preset voices and 8–32 inference steps. The default is 16 steps. Favorite voices are saved in settings, and the preview button generates the selected voice with the selected step count. Natural Voice currently requires Azure;
subtitle translation still requires the configured AI provider.

Enable live playback in settings to watch the source video while its voice
segments are generated. The player pauses to buffer when it reaches a segment
that is not ready; processing speed depends on the machine and the text. Seeking
to an ungenerated position also waits for that audio. Live playback uses
standard voice generation and is unavailable with Natural Voice.

The player includes a **Lưu video** checkbox. If checked, Dubora saves the
video after playback ends. Otherwise, it asks whether to save at the end.
Closing the player offers a choice to keep processing the current video in the
background or stop it; if processing continues, an unchecked video prompts
for a save decision once its voice generation finishes. Stopping waits for the
current generation or FFmpeg operation to finish. Choosing not to save leaves
existing output videos untouched; reusable intermediate audio remains in
`work/`. When a video is saved, it and its companion SRT are written to
`outputs/`.

The live preview does not apply the optional EQ or loudness normalization;
those options are applied when saving the final video. When enabled, the
original audio bed is played quietly during preview.

The Windows installer bundles ONNX Runtime. For a Linux development build,
install a compatible ONNX Runtime 1.22 library and set `ORT_DYLIB_PATH` to
its full path; set `VIENEU_G2P` to the SEA-G2P native library before starting Dubora. The desktop setting currently does not
change the Linux CLI provider.
