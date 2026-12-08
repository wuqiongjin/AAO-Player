import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
} from 'react-native';
import { useRouter } from 'expo-router';
import { SafeAreaView } from 'react-native-safe-area-context';
import {
  AudioKeySoundId,
  type AudioStatus,
  ensureBundledPacks,
  getAudioStatus,
  getEngineVersion,
  loadBgm,
  loadKeySound,
  loadSlideHoldLoop,
  pauseBgm,
  playBgm,
  seekBgm,
  setBgmVolume,
  setKeySoundEnabled,
  setMetronome,
  setPlaybackRate,
  setSlideHoldLoop,
  startAudio,
  stopAudio,
  triggerKeySound,
  unloadBgm,
} from 'aao-engine-bridge';
import {
  BundledPackSource,
  PackLoader,
  createBundledSelections,
  expoPackFileSystem,
} from '@/assets/packs';
import {
  KEY_SOUND_SLOT_COUNT,
  loadKeySoundPack,
  toNativeAudioPath,
  type KeySoundPackLoadResult,
} from '@/audio/keySoundPack';
import { classifyViewport } from '@/layout/deviceClass';

interface EngineProbe {
  ok: boolean;
  version: string;
  error?: string;
}

function probeEngine(): EngineProbe {
  try {
    return {
      ok: true,
      version: getEngineVersion(),
    };
  } catch (err) {
    return {
      ok: false,
      version: 'unavailable',
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

const SMOKE_PADS = [
  { label: 'TAP', id: AudioKeySoundId.Tap },
  { label: 'GREAT', id: AudioKeySoundId.Great },
  { label: 'GOOD', id: AudioKeySoundId.Good },
  { label: 'FLICK', id: AudioKeySoundId.Flick },
  { label: 'SKILL', id: AudioKeySoundId.Skill },
  { label: 'SLIDE', id: AudioKeySoundId.Slide },
] as const;

const BGM_VOLUMES = [1, 0.5, 0] as const;
const PLAYBACK_RATES = [1, 0.75, 1.25] as const;

function formatClock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
}

function formatKeySoundSummary(result: KeySoundPackLoadResult): string {
  const parts = [`${result.packId ?? '无可用包'} · ${result.loaded.length}/${KEY_SOUND_SLOT_COUNT} 槽`];
  if (result.fallback.length > 0) {
    parts.push(`回退:${result.fallback.join(',')}`);
  }
  if (result.placeholders.length > 0) {
    parts.push(`静音:${result.placeholders.join(',')}`);
  }
  if (result.errors.length > 0) {
    parts.push(`错误:${result.errors.length}`);
  }
  return parts.join(' · ');
}

type KeySoundLoadState = 'idle' | 'loading' | 'ready' | 'unavailable' | 'error';
type BgmLoadState = 'idle' | 'loading' | 'ready' | 'error';

function formatKeySoundStatus(state: KeySoundLoadState, summary: string | null): string {
  switch (state) {
    case 'ready':
      return `Key sound pack: ${summary ?? ''}`;
    case 'loading':
      return 'Key sound pack: 加载中…';
    case 'unavailable':
      return `Key sound pack: ${summary ?? '不可用'}`;
    case 'error':
      return `Key sound pack: 失败 · ${summary ?? ''}`;
    default:
      return 'Key sound pack: 未加载（Start Stream 后自动加载）';
  }
}

function formatBgmStatus(
  state: BgmLoadState,
  duration: number | null,
  songTime: number,
): string {
  switch (state) {
    case 'ready':
      return duration === null
        ? 'BGM: 已加载'
        : `BGM ${formatClock(songTime)} / ${formatClock(duration)}`;
    case 'loading':
      return 'BGM: 加载中…';
    case 'error':
      return 'BGM: 加载失败';
    default:
      return 'BGM: 未加载';
  }
}

export default function HomeScreen() {
  const router = useRouter();
  const { width, height } = useWindowDimensions();
  const viewport = useMemo(() => classifyViewport(width, height), [width, height]);
  const engine = useMemo(() => probeEngine(), []);
  const isTablet = viewport.formFactor === 'tablet';

  const [audioRunning, setAudioRunning] = useState(false);
  const [metronomeOn, setMetronomeOn] = useState(false);
  const [keySoundOn, setKeySoundOn] = useState(true);
  const [audioStatus, setAudioStatus] = useState<AudioStatus | null>(null);
  const [audioError, setAudioError] = useState<string | null>(null);
  const [keySoundState, setKeySoundState] = useState<KeySoundLoadState>('idle');
  const [keySoundSummary, setKeySoundSummary] = useState<string | null>(null);
  const [bgmState, setBgmState] = useState<BgmLoadState>('idle');
  const [bgmDuration, setBgmDuration] = useState<number | null>(null);
  const [bgmVolumeLevel, setBgmVolumeLevel] = useState<number>(BGM_VOLUMES[0]);
  const [playbackRateLevel, setPlaybackRateLevel] = useState<number>(PLAYBACK_RATES[0]);

  // BGM 播完时原生侧会自动暂停，按钮状态跟随主时钟的播放态，避免 UI 停在 Pause。
  const bgmPlaying = bgmState === 'ready' && (audioStatus?.isPlaying ?? false);

  const refreshAudioStatus = useCallback(() => {
    try {
      setAudioStatus(getAudioStatus());
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    if (!audioRunning) {
      return;
    }
    refreshAudioStatus();
    const timer = setInterval(refreshAudioStatus, 500);
    return () => {
      clearInterval(timer);
    };
  }, [audioRunning, refreshAudioStatus]);

  useEffect(() => {
    return () => {
      if (engine.ok) {
        try {
          setSlideHoldLoop(false);
          setMetronome(false, 120, 4);
          unloadBgm();
          stopAudio();
        } catch {
          // Ignore teardown errors if native module was unavailable.
        }
      }
    };
  }, [engine.ok]);

  const loadBundledKeySounds = useCallback(async () => {
    setKeySoundState('loading');
    setKeySoundSummary(null);
    try {
      const root = await ensureBundledPacks();
      if (!root) {
        setKeySoundState('unavailable');
        setKeySoundSummary('未内置资源包（debug 构建或 AAO_EMBED_ASSETS=1 时可用）');
        return;
      }
      const source = new BundledPackSource({ fs: expoPackFileSystem, rootUri: root });
      const loader = new PackLoader({
        fs: expoPackFileSystem,
        sources: [source],
        selections: createBundledSelections(),
      });
      const result = await loadKeySoundPack(loader, { loadKeySound, loadSlideHoldLoop });
      setKeySoundState('ready');
      setKeySoundSummary(formatKeySoundSummary(result));
    } catch (error) {
      setKeySoundState('error');
      setKeySoundSummary(error instanceof Error ? error.message : String(error));
    }
  }, []);

  const handleToggleAudio = useCallback(() => {
    setAudioError(null);
    try {
      if (audioRunning) {
        setSlideHoldLoop(false);
        setMetronome(false, 120, 4);
        unloadBgm();
        stopAudio();
        setMetronomeOn(false);
        setAudioRunning(false);
        setBgmState('idle');
        setBgmDuration(null);
        refreshAudioStatus();
      } else {
        const started = startAudio();
        setAudioRunning(started);
        if (!started) {
          setAudioError('Failed to open native audio stream');
        } else {
          // Load real bundled keysounds as soon as the hardware stream is open, so the
          // smoke pads exercise the real pack instead of synthetic fallback tones.
          void loadBundledKeySounds();
        }
        refreshAudioStatus();
      }
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  }, [audioRunning, loadBundledKeySounds, refreshAudioStatus]);

  const handleToggleMetronome = useCallback(() => {
    const next = !metronomeOn;
    try {
      setMetronome(next, 120, 4);
      setMetronomeOn(next);
      refreshAudioStatus();
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  }, [metronomeOn, refreshAudioStatus]);

  const handleToggleKeySound = useCallback(() => {
    const next = !keySoundOn;
    try {
      setKeySoundEnabled(next);
      setKeySoundOn(next);
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  }, [keySoundOn]);

  const handleLoadBgm = useCallback(async () => {
    setAudioError(null);
    setBgmState('loading');
    try {
      // 开发期真机冒烟：BGM 由 scripts/dev/fetch-test-bgm.mjs 落到 .local-assets，
      // debug 构建期嵌入 `aao-packs/test-media`，release 永不包含。
      const root = await ensureBundledPacks();
      if (!root) {
        throw new Error('未内置资源包，无法定位测试 BGM');
      }
      const duration = await loadBgm(
        toNativeAudioPath(`${root}/test-media/bgm/bgm001.mp3`),
      );
      if (!(duration > 0)) {
        throw new Error(
          '测试 BGM 不可用：先运行 node scripts/dev/fetch-test-bgm.mjs 并重新构建 debug 包',
        );
      }
      pauseBgm();
      setBgmDuration(duration);
      setBgmState('ready');
      refreshAudioStatus();
    } catch (error) {
      setBgmState('error');
      setAudioError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshAudioStatus]);

  const handleToggleBgmPlay = useCallback(() => {
    if (bgmState !== 'ready') {
      return;
    }
    try {
      if (bgmPlaying) {
        pauseBgm();
      } else {
        // 播完自动暂停后再点 Play：先从结尾回到开头，避免停在末尾无声。
        if (bgmDuration !== null && (audioStatus?.songTimeSec ?? 0) >= bgmDuration - 0.05) {
          seekBgm(0);
        }
        playBgm();
      }
      refreshAudioStatus();
    } catch (error) {
      setAudioError(error instanceof Error ? error.message : String(error));
    }
  }, [audioStatus?.songTimeSec, bgmDuration, bgmPlaying, bgmState, refreshAudioStatus]);

  const handleRestartBgm = useCallback(() => {
    try {
      seekBgm(0);
      playBgm();
      refreshAudioStatus();
    } catch (error) {
      setAudioError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshAudioStatus]);

  const handleSeekBgm30 = useCallback(() => {
    try {
      seekBgm(30);
      playBgm();
      refreshAudioStatus();
    } catch (error) {
      setAudioError(error instanceof Error ? error.message : String(error));
    }
  }, [refreshAudioStatus]);

  const handleCycleBgmVolume = useCallback(() => {
    const index = BGM_VOLUMES.indexOf(bgmVolumeLevel as (typeof BGM_VOLUMES)[number]);
    const next = BGM_VOLUMES[(index + 1) % BGM_VOLUMES.length];
    setBgmVolume(next);
    setBgmVolumeLevel(next);
  }, [bgmVolumeLevel]);

  const handleCyclePlaybackRate = useCallback(() => {
    const index = PLAYBACK_RATES.indexOf(
      playbackRateLevel as (typeof PLAYBACK_RATES)[number],
    );
    const next = PLAYBACK_RATES[(index + 1) % PLAYBACK_RATES.length];
    setPlaybackRate(next);
    setPlaybackRateLevel(next);
  }, [playbackRateLevel]);

  return (
    <SafeAreaView style={styles.safeArea}>
      <View style={[styles.container, isTablet && styles.containerTablet]}>
        <View style={styles.brandPane}>
          <Text style={styles.badge}>M0 BASELINE</Text>
          <Text style={[styles.title, isTablet && styles.titleTablet]}>AAO Player</Text>
          <Text style={styles.subtitle}>
            Rust Gameplay Engine + Expo Prebuild Landscape Shell
          </Text>

          <View style={styles.compactMetaRow}>
            <View style={styles.metaChip}>
              <Text style={styles.metaLabel}>Engine</Text>
              <Text
                testID="engine-version"
                style={[styles.metaValue, !engine.ok && styles.cardValueError]}
              >
                {engine.version}
              </Text>
            </View>
            <View style={styles.metaChip}>
              <Text style={styles.metaLabel}>Viewport</Text>
              <Text testID="viewport-summary" style={styles.metaValue}>
                {viewport.formFactor.toUpperCase()} · {Math.round(viewport.width)}×
                {Math.round(viewport.height)}
              </Text>
            </View>
          </View>
          {engine.error ? (
            <Text testID="engine-error" style={styles.errorDetail}>
              {engine.error}
            </Text>
          ) : null}
        </View>

        <ScrollView
          style={styles.statusPane}
          contentContainerStyle={styles.statusPaneContent}
          showsVerticalScrollIndicator={false}
        >
          <View style={styles.card}>
            <View style={styles.cardHeaderRow}>
              <Text style={styles.cardLabel}>120Hz wgpu Gameplay Stage (Ticket 04)</Text>
            </View>
            <Text style={styles.cardHint}>
              全屏沉浸式原生视图（SurfaceView / CAMetalLayer）+ WGSL 滑条带体 + 原生多指触控直通
            </Text>
            <View style={styles.bgmRow}>
              <Pressable
                testID="launch-play-150030-btn"
                disabled={!engine.ok}
                onPress={() => router.push({ pathname: '/play', params: { chart: '150030' } })}
                style={({ pressed }) => [
                  styles.primaryBtn,
                  !engine.ok && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.primaryBtnText}>进入压测谱 150030 (Lv.35)</Text>
              </Pressable>
              <Pressable
                testID="launch-play-bgm001-btn"
                disabled={!engine.ok}
                onPress={() => router.push({ pathname: '/play', params: { chart: 'bgm001' } })}
                style={({ pressed }) => [
                  styles.smallBtn,
                  !engine.ok && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>官谱对照 bgm001 Expert</Text>
              </Pressable>
            </View>
          </View>

          <View style={styles.card}>
            <View style={styles.cardHeaderRow}>
              <Text style={styles.cardLabel}>Audio Smoke Test (aao-audio)</Text>
              <Pressable
                testID="audio-toggle-btn"
                disabled={!engine.ok}
                onPress={handleToggleAudio}
                style={({ pressed }) => [
                  styles.primaryBtn,
                  audioRunning && styles.primaryBtnStop,
                  !engine.ok && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.primaryBtnText}>
                  {audioRunning ? 'Stop Stream' : 'Start Stream'}
                </Text>
              </Pressable>
            </View>

            <Text testID="audio-backend-summary" style={styles.cardValueSmall}>
              {audioStatus
                ? `${audioStatus.backendName} · ${audioStatus.sharingMode} · ${audioStatus.sampleRate} Hz`
                : 'Stream stopped'}
            </Text>
            <Text style={styles.cardHint}>
              {audioStatus
                ? `Burst ${audioStatus.framesPerBurst}f · Est. latency ${audioStatus.estimatedLatencyMs.toFixed(1)} ms · Reconnects ${audioStatus.reconnectCount}`
                : 'Tap Start Stream to verify low-latency pads, metronome, and Bluetooth reconnect'}
            </Text>
            {audioError ? (
              <Text testID="audio-error" style={styles.errorDetail}>
                {audioError}
              </Text>
            ) : null}

            <Text testID="audio-keysound-status" style={styles.cardHint}>
              {formatKeySoundStatus(keySoundState, keySoundSummary)}
            </Text>

            <View style={styles.bgmRow}>
              <Pressable
                testID="audio-bgm-load-btn"
                disabled={!audioRunning || bgmState === 'loading'}
                onPress={() => {
                  void handleLoadBgm();
                }}
                style={({ pressed }) => [
                  styles.smallBtn,
                  (!audioRunning || bgmState === 'loading') && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>
                  {bgmState === 'loading'
                    ? 'BGM 加载中…'
                    : bgmState === 'ready'
                      ? 'Reload BGM'
                      : 'Load Bestdori BGM'}
                </Text>
              </Pressable>

              <Pressable
                testID="audio-bgm-play-btn"
                disabled={!audioRunning || bgmState !== 'ready'}
                onPress={handleToggleBgmPlay}
                style={({ pressed }) => [
                  styles.smallBtn,
                  bgmPlaying && styles.toggleBtnActive,
                  (!audioRunning || bgmState !== 'ready') && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>{bgmPlaying ? 'Pause' : 'Play'}</Text>
              </Pressable>

              <Pressable
                testID="audio-bgm-restart-btn"
                disabled={!audioRunning || bgmState !== 'ready'}
                onPress={handleRestartBgm}
                style={({ pressed }) => [
                  styles.smallBtn,
                  (!audioRunning || bgmState !== 'ready') && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>Restart</Text>
              </Pressable>

              <Pressable
                testID="audio-bgm-seek30-btn"
                disabled={!audioRunning || bgmState !== 'ready'}
                onPress={handleSeekBgm30}
                style={({ pressed }) => [
                  styles.smallBtn,
                  (!audioRunning || bgmState !== 'ready') && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>Seek 0:30</Text>
              </Pressable>

              <Pressable
                testID="audio-bgm-volume-btn"
                disabled={!audioRunning}
                onPress={handleCycleBgmVolume}
                style={({ pressed }) => [
                  styles.smallBtn,
                  !audioRunning && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>
                  BGM Vol {Math.round(bgmVolumeLevel * 100)}%
                </Text>
              </Pressable>

              <Pressable
                testID="audio-rate-btn"
                disabled={!audioRunning}
                onPress={handleCyclePlaybackRate}
                style={({ pressed }) => [
                  styles.smallBtn,
                  playbackRateLevel !== 1 && styles.toggleBtnActive,
                  !audioRunning && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.smallBtnText}>Rate {playbackRateLevel}x</Text>
              </Pressable>

              <Text testID="audio-bgm-status" style={styles.cardHint}>
                {formatBgmStatus(bgmState, bgmDuration, audioStatus?.songTimeSec ?? 0)}
              </Text>
            </View>

            <View style={styles.toggleRow}>
              <Pressable
                testID="audio-metronome-btn"
                disabled={!audioRunning}
                onPress={handleToggleMetronome}
                style={({ pressed }) => [
                  styles.toggleBtn,
                  metronomeOn && styles.toggleBtnActive,
                  !audioRunning && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.toggleBtnText}>
                  Metronome 120 BPM: {metronomeOn ? 'ON' : 'OFF'}
                </Text>
              </Pressable>

              <Pressable
                testID="audio-keysound-btn"
                disabled={!audioRunning}
                onPress={handleToggleKeySound}
                style={({ pressed }) => [
                  styles.toggleBtn,
                  keySoundOn && styles.toggleBtnActive,
                  !audioRunning && styles.btnDisabled,
                  pressed && styles.btnPressed,
                ]}
              >
                <Text style={styles.toggleBtnText}>
                  Key SE: {keySoundOn ? 'ON' : 'MUTED'}
                </Text>
              </Pressable>
            </View>

            <View style={styles.padRow}>
              {SMOKE_PADS.map((pad) => (
                <Pressable
                  key={pad.label}
                  testID={`audio-pad-${pad.label.toLowerCase()}`}
                  disabled={!audioRunning}
                  onPressIn={() => {
                    if (audioRunning) {
                      triggerKeySound(pad.id, 1.0);
                    }
                  }}
                  style={({ pressed }) => [
                    styles.padBtn,
                    !audioRunning && styles.btnDisabled,
                    pressed && styles.padBtnPressed,
                  ]}
                >
                  <Text style={styles.padBtnText}>{pad.label}</Text>
                </Pressable>
              ))}

              <Pressable
                testID="audio-pad-hold"
                disabled={!audioRunning}
                onPressIn={() => {
                  if (audioRunning) {
                    setSlideHoldLoop(true);
                  }
                }}
                onPressOut={() => {
                  if (audioRunning) {
                    setSlideHoldLoop(false);
                  }
                }}
                style={({ pressed }) => [
                  styles.padBtn,
                  styles.padBtnHold,
                  !audioRunning && styles.btnDisabled,
                  pressed && styles.padBtnPressed,
                ]}
              >
                <Text style={styles.padBtnText}>HOLD</Text>
              </Pressable>
            </View>
          </View>
        </ScrollView>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  safeArea: {
    flex: 1,
    backgroundColor: '#0B1020',
  },
  container: {
    flex: 1,
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: 24,
    paddingVertical: 14,
    gap: 20,
  },
  containerTablet: {
    paddingHorizontal: 52,
    paddingVertical: 32,
    gap: 36,
  },
  brandPane: {
    flex: 0.85,
    justifyContent: 'center',
    gap: 8,
  },
  badge: {
    alignSelf: 'flex-start',
    paddingHorizontal: 10,
    paddingVertical: 4,
    borderRadius: 6,
    backgroundColor: '#162447',
    color: '#38D9F5',
    fontSize: 12,
    fontWeight: '700',
    letterSpacing: 1,
  },
  title: {
    color: '#F8FAFC',
    fontSize: 32,
    fontWeight: '800',
  },
  titleTablet: {
    fontSize: 46,
  },
  subtitle: {
    color: '#94A3B8',
    fontSize: 14,
    lineHeight: 20,
  },
  compactMetaRow: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: 10,
    marginTop: 6,
  },
  metaChip: {
    backgroundColor: '#121A31',
    borderColor: '#1E293B',
    borderWidth: 1,
    borderRadius: 10,
    paddingHorizontal: 12,
    paddingVertical: 8,
    gap: 2,
  },
  metaLabel: {
    color: '#64748B',
    fontSize: 10,
    fontWeight: '700',
    textTransform: 'uppercase',
    letterSpacing: 0.6,
  },
  metaValue: {
    color: '#38D9F5',
    fontSize: 13,
    fontWeight: '700',
  },
  statusPane: {
    flex: 1.15,
  },
  statusPaneContent: {
    justifyContent: 'center',
    flexGrow: 1,
  },
  card: {
    backgroundColor: '#121A31',
    borderColor: '#1E293B',
    borderWidth: 1,
    borderRadius: 14,
    paddingHorizontal: 16,
    paddingVertical: 14,
    gap: 10,
  },
  cardHeaderRow: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: 12,
  },
  cardLabel: {
    color: '#94A3B8',
    fontSize: 12,
    fontWeight: '700',
    textTransform: 'uppercase',
    letterSpacing: 0.8,
  },
  cardValueSmall: {
    color: '#38D9F5',
    fontSize: 16,
    fontWeight: '700',
  },
  cardValueError: {
    color: '#FB7185',
  },
  cardHint: {
    color: '#64748B',
    fontSize: 12,
    lineHeight: 17,
  },
  errorDetail: {
    color: '#FDA4AF',
    fontSize: 12,
  },
  primaryBtn: {
    backgroundColor: '#0284C7',
    paddingHorizontal: 14,
    paddingVertical: 8,
    borderRadius: 8,
  },
  primaryBtnStop: {
    backgroundColor: '#BE123C',
  },
  primaryBtnText: {
    color: '#F8FAFC',
    fontSize: 13,
    fontWeight: '700',
  },
  toggleRow: {
    flexDirection: 'row',
    gap: 8,
  },
  bgmRow: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: 8,
  },
  smallBtn: {
    backgroundColor: '#1E293B',
    borderColor: '#334155',
    borderWidth: 1,
    borderRadius: 8,
    paddingVertical: 7,
    paddingHorizontal: 10,
    alignItems: 'center',
  },
  smallBtnText: {
    color: '#E2E8F0',
    fontSize: 11,
    fontWeight: '600',
  },
  toggleBtn: {
    flex: 1,
    backgroundColor: '#1E293B',
    borderColor: '#334155',
    borderWidth: 1,
    borderRadius: 8,
    paddingVertical: 8,
    paddingHorizontal: 10,
    alignItems: 'center',
  },
  toggleBtnActive: {
    backgroundColor: '#164E63',
    borderColor: '#38D9F5',
  },
  toggleBtnText: {
    color: '#E2E8F0',
    fontSize: 12,
    fontWeight: '600',
  },
  padRow: {
    flexDirection: 'row',
    gap: 8,
  },
  padBtn: {
    flex: 1,
    backgroundColor: '#1E293B',
    borderColor: '#38D9F5',
    borderWidth: 1,
    borderRadius: 10,
    paddingVertical: 14,
    alignItems: 'center',
    justifyContent: 'center',
  },
  padBtnHold: {
    borderColor: '#4ADE80',
  },
  padBtnPressed: {
    backgroundColor: '#0369A1',
    transform: [{ scale: 0.96 }],
  },
  padBtnText: {
    color: '#F8FAFC',
    fontSize: 12,
    fontWeight: '800',
    letterSpacing: 0.5,
  },
  btnDisabled: {
    opacity: 0.4,
  },
  btnPressed: {
    opacity: 0.85,
  },
});
