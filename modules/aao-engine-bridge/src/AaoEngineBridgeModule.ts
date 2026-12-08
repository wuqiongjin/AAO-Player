import { requireNativeModule } from 'expo-modules-core';

export interface AaoEngineBridgeNativeModule {
  getEngineVersion(): string;
  audioStart(): boolean;
  audioStop(): void;
  audioTriggerKeySound(id: number, gain: number): boolean;
  audioSetSlideHoldLoop(active: boolean): void;
  audioSetMetronome(enabled: boolean, bpm: number, beatsPerBar: number): void;
  audioSetKeySoundEnabled(enabled: boolean): void;
  audioSetUserOffsetMs(offsetMs: number): void;
  audioLoadKeySound(id: number, path: string): Promise<boolean>;
  audioLoadSlideHoldLoop(path: string): Promise<boolean>;
  audioLoadBgm(path: string): Promise<number>;
  audioPlay(): void;
  audioPause(): void;
  audioSeek(songTimeSec: number, bgmGateSec: number): void;
  audioSetRate(rate: number): void;
  audioSetBgmVolume(volume: number): void;
  audioSetSeVolume(volume: number): void;
  audioUnloadBgm(): void;
  audioGetStatusJson(): string;
  ensureBundledPacks(): Promise<string>;
  renderSessionStart(): boolean;
  renderSessionStop(): void;
  renderLoadPacksJson(packsJson: string): Promise<boolean>;
  renderLoadChartFile(chartPath: string, ruleProfile: number): Promise<boolean>;
  renderClearChart(): void;
  renderUpdateConfigJson(configJson: string): boolean;
}

const AaoEngineBridge = requireNativeModule<AaoEngineBridgeNativeModule>('AaoEngineBridge');

export default AaoEngineBridge;
