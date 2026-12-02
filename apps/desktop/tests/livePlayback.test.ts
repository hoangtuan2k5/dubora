import assert from "node:assert/strict";
import { test } from "node:test";
import { liveAudioAt } from "../src/livePlayback.ts";
import type { LivePlayback } from "../src/tauri.ts";

const state: LivePlayback = {
  id: "live-1", jobId: "job-1", video: "lesson.mp4",
  playback: { videoPath: "/lesson.mp4", cues: [] },
  clips: [
    { index: 1, path: "/1.mp3", start: 2, end: 4 },
    { index: 2, path: "/2.mp3", start: 3.8, end: 5 },
  ],
  bufferedThrough: 7, generationDone: false, saveVideo: false,
  background: false, decisionMade: false, outputSaved: false, error: null,
};

test("buffers before ungenerated audio, including after a seek", () => {
  assert.equal(liveAudioAt(state, 6.8).waiting, false);
  assert.equal(liveAudioAt(state, 6.98).waiting, true);
  assert.equal(liveAudioAt(state, 30).waiting, true);
  assert.equal(liveAudioAt({ ...state, bufferedThrough: null }, 30).waiting, false);
});

test("plays only clips at the current time, including overlapping speech", () => {
  assert.deepEqual(liveAudioAt(state, 1).clips.map((clip) => clip.index), []);
  assert.deepEqual(liveAudioAt(state, 2).clips.map((clip) => clip.index), [1]);
  assert.deepEqual(liveAudioAt(state, 3.9).clips.map((clip) => clip.index), [1, 2]);
  assert.deepEqual(liveAudioAt(state, 4).clips.map((clip) => clip.index), [2]);
  assert.deepEqual(liveAudioAt(state, 5).clips.map((clip) => clip.index), []);
});

test("preloads upcoming clips and drops clips after playback or a seek", () => {
  assert.deepEqual(liveAudioAt(state, 0).preload.map((clip) => clip.index), [1, 2]);
  assert.deepEqual(liveAudioAt(state, 4).preload.map((clip) => clip.index), [2]);
  assert.deepEqual(liveAudioAt(state, 20).preload, []);
  assert.deepEqual(liveAudioAt(state, 1).preload.map((clip) => clip.index), [1, 2]);
});
