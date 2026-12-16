import React from 'react';
import { AppState, type AppStateStatus } from 'react-native';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import {
  type GameplayLifecycleEventPayload,
  pauseBgm,
  playBgm,
  startAudio,
  startRenderSession,
} from 'aao-engine-bridge';

const mockBack = jest.fn();
const mockRouter = { back: mockBack };
const mockNavigation = {
  addListener: jest.fn(() => jest.fn()),
};

let capturedOnLifecycleEvent:
  | ((event: { nativeEvent: GameplayLifecycleEventPayload }) => void)
  | undefined;

jest.mock('expo-router', () => ({
  useRouter: () => mockRouter,
  useLocalSearchParams: () => ({ chart: '150030' }),
  useNavigation: () => mockNavigation,
}));

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, right: 0, bottom: 0, left: 0 }),
}));

jest.mock('aao-engine-bridge', () => ({
  AaoGameplayView: (props: {
    onLifecycleEvent?: (event: { nativeEvent: GameplayLifecycleEventPayload }) => void;
  }) => {
    capturedOnLifecycleEvent = props.onLifecycleEvent;
    return null;
  },
  AudioKeySoundId: {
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
  },
  DEFAULT_RENDER_CONFIG: {
    noteSpeed: 9.5,
    noteSize: 1.0,
    laneWidthScale: 1.0,
    judgementLineY: null,
    mirror: false,
    simultaneousClickLines: true,
    slideOpacity: 0.72,
    autoPlay: false,
    judgePreset: 0,
    showFastSlow: true,
    adjacentLaneAntiSteal: true,
    invincible: false,
    startSeconds: 0,
  },
  RuleProfileCode: { Aao: 0, BestdoriStandard: 1 },
  ensureBundledPacks: jest.fn().mockResolvedValue(''),
  loadBgm: jest.fn().mockResolvedValue(0),
  loadKeySound: jest.fn(),
  loadRenderChartFile: jest.fn().mockResolvedValue(true),
  loadRenderPacks: jest.fn().mockResolvedValue(undefined),
  loadSlideHoldLoop: jest.fn(),
  pauseBgm: jest.fn(),
  playBgm: jest.fn(),
  seekBgm: jest.fn(),
  setPlaybackRate: jest.fn(),
  startAudio: jest.fn().mockReturnValue(true),
  startRenderSession: jest.fn().mockReturnValue(true),
  stopRenderSession: jest.fn(),
  triggerKeySound: jest.fn().mockReturnValue(true),
  unloadBgm: jest.fn(),
  updateRenderConfig: jest.fn(),
}));

import GameplayScreen from '../app/play';

describe('Gameplay background / focus-loss auto-pause (Issue 20)', () => {
  let appStateListener: ((next: AppStateStatus) => void) | null = null;
  let appStateSpy: jest.SpyInstance;

  beforeEach(() => {
    jest.clearAllMocks();
    capturedOnLifecycleEvent = undefined;
    appStateListener = null;
    jest.mocked(startAudio).mockReturnValue(true);
    jest.mocked(startRenderSession).mockReturnValue(true);

    appStateSpy = jest
      .spyOn(AppState, 'addEventListener')
      .mockImplementation((type, listener) => {
        if (type === 'change') {
          appStateListener = listener as (next: AppStateStatus) => void;
        }
        return { remove: jest.fn() };
      });
  });

  afterEach(() => {
    appStateSpy.mockRestore();
  });

  it('pauses and opens pause modal on native backgroundPaused event without auto-resuming on active', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(capturedOnLifecycleEvent).toBeDefined());
    // Wait for boot() async completion so loadingChartRef becomes false.
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    jest.mocked(pauseBgm).mockClear();
    jest.mocked(playBgm).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({
        nativeEvent: { type: 'backgroundPaused', detail: 'activity_paused' },
      });
    });

    expect(pauseBgm).toHaveBeenCalledTimes(1);
    expect(screen.getByText('继续播放')).toBeTruthy();

    // Returning to foreground must keep pause modal open and NOT auto-resume BGM.
    await act(async () => {
      appStateListener?.('active');
    });
    expect(playBgm).not.toHaveBeenCalled();
    expect(screen.getByText('继续播放')).toBeTruthy();

    // User manually tapping "继续播放" starts 3-2-1 countdown and resumes playback at zero.
    jest.useFakeTimers();
    try {
      await fireEvent.press(screen.getByText('继续播放'));
      expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();
      expect(playBgm).not.toHaveBeenCalled();

      await act(async () => {
        jest.advanceTimersByTime(1500);
      });
      expect(playBgm).toHaveBeenCalledTimes(1);
    } finally {
      jest.useRealTimers();
    }
  });

  it('pauses and opens pause modal on AppState background/inactive fallback', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(appStateListener).not.toBeNull());

    jest.mocked(pauseBgm).mockClear();
    jest.mocked(playBgm).mockClear();

    await act(async () => {
      appStateListener!('background');
    });

    expect(pauseBgm).toHaveBeenCalledTimes(1);
    expect(screen.getByText('继续播放')).toBeTruthy();

    await act(async () => {
      appStateListener!('active');
    });
    expect(playBgm).not.toHaveBeenCalled();
  });

  it('does not open pause modal on generic paused lifecycle event (protects chart switching)', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(capturedOnLifecycleEvent).toBeDefined());

    await act(async () => {
      capturedOnLifecycleEvent!({
        nativeEvent: { type: 'paused', detail: '' },
      });
    });

    expect(screen.queryByText('继续播放')).toBeNull();
  });

  it('preserves finished result modal when backgrounded after song end', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(capturedOnLifecycleEvent).toBeDefined());

    const resultJson = JSON.stringify({
      score: 1000000,
      maxCombo: 100,
      perfect: 100,
      great: 0,
      good: 0,
      bad: 0,
      miss: 0,
      fastCount: 0,
      slowCount: 0,
      meanOffsetMs: 0,
      life: 1000,
      maxLife: 1000,
      achievement: 'allPerfect',
      judgePreset: 'comfort',
      isPractice: false,
    });

    await act(async () => {
      capturedOnLifecycleEvent!({
        nativeEvent: { type: 'finished', detail: resultJson },
      });
    });
    expect(screen.getByText('ALL PERFECT')).toBeTruthy();

    jest.mocked(pauseBgm).mockClear();
    await act(async () => {
      appStateListener?.('background');
      appStateListener?.('active');
    });

    expect(pauseBgm).not.toHaveBeenCalled();
    expect(screen.getByText('ALL PERFECT')).toBeTruthy();
  });
});
