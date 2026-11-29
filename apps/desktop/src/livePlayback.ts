import type { LivePlayback } from "./tauri";

export function liveAudioAt(state: LivePlayback, time: number) {
  return {
    waiting: state.bufferedThrough != null && time >= state.bufferedThrough - 0.03,
    clips: state.clips.filter((clip) => time >= clip.start && time < clip.end),
  };
}
