import { requireNativeViewManager } from 'expo-modules-core';
import type { ViewProps } from 'react-native';

export type GameplayLifecycleEventType = 'ready' | 'paused' | 'pauseRequested' | 'backgroundPaused' | 'finished' | 'failed' | 'error';

export interface GameplayLifecycleEventPayload {
  type: GameplayLifecycleEventType;
  detail: string;
}

export interface AaoGameplayViewProps extends ViewProps {
  /** 仅离散生命周期回调（Ready / Paused / Finished / Failed / Error），绝不逐帧触发。 */
  onLifecycleEvent?: (event: { nativeEvent: GameplayLifecycleEventPayload }) => void;
}

const NativeGameplayView = requireNativeViewManager<AaoGameplayViewProps>('AaoEngineBridge');

export function AaoGameplayView(props: AaoGameplayViewProps) {
  return <NativeGameplayView {...props} />;
}
