import React from 'react';
import { AppState, BackHandler, type AppStateStatus } from 'react-native';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import {
  AudioKeySoundId,
  type GameplayLifecycleEventPayload,
  pauseBgm,
  playBgm,
  startAudio,
  startRenderSession,
  triggerKeySound,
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
    judgePreset: 'comfortable',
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

describe('Gameplay resume 3-2-1 countdown (Issue 21)', () => {
  let appStateListener: ((next: AppStateStatus) => void) | null = null;
  let backListener: (() => boolean | null | undefined) | null = null;
  let appStateSpy: jest.SpyInstance;
  let backSpy: jest.SpyInstance;

  beforeEach(() => {
    jest.useFakeTimers();
    jest.clearAllMocks();
    capturedOnLifecycleEvent = undefined;
    appStateListener = null;
    backListener = null;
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

    backSpy = jest
      .spyOn(BackHandler, 'addEventListener')
      .mockImplementation((eventName, handler) => {
        if (eventName === 'hardwareBackPress') {
          backListener = () => (handler as () => boolean | null | undefined)();
        }
        return { remove: jest.fn() };
      });
  });

  afterEach(() => {
    appStateSpy.mockRestore();
    backSpy.mockRestore();
    jest.useRealTimers();
  });

  async function renderAndWaitBoot() {
    const view = await render(<GameplayScreen />);
    await waitFor(() => expect(capturedOnLifecycleEvent).toBeDefined());
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    return view;
  }

  it('starts initial playback directly without running the 3-2-1 countdown', async () => {
    await renderAndWaitBoot();

    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(triggerKeySound).not.toHaveBeenCalled();
  });

  it('runs a 1.5s (3x500ms) countdown with 3 ticks and calls playBgm only at zero', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();
    jest.mocked(triggerKeySound).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    expect(screen.getByText('继续播放')).toBeTruthy();

    await fireEvent.press(screen.getByText('继续播放'));

    // Step 3 starts immediately: 1st tick plays, BGM still frozen.
    expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();
    expect(screen.getByTestId('resume-countdown-number').props.children).toBe(3);
    expect(triggerKeySound).toHaveBeenCalledTimes(1);
    expect(triggerKeySound).toHaveBeenLastCalledWith(AudioKeySoundId.Countdown, 0.72);
    expect(playBgm).not.toHaveBeenCalled();

    // 500ms -> Step 2 (still base G5 tone)
    await act(async () => {
      jest.advanceTimersByTime(500);
    });
    expect(screen.getByTestId('resume-countdown-number').props.children).toBe(2);
    expect(triggerKeySound).toHaveBeenCalledTimes(2);
    expect(triggerKeySound).toHaveBeenLastCalledWith(AudioKeySoundId.Countdown, 0.72);
    expect(playBgm).not.toHaveBeenCalled();

    // 1000ms -> Step 1 (elevated C6 final tone)
    await act(async () => {
      jest.advanceTimersByTime(500);
    });
    expect(screen.getByTestId('resume-countdown-number').props.children).toBe(1);
    expect(triggerKeySound).toHaveBeenCalledTimes(3);
    expect(triggerKeySound).toHaveBeenLastCalledWith(AudioKeySoundId.CountdownFinal, 0.72);
    expect(playBgm).not.toHaveBeenCalled();

    // 1500ms -> Zero: overlay closes, playBgm fires, NO 4th tick sound.
    await act(async () => {
      jest.advanceTimersByTime(500);
    });
    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(triggerKeySound).toHaveBeenCalledTimes(3);
    expect(playBgm).toHaveBeenCalledTimes(1);
  });

  it('cancels countdown and returns to pause modal on native backgroundPaused mid-countdown', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();
    jest.mocked(pauseBgm).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    await fireEvent.press(screen.getByText('继续播放'));
    expect(screen.getByTestId('resume-countdown-number').props.children).toBe(3);

    await act(async () => {
      jest.advanceTimersByTime(500);
    });
    expect(screen.getByTestId('resume-countdown-number').props.children).toBe(2);

    await act(async () => {
      capturedOnLifecycleEvent!({
        nativeEvent: { type: 'backgroundPaused', detail: 'activity_paused' },
      });
    });

    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(screen.getByText('继续播放')).toBeTruthy();

    // Advancing past original 1500ms must NOT resume BGM.
    await act(async () => {
      jest.advanceTimersByTime(2000);
    });
    expect(playBgm).not.toHaveBeenCalled();
  });

  it('cancels countdown and returns to pause modal on AppState background and inactive', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();

    for (const nextState of ['inactive', 'background'] as const) {
      await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
      await fireEvent.press(screen.getByText('继续播放'));
      expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();

      await act(async () => {
        appStateListener?.(nextState);
      });

      expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
      expect(screen.getByText('继续播放')).toBeTruthy();

      await act(async () => {
        jest.advanceTimersByTime(2000);
      });
      expect(playBgm).not.toHaveBeenCalled();

      // Resume fully to reset for next state iteration.
      await fireEvent.press(screen.getByText('继续播放'));
      await act(async () => {
        jest.advanceTimersByTime(1500);
      });
      jest.mocked(playBgm).mockClear();
    }
  });

  it('cancels countdown and returns to pause modal on Modal onRequestClose and hardware back', async () => {
    const view = await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();

    // 1. Hardware back handler path
    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    await fireEvent.press(screen.getByText('继续播放'));
    expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();

    await act(async () => {
      backListener?.();
    });

    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(screen.getByText('继续播放')).toBeTruthy();

    // 2. Countdown overlay passes touches through (pointerEvents="none") for track pre-holding
    await fireEvent.press(screen.getByText('继续播放'));
    const overlay = screen.getByTestId('resume-countdown-overlay');
    expect(overlay.props.pointerEvents).toBe('none');
    expect(screen.queryByTestId('gameplay-overlay-modal')).toBeNull();

    await act(async () => {
      backListener?.();
    });

    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(screen.getByText('继续播放')).toBeTruthy();

    await act(async () => {
      jest.advanceTimersByTime(2000);
    });
    expect(playBgm).not.toHaveBeenCalled();
  });

  it('allows tapping top-right pause hitbox during 3-2-1 to cancel and re-open pause modal', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    await fireEvent.press(screen.getByText('继续播放'));
    expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(screen.getByText('继续播放')).toBeTruthy();

    await act(async () => {
      jest.advanceTimersByTime(2000);
    });
    expect(playBgm).not.toHaveBeenCalled();
  });

  it('does not run countdown on restart from pause modal', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();
    jest.mocked(triggerKeySound).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    await fireEvent.press(screen.getByText('重头开始'));

    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(triggerKeySound).not.toHaveBeenCalled();
    expect(playBgm).toHaveBeenCalledTimes(1);
  });

  it('does not run countdown when song is already finished', async () => {
    await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();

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
      judgePreset: 'comfortable',
      isPractice: false,
    });

    await act(async () => {
      capturedOnLifecycleEvent!({
        nativeEvent: { type: 'finished', detail: resultJson },
      });
    });

    await fireEvent.press(screen.getByText('继续播放'));
    expect(screen.queryByTestId('resume-countdown-overlay')).toBeNull();
    expect(playBgm).not.toHaveBeenCalled();
  });

  it('cleans up countdown timer on unmount so playBgm never fires after unmount', async () => {
    const view = await renderAndWaitBoot();
    jest.mocked(playBgm).mockClear();

    await act(async () => {
      capturedOnLifecycleEvent!({ nativeEvent: { type: 'pauseRequested', detail: '' } });
    });
    await fireEvent.press(screen.getByText('继续播放'));
    expect(screen.getByTestId('resume-countdown-overlay')).toBeTruthy();

    await view.unmount();
    await act(async () => {
      jest.advanceTimersByTime(2000);
    });
    expect(playBgm).not.toHaveBeenCalled();
  });
});
