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
  audioGetStatusJson(): string;
  ensureBundledPacks(): Promise<string>;
}

const AaoEngineBridge = requireNativeModule<AaoEngineBridgeNativeModule>('AaoEngineBridge');

export default AaoEngineBridge;
