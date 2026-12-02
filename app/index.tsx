import { useMemo } from 'react';
import { StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';
import { getEngineVersion } from 'aao-engine-bridge';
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

export default function HomeScreen() {
  const { width, height } = useWindowDimensions();
  const viewport = useMemo(() => classifyViewport(width, height), [width, height]);
  const engine = useMemo(() => probeEngine(), []);
  const isTablet = viewport.formFactor === 'tablet';

  return (
    <SafeAreaView style={styles.safeArea}>
      <View style={[styles.container, isTablet && styles.containerTablet]}>
        <View style={styles.brandPane}>
          <Text style={styles.badge}>M0 BASELINE</Text>
          <Text style={[styles.title, isTablet && styles.titleTablet]}>AAO Player</Text>
          <Text style={styles.subtitle}>
            Rust Gameplay Engine + Expo Prebuild Landscape Shell
          </Text>
        </View>

        <View style={styles.statusPane}>
          <View style={styles.card}>
            <Text style={styles.cardLabel}>Rust FFI Engine</Text>
            <Text
              testID="engine-version"
              style={[styles.cardValue, !engine.ok && styles.cardValueError]}
            >
              {engine.version}
            </Text>
            {engine.error ? (
              <Text testID="engine-error" style={styles.errorDetail}>
                {engine.error}
              </Text>
            ) : (
              <Text style={styles.cardHint}>Native FFI bridge connected</Text>
            )}
          </View>

          <View style={styles.card}>
            <Text style={styles.cardLabel}>Viewport Profile</Text>
            <Text testID="viewport-summary" style={styles.cardValue}>
              {viewport.formFactor.toUpperCase()} · {Math.round(viewport.width)}×
              {Math.round(viewport.height)}
            </Text>
            <Text style={styles.cardHint}>
              Aspect {viewport.aspectRatio}:1 · {viewport.isLandscape ? 'Landscape' : 'Portrait'}
            </Text>
          </View>
        </View>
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
    paddingHorizontal: 28,
    paddingVertical: 20,
    gap: 24,
  },
  containerTablet: {
    paddingHorizontal: 56,
    paddingVertical: 36,
    gap: 40,
  },
  brandPane: {
    flex: 1,
    justifyContent: 'center',
    gap: 10,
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
    fontSize: 36,
    fontWeight: '800',
  },
  titleTablet: {
    fontSize: 48,
  },
  subtitle: {
    color: '#94A3B8',
    fontSize: 15,
    lineHeight: 22,
  },
  statusPane: {
    flex: 1,
    gap: 14,
  },
  card: {
    backgroundColor: '#121A31',
    borderColor: '#1E293B',
    borderWidth: 1,
    borderRadius: 14,
    paddingHorizontal: 18,
    paddingVertical: 14,
    gap: 4,
  },
  cardLabel: {
    color: '#94A3B8',
    fontSize: 12,
    fontWeight: '600',
    textTransform: 'uppercase',
    letterSpacing: 0.8,
  },
  cardValue: {
    color: '#38D9F5',
    fontSize: 20,
    fontWeight: '700',
  },
  cardValueError: {
    color: '#FB7185',
  },
  cardHint: {
    color: '#64748B',
    fontSize: 13,
  },
  errorDetail: {
    color: '#FDA4AF',
    fontSize: 12,
  },
});
