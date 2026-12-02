import AaoEngineBridge from './src/AaoEngineBridgeModule';

export type { AaoEngineBridgeNativeModule } from './src/AaoEngineBridgeModule';

export function getEngineVersion(): string {
  return AaoEngineBridge.getEngineVersion();
}
