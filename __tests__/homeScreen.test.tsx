import { fireEvent, render, screen, waitFor } from '@testing-library/react-native';
import {
  AudioKeySoundId,
  ensureBundledPacks,
  getAudioStatus,
  getEngineVersion,
  loadBgm,
  playBgm,
  setMetronome,
  setSlideHoldLoop,
  startAudio,
  stopAudio,
  triggerKeySound,
} from 'aao-engine-bridge';
import HomeScreen from '../app/index';

jest.mock('aao-engine-bridge', () => ({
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
  },
  getEngineVersion: jest.fn(),
  startAudio: jest.fn(),
  stopAudio: jest.fn(),
  triggerKeySound: jest.fn(),
  setSlideHoldLoop: jest.fn(),
  setMetronome: jest.fn(),
  setKeySoundEnabled: jest.fn(),
  setUserOffsetMs: jest.fn(),
  getAudioStatus: jest.fn(),
  ensureBundledPacks: jest.fn(),
  loadKeySound: jest.fn(),
  loadSlideHoldLoop: jest.fn(),
  loadBgm: jest.fn(),
  playBgm: jest.fn(),
  pauseBgm: jest.fn(),
  seekBgm: jest.fn(),
  setPlaybackRate: jest.fn(),
  setBgmVolume: jest.fn(),
  setSeVolume: jest.fn(),
  unloadBgm: jest.fn(),
}));

const mockedGetEngineVersion = jest.mocked(getEngineVersion);
const mockedStartAudio = jest.mocked(startAudio);
const mockedStopAudio = jest.mocked(stopAudio);
const mockedTriggerKeySound = jest.mocked(triggerKeySound);
const mockedSetSlideHoldLoop = jest.mocked(setSlideHoldLoop);
const mockedSetMetronome = jest.mocked(setMetronome);
const mockedGetAudioStatus = jest.mocked(getAudioStatus);
const mockedEnsureBundledPacks = jest.mocked(ensureBundledPacks);
const mockedLoadBgm = jest.mocked(loadBgm);
const mockedPlayBgm = jest.mocked(playBgm);

describe('HomeScreen', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockedStartAudio.mockReturnValue(true);
    mockedTriggerKeySound.mockReturnValue(true);
    mockedEnsureBundledPacks.mockResolvedValue('');
    mockedLoadBgm.mockResolvedValue(238.0);
    mockedGetAudioStatus.mockReturnValue({
      backendName: 'oboe-aaudio',
      sharingMode: 'exclusive',
      performanceMode: 'low_latency',
      sampleRate: 48000,
      framesPerBurst: 96,
      estimatedLatencyMs: 8.5,
      running: true,
      hardwareBacked: true,
      reconnectCount: 0,
      songTimeSec: 0,
      rawAudioTimeSec: 0,
      hostTimeNs: 1000,
      playbackRate: 1,
      userOffsetMs: 0,
      isPlaying: false,
    });
  });

  it('displays the Rust FFI version string returned by aao-engine-bridge', async () => {
    mockedGetEngineVersion.mockReturnValue('aao-engine 0.1.0');

    await render(<HomeScreen />);

    expect(screen.getByText('AAO Player')).toBeTruthy();
    expect(screen.getByTestId('engine-version').props.children).toBe('aao-engine 0.1.0');
  });

  it('shows a diagnostic fallback when the native bridge is unavailable', async () => {
    mockedGetEngineVersion.mockImplementation(() => {
      throw new Error('Native module not linked');
    });

    await render(<HomeScreen />);

    expect(screen.getByTestId('engine-version').props.children).toBe('unavailable');
    expect(screen.getByTestId('engine-error').props.children).toBe('Native module not linked');
  });

  it('starts the audio stream and dispatches key-sound, hold-loop, and metronome smoke commands', async () => {
    mockedGetEngineVersion.mockReturnValue('aao-engine 0.1.0');

    await render(<HomeScreen />);

    await fireEvent.press(screen.getByTestId('audio-toggle-btn'));
    expect(mockedStartAudio).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('audio-backend-summary').props.children).toBe(
      'oboe-aaudio · exclusive · 48000 Hz'
    );

    await fireEvent(screen.getByTestId('audio-pad-tap'), 'pressIn');
    expect(mockedTriggerKeySound).toHaveBeenCalledWith(AudioKeySoundId.Tap, 1.0);

    await fireEvent(screen.getByTestId('audio-pad-hold'), 'pressIn');
    expect(mockedSetSlideHoldLoop).toHaveBeenCalledWith(true);
    await fireEvent(screen.getByTestId('audio-pad-hold'), 'pressOut');
    expect(mockedSetSlideHoldLoop).toHaveBeenCalledWith(false);

    await fireEvent.press(screen.getByTestId('audio-metronome-btn'));
    expect(mockedSetMetronome).toHaveBeenCalledWith(true, 120, 4);

    await fireEvent.press(screen.getByTestId('audio-toggle-btn'));
    expect(mockedStopAudio).toHaveBeenCalledTimes(1);
  });

  it('loads the dev Bestdori BGM from a local path and drives play controls', async () => {
    mockedGetEngineVersion.mockReturnValue('aao-engine 0.1.0');

    await render(<HomeScreen />);
    await fireEvent.press(screen.getByTestId('audio-toggle-btn'));
    // 键音自动装载走空根（不触发真实 FS）；随后 BGM 冒烟使用内置测试媒体根。
    mockedEnsureBundledPacks.mockResolvedValue('/test-packs');
    await fireEvent.press(screen.getByTestId('audio-bgm-load-btn'));

    await waitFor(() => {
      expect(mockedLoadBgm).toHaveBeenCalledWith(
        '/test-packs/test-media/bgm/bgm001.mp3',
      );
    });
    expect(screen.getByTestId('audio-bgm-status').props.children).toContain('BGM 0:00 / 3:58');

    await fireEvent.press(screen.getByTestId('audio-bgm-play-btn'));
    expect(mockedPlayBgm).toHaveBeenCalledTimes(1);
  });
});
