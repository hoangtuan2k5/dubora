# KorvaTTS and live playback

In desktop settings, select **KorvaTTS** to generate Vietnamese speech locally
without an Azure key. The first use downloads approximately 380 MiB of model
files from Hugging Face into `<project root>/work/.models/`; subsequent runs
reuse them. Dubora pins and verifies each file with SHA-256. An internet
connection is needed for the initial download.

Select a voice, 1–8 simultaneous segments, and 16–32 inference steps. More
workers can use substantially more memory and do not always improve speed.
The default is two workers and 16 steps. Natural Voice currently requires Azure;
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
its full path before starting Dubora. The desktop setting currently does not
change the Linux CLI provider.
