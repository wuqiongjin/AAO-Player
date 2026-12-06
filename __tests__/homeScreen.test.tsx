import { fireEvent, render, screen } from '@testing-library/react-native';
import {
  AudioKeySoundId,
  getAudioStatus,
  getEngineVersion,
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
}));

const mockedGetEngineVersion = jest.mocked(getEngineVersion);
const mockedStartAudio = jest.mocked(startAudio);
const mockedStopAudio = jest.mocked(stopAudio);
const mockedTriggerKeySound = jest.mocked(triggerKeySound);
const mockedSetSlideHoldLoop = jest.mocked(setSlideHoldLoop);
const mockedSetMetronome = jest.mocked(setMetronome);
const mockedGetAudioStatus = jest.mocked(getAudioStatus);

describe('HomeScreen', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockedStartAudio.mockReturnValue(true);
    mockedTriggerKeySound.mockReturnValue(true);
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
});
