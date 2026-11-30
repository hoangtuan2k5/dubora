# Changelog

All notable changes to Dubora are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The Windows release workflow reads the **latest numbered section** below for the
GitHub Release tag (`vMAJOR.MINOR.PATCH`) and release notes. Add a new version
heading when you want a new GitHub Release; `## [Unreleased]` is ignored.

## [Unreleased]

### Added

- Generate speech locally with VieNeu Nano, with 11 voices, favorites, voice preview, and 8–32 inference steps.

### Changed

- Replace KorvaTTS with VieNeu Nano in desktop settings; existing Korva selections migrate to the default VieNeu voice without deleting model caches.
- Build new Windows installers for x64 only.
- Replace `KorvaConfig` and the `Korva` provider with `VieNeuConfig` and `Vieneu` in the Rust core API. This is a breaking change for core library callers.

## [2.0.2] - 2026-11-30

### Changed

- Select and delete multiple library videos from list or grid view, and collapse the job monitor.
- Keep library operations bound to the displayed project and protect configuration updates between windows.

### Fixed

- Show the full YouTube quality label and correct the progress display.

## [2.0.1] - 2026-11-29

### Changed

- Organize desktop settings into four sections under the existing navigation.
- Preload upcoming speech clips to reduce pauses during live playback.

### Fixed

- Support FFmpeg versions that replace the filter_complex_script option.

## [2.0.0] - 2026-11-29

### Added

- Generate speech locally with KorvaTTS, configurable voice, workers, and inference steps.
- Preview dubbing while segments are generated, with buffering and a choice to save or stop.

### Changed

- Track output settings so changing the TTS provider, voice, or steps rebuilds the video.
- Require a verified signed tag before publishing a Windows release.
- Add `KorvaConfig` to `DubConfig` and a `Korva` provider variant. This is a breaking change for Rust core library callers.

### Fixed

- Bundle matching FFmpeg and yt-dlp architectures in Windows x86 installers.
- Request non-streaming JSON explicitly from OpenAI-compatible providers.
- Reduce subtitle translation and speech-planning batches when output is truncated or incomplete, preserving completed work.
- Reject duplicate or unexpected subtitle indexes in AI responses.
- Accept validated results when models wrap output in schema properties.

## [1.0.0] - 2026-11-28

### Added

- Select a Gemini model or an OpenAI-compatible Chat Completions provider for subtitle translation and Natural Voice.
- Configure an OpenAI-compatible base URL, model, and API key in desktop settings and the Rust CLI.
- Support signed Windows application updates.

### Changed

- Invalidate AI translation, speech-plan, and revision caches when the provider or model changes.
- Update the Rust core AI APIs to accept provider configuration instead of Gemini key lists. This is a breaking change for direct library callers.

## [0.2.4] - 2026-11-25

### Changed

- Update bundled FFmpeg to 9.1 and yt-dlp to 2026.11.23.
- Link upstream source references in release notes.

## [0.2.3] - 2026-11-25

### Changed

- Increase concurrent Azure TTS requests from four to eight when Natural Voice is disabled.
- Stagger retries after synthesis failures.

### Fixed

- Fall back to subtitle timing when Natural Voice semantic anchors are missing.

## [0.2.2] - 2026-11-01

Keep long-video audio builds within Windows command limits and resume completed
Gemini batches after an interrupted job.

### Fixed

- Mix at most 32 audio inputs per FFmpeg process and also bound quoted command length
- Preserve timeline gaps with sample-exact lossless PCM chunks and one final MP3 encode
- Checkpoint validated translation and Speech Plan batches and invalidate changed request context
- Resume small translation fallback batches without replaying completed large batches
- Retry transient Gemini failures at most three times while respecting supported Retry-After values

### Changed

- Keep temporary Windows build artifacts for three days
- Stage release assets in a draft and publish only after the reviewed third-party source archive passes verification

## [0.2.1] - 2026-09-14

