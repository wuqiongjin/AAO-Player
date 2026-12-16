import React from 'react';
import { BackHandler } from 'react-native';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import { pauseBgm, startAudio, startRenderSession, stopRenderSession, unloadBgm } from 'aao-engine-bridge';

const mockBack = jest.fn();
const mockRouter = { back: mockBack };
const mockBeforeRemoveListeners: Array<(e: { preventDefault: () => void }) => void> = [];
const mockNavigation = {
  addListener: (event: string, cb: (e: { preventDefault: () => void }) => void) => {
    if (event === 'beforeRemove') {
      mockBeforeRemoveListeners.push(cb);
    }
    return () => {
      const idx = mockBeforeRemoveListeners.indexOf(cb);
      if (idx >= 0) mockBeforeRemoveListeners.splice(idx, 1);
    };
  },
};
const mockStackScreens: Array<{ name: string; options?: Record<string, unknown> }> = [];

jest.mock('expo-router', () => {
  const StackComponent = ({ children }: { children?: React.ReactNode }) => children;
  StackComponent.Screen = (props: { name: string; options?: Record<string, unknown> }) => {
    mockStackScreens.push(props);
    return null;
  };
  return {
    Stack: StackComponent,
    useRouter: () => mockRouter,
    useLocalSearchParams: () => ({ chart: '150030' }),
    useNavigation: () => mockNavigation,
  };
});

jest.mock('expo-status-bar', () => ({
  StatusBar: () => null,
}));

jest.mock('react-native-safe-area-context', () => ({
  SafeAreaProvider: ({ children }: { children?: React.ReactNode }) => children,
  useSafeAreaInsets: () => ({ top: 0, right: 0, bottom: 0, left: 0 }),
}));

jest.mock('aao-engine-bridge', () => ({
  AaoGameplayView: () => null,
  DEFAULT_RENDER_CONFIG: {
    noteSpeed: 9.5,
    noteSize: 1.0,
    laneWidthScale: 1.0,
    judgementLineY: 0,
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
  unloadBgm: jest.fn(),
  updateRenderConfig: jest.fn(),
}));

import RootLayout from '../app/_layout';
import GameplayScreen from '../app/play';

describe('Gameplay navigation & edge-swipe back guard (Issue 18)', () => {
  let backPressHandler: (() => boolean) | null = null;
  let addEventListenerSpy: jest.SpyInstance;

  beforeEach(() => {
    jest.clearAllMocks();
    mockBeforeRemoveListeners.length = 0;
    mockStackScreens.length = 0;
    backPressHandler = null;
    jest.mocked(startAudio).mockReturnValue(true);
    jest.mocked(startRenderSession).mockReturnValue(true);

    addEventListenerSpy = jest
      .spyOn(BackHandler, 'addEventListener')
      .mockImplementation((_event, handler) => {
        backPressHandler = handler as () => boolean;
        return { remove: jest.fn() };
      });
  });

  afterEach(() => {
    addEventListenerSpy.mockRestore();
  });

  it('disables iOS interactive pop gesture on the play route in RootLayout', async () => {
    await render(<RootLayout />);
    const playScreen = mockStackScreens.find((s) => s.name === 'play');
    expect(playScreen).toBeDefined();
    expect(playScreen?.options?.gestureEnabled).toBe(false);
  });

  it('intercepts Android BackHandler during gameplay to pause instead of exiting', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(backPressHandler).not.toBeNull());

    let handled = false;
    await act(async () => {
      handled = backPressHandler!();
    });

    expect(handled).toBe(true);
    expect(pauseBgm).toHaveBeenCalled();
    expect(mockBack).not.toHaveBeenCalled();
    expect(screen.getByText('退出打歌页')).toBeTruthy();
  });

  it('blocks navigation beforeRemove during gameplay, pauses, and only allows exit via pause menu', async () => {
    await render(<GameplayScreen />);
    await waitFor(() => expect(mockBeforeRemoveListeners.length).toBeGreaterThan(0));

    const preventDefault = jest.fn();
    await act(async () => {
      mockBeforeRemoveListeners[0]({ preventDefault });
    });

    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(pauseBgm).toHaveBeenCalled();
    expect(mockBack).not.toHaveBeenCalled();

    // Pressing "退出打歌页" explicitly permits exit and navigates back.
    await fireEvent.press(screen.getByText('退出打歌页'));
    expect(stopRenderSession).toHaveBeenCalled();
    expect(unloadBgm).toHaveBeenCalled();
    expect(mockBack).toHaveBeenCalledTimes(1);

    const preventDefaultAfterExit = jest.fn();
    await act(async () => {
      mockBeforeRemoveListeners[0]({ preventDefault: preventDefaultAfterExit });
    });
    expect(preventDefaultAfterExit).not.toHaveBeenCalled();
  });
});
