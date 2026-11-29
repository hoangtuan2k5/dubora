import type { LivePlayback } from "./tauri";

export function liveAudioAt(state: LivePlayback, time: number) {
  return {
    waiting: state.bufferedThrough != null && time >= state.bufferedThrough - 0.03,
    preload: state.clips.filter((clip) => clip.end > time && clip.start <= time + 15),
    clips: state.clips.filter((clip) => time >= clip.start && time < clip.end),
  };
}
