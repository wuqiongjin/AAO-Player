import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  useWindowDimensions,
} from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';
import {
  AudioKeySoundId,
  type AudioStatus,
  getAudioStatus,
  getEngineVersion,
  setKeySoundEnabled,
  setMetronome,
  setSlideHoldLoop,
  startAudio,
  stopAudio,
  triggerKeySound,
} from 'aao-engine-bridge';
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
  { label: 'FLICK', id: AudioKeySoundId.Flick },
  { label: 'SKILL', id: AudioKeySoundId.Skill },
  { label: 'SLIDE', id: AudioKeySoundId.Slide },
] as const;

export default function HomeScreen() {
  const { width, height } = useWindowDimensions();
  const viewport = useMemo(() => classifyViewport(width, height), [width, height]);
  const engine = useMemo(() => probeEngine(), []);
  const isTablet = viewport.formFactor === 'tablet';

  const [audioRunning, setAudioRunning] = useState(false);
  const [metronomeOn, setMetronomeOn] = useState(false);
  const [keySoundOn, setKeySoundOn] = useState(true);
  const [audioStatus, setAudioStatus] = useState<AudioStatus | null>(null);
  const [audioError, setAudioError] = useState<string | null>(null);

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
          stopAudio();
        } catch {
          // Ignore teardown errors if native module was unavailable.
        }
      }
    };
  }, [engine.ok]);

  const handleToggleAudio = useCallback(() => {
    setAudioError(null);
    try {
      if (audioRunning) {
        setSlideHoldLoop(false);
        setMetronome(false, 120, 4);
        stopAudio();
        setMetronomeOn(false);
        setAudioRunning(false);
        refreshAudioStatus();
      } else {
        const started = startAudio();
        setAudioRunning(started);
        if (!started) {
          setAudioError('Failed to open native audio stream');
        }
        refreshAudioStatus();
      }
    } catch (err) {
      setAudioError(err instanceof Error ? err.message : String(err));
    }
  }, [audioRunning, refreshAudioStatus]);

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
