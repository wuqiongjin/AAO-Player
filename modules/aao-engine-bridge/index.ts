import AaoEngineBridge from './src/AaoEngineBridgeModule';

export type { AaoEngineBridgeNativeModule } from './src/AaoEngineBridgeModule';
export {
  AaoGameplayView,
  type AaoGameplayViewProps,
  type GameplayLifecycleEventPayload,
  type GameplayLifecycleEventType,
} from './src/AaoGameplayView';

export const AudioKeySoundId = {
  Tap: 0,
  Flick: 1,
  Skill: 2,
  Slide: 3,
  Directional1: 4,
  Directional2: 5,
  Directional3: 6,
  Miss: 7,
  Great: 8,
  Good: 9,
  Stage: 10,
  Countdown: 11,
  CountdownFinal: 12,
} as const;

export type AudioKeySoundIdValue = (typeof AudioKeySoundId)[keyof typeof AudioKeySoundId];

export const RuleProfileCode = {
  Aao: 0,
  BestdoriStandard: 1,
} as const;

export type RuleProfileCodeValue = (typeof RuleProfileCode)[keyof typeof RuleProfileCode];

export type JudgePresetValue = 'comfortable' | 'official' | 'strict';
export type SlideRuleModeValue = 'officialSingleFinger' | 'multiFingerZone' | 'noTailRelease';
export type FlickSwipeModeValue = 'freshTouchOnly' | 'allowSlideThrough';
export type AchievementValue = 'allPerfect' | 'fullCombo' | 'clear' | 'fail';

export interface JudgeSessionResult {
  judgePreset: JudgePresetValue;
  ruleProfile: 'aao' | 'bestdoriStandard';
  isPractice: boolean;
  playbackRate: number;
  startSeconds: number;
  invincible: boolean;
  adjacentLaneAntiSteal: boolean;
  slideRuleMode: SlideRuleModeValue;
  flickSwipeMode: FlickSwipeModeValue;
  achievement: AchievementValue;
  totalNotes: number;
  perfect: number;
  great: number;
  good: number;
  bad: number;
  miss: number;
  maxCombo: number;
  score: number;
  life: number;
  maxLife: number;
  fastCount: number;
  slowCount: number;
  meanOffsetMs: number;
}

export interface RenderConfig {
  noteSpeed: number;
  noteSize: number;
  laneWidthScale: number;
  /** Absolute judgement-line depth (`y / viewportHeight`); `null` keeps the calibrated tier default. */
  judgementLineY: number | null;
  mirror: boolean;
  autoPlay: boolean;
  autoKeySounds: boolean;
  showDebugHud: boolean;
  slideOpacity: number;
  bgBrightness: number;
  simultaneousClickLines: boolean;
  judgePreset: JudgePresetValue;
  adjacentLaneAntiSteal: boolean;
  showFastSlow: boolean;
  invincible: boolean;
  practiceMode: boolean;
  startSeconds: number;
  slideRuleMode: SlideRuleModeValue;
  flickSwipeMode: FlickSwipeModeValue;
}

export const DEFAULT_RENDER_CONFIG: RenderConfig = {
  noteSpeed: 9.5,
  noteSize: 1.0,
  laneWidthScale: 1.0,
  judgementLineY: null,
  mirror: false,
  autoPlay: true,
  autoKeySounds: true,
  showDebugHud: true,
  slideOpacity: 0.8,
  bgBrightness: 1.0,
  simultaneousClickLines: true,
  judgePreset: 'comfortable',
  adjacentLaneAntiSteal: true,
  showFastSlow: true,
  invincible: false,
  practiceMode: false,
  startSeconds: 0,
  slideRuleMode: 'officialSingleFinger',
  flickSwipeMode: 'freshTouchOnly',
};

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

export function loadKeySound(id: AudioKeySoundIdValue, path: string): Promise<boolean> {
  return AaoEngineBridge.audioLoadKeySound(id, path);
}

export function loadSlideHoldLoop(path: string): Promise<boolean> {
  return AaoEngineBridge.audioLoadSlideHoldLoop(path);
}

export function loadBgm(path: string): Promise<number> {
  return AaoEngineBridge.audioLoadBgm(path);
}

export function playBgm(): void {
  AaoEngineBridge.audioPlay();
}

export function pauseBgm(): void {
  AaoEngineBridge.audioPause();
}

export function seekBgm(songTimeSec: number, bgmGateSec = 0): void {
  AaoEngineBridge.audioSeek(songTimeSec, bgmGateSec);
}

export function setPlaybackRate(rate: number): void {
  AaoEngineBridge.audioSetRate(rate);
}

export function setBgmVolume(volume: number): void {
  AaoEngineBridge.audioSetBgmVolume(volume);
}

export function setSeVolume(volume: number): void {
  AaoEngineBridge.audioSetSeVolume(volume);
}

export function unloadBgm(): void {
  AaoEngineBridge.audioUnloadBgm();
}

export function getAudioStatus(): AudioStatus {
  return JSON.parse(AaoEngineBridge.audioGetStatusJson()) as AudioStatus;
}

export function ensureBundledPacks(): Promise<string> {
  return AaoEngineBridge.ensureBundledPacks();
}

export function startRenderSession(): boolean {
  return AaoEngineBridge.renderSessionStart();
}

export function stopRenderSession(): void {
  AaoEngineBridge.renderSessionStop();
}

export function loadRenderPacks(packs: object): Promise<boolean> {
  return AaoEngineBridge.renderLoadPacksJson(JSON.stringify(packs));
}

export function loadRenderChartFile(
  chartPath: string,
  ruleProfile: RuleProfileCodeValue = RuleProfileCode.Aao,
): Promise<boolean> {
  return AaoEngineBridge.renderLoadChartFile(chartPath, ruleProfile);
}

export function clearRenderChart(): void {
  AaoEngineBridge.renderClearChart();
}

export function updateRenderConfig(config: RenderConfig): boolean {
  return AaoEngineBridge.renderUpdateConfigJson(JSON.stringify(config));
}