Keep dense Natural Voice jobs inside the 1.13x cap, match companion subtitles
to complete spoken sentences, and fix GPU/version pronunciation.

### Fixed

- Spell dotted model versions such as Qwen 3.8 as `ba chấm tám` instead of thirty-eight
- Spell GPU SKUs such as RTX 4060 digit-by-digit (`bốn không sáu không`)
- Natural Voice companion `.vi-dub.srt` keeps whole sentences timed to speech, while display text preserves IPs, URLs, paths, and model numbers
- Pack unused same-island slack through fitted utterances so a later over-cap cue can stay within 1.13x
- Delay a fitted successor to feed unused following slack into a dense cue, and ignore setup prose such as "run properly" as a hard action anchor
- Allow 1 ms encoder rounding of `speechEnd` past the allocated slot instead of failing the mixer

## [0.2.0] - 2026-08-26

Natural Voice production cut: keep speech at or below 1.13x, publish duration-safe
jobs instead of fail-closing on unsatisfiable anchors, and ship the three
recommended Azure voices.

### Added

- Natural Voice speech plans with Gemini, source-aligned sync islands, and
  Dragon HD continuous (unanchored) utterances
- Recommended voices in the desktop picker and CLI help: Florian HD,
  `vi-VN-NamMinhNeural`, `vi-VN-HoaiMyNeural`
- Capability-aware delivery SSML: clause breaks, neural action prosody, HD
  `enhancePronunciation`
- Landing-pace variation on slack slots (neural rate contour; HD breaks only)
- Opt-in voiceover polish: ducked original bed, loudnorm toward -17 LUFS,
  80 Hz high-pass
- Pause-fit encoder tail recovery and mixer fades that do not cut speech
- Measured spillback into unused preceding same-island tails
- On-screen IP / URL / path deixis so spoken text can stay inside the tempo cap
  while display SRT stays unchanged

### Changed

- Time-stretch ceiling is 1.13x; P95 1.08 remains a quality target, not a gate
- Speech-plan cache is `gemini-speech-plan-v25`
- Azure SSML duration repair may use up to 20% rate before a concise rewrite

### Fixed

- Dragon HD no longer fail-closes the job when semantic anchors cannot be timed
- Incomplete Gemini concise-revision batches retry missing parts
- Stolen `nhấn Enter` tails are restored so the action stays inside the slot
- Duration-safe early tail-action drift no longer fail-closes an otherwise
  aligned Caddy-style render
- False hard anchors from commentary (`look pretty good`, `Open Router`,
  `I can open`)
- Invalid planner pauses drop instead of aborting the whole document
- One-millisecond over-slot ceil no longer trips reviewRequired

## [0.1.0] - 2026-07-11

First Dubora cut: shared Rust pipeline, Linux CLI, and Windows desktop app.

### Added

- `dubora-core` pipeline: clean rolling captions, Azure TTS, FFmpeg rubberband
  mix, video copy + AAC `vie` mux
- `dubora` Linux CLI with `--force`, `--force-tts`, `--translate`, and
  directory targets
- Windows Tauri 2 app with library, branded NSIS installer, and usage guide
- Azure voice list, styles, and IPv4/IPv6 spoken forms
- Gemini English-to-Vietnamese subtitle translation
- YouTube import with subtitle fallback and quality selection
- Companion `.vi-dub.srt` next to the dubbed MP4
- Video hub with embedded playback

### Fixed

- Stale TTS cache invalidation
- FFmpeg console windows and NVIDIA dGPU routing on Windows
- WebView2 black window during dub
- YouTube imports kept as MP4 with repaired subtitles

[Unreleased]: https://github.com/hoangtuan2k5/dubora/compare/v2.0.0...HEAD
[2.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v2.0.0
[1.0.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v1.0.0
[0.2.4]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.4
[0.2.3]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.3
[0.2.2]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.2
[0.2.1]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.1
[0.2.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.2.0
[0.1.0]: https://github.com/hoangtuan2k5/dubora/releases/tag/v0.1.0
