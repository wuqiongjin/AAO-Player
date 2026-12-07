import AaoEngineBridge from './src/AaoEngineBridgeModule';

export type { AaoEngineBridgeNativeModule } from './src/AaoEngineBridgeModule';

export const AudioKeySoundId = {
  Tap: 0,
  Flick: 1,
  Skill: 2,
  Slide: 3,
  Directional1: 4,
  Directional2: 5,
  Directional3: 6,
  Miss: 7,
} as const;

export type AudioKeySoundIdValue = (typeof AudioKeySoundId)[keyof typeof AudioKeySoundId];

export interface AudioStatus {
  backendName: string;
  sharingMode: string;
  performanceMode: string;
  sampleRate: number;
  framesPerBurst: number;
  estimatedLatencyMs: number;
  running: boolean;
  hardwareBacked: boolean;
  reconnectCount: number;
  songTimeSec: number;
  rawAudioTimeSec: number;
  hostTimeNs: number;
  playbackRate: number;
  userOffsetMs: number;
  isPlaying: boolean;
}

export function getEngineVersion(): string {
  return AaoEngineBridge.getEngineVersion();
}

export function startAudio(): boolean {
  return AaoEngineBridge.audioStart();
}

export function stopAudio(): void {
  AaoEngineBridge.audioStop();
}

export function triggerKeySound(id: AudioKeySoundIdValue, gain = 1.0): boolean {
  return AaoEngineBridge.audioTriggerKeySound(id, gain);
}

export function setSlideHoldLoop(active: boolean): void {
  AaoEngineBridge.audioSetSlideHoldLoop(active);
}

export function setMetronome(enabled: boolean, bpm = 120, beatsPerBar = 4): void {
  AaoEngineBridge.audioSetMetronome(enabled, bpm, beatsPerBar);
}

export function setKeySoundEnabled(enabled: boolean): void {
  AaoEngineBridge.audioSetKeySoundEnabled(enabled);
}

export function setUserOffsetMs(offsetMs: number): void {
  AaoEngineBridge.audioSetUserOffsetMs(offsetMs);
}

export function getAudioStatus(): AudioStatus {
  return JSON.parse(AaoEngineBridge.audioGetStatusJson()) as AudioStatus;
}

/**
 * 把构建期嵌入的 `aao-packs/` 复制到应用私有目录，返回 `packs/bundled` 绝对路径。
 * 未嵌入素材（release 且未开 AAO_EMBED_ASSETS）时返回空串。
 */
export function ensureBundledPacks(): Promise<string> {
  return AaoEngineBridge.ensureBundledPacks();
}
