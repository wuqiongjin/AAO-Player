import { requireNativeModule } from 'expo-modules-core';

export interface AaoEngineBridgeNativeModule {
  getEngineVersion(): string;
}

const AaoEngineBridge = requireNativeModule<AaoEngineBridgeNativeModule>('AaoEngineBridge');

export default AaoEngineBridge;
