import { useEffect, useRef } from 'react';
import {
  Animated,
  Easing,
  Pressable,
  StyleSheet,
  View,
  useWindowDimensions,
} from 'react-native';
import {
  RESUME_COUNTDOWN_BEAT_MS,
  type ResumeCountdownStep,
} from './useResumeCountdown';

export interface ResumeCountdownOverlayProps {
  step: ResumeCountdownStep;
  beatDurationMs?: number;
  insetTop?: number;
  insetRight?: number;
  onPause: () => void;
}

const STEP_PALETTE: Record<
  ResumeCountdownStep,
  { main: string; glow: string; pipBg: string }
> = {
  3: {
    main: '#38E4FF',
    glow: 'rgba(56, 228, 255, 0.78)',
    pipBg: 'rgba(56, 228, 255, 0.22)',
  },
  2: {
    main: '#818CF8',
    glow: 'rgba(129, 140, 248, 0.78)',
    pipBg: 'rgba(129, 140, 248, 0.22)',
  },
  1: {
    main: '#FF4F9A',
    glow: 'rgba(255, 79, 154, 0.85)',
    pipBg: 'rgba(255, 79, 154, 0.24)',
  },
};

/**
 * Compact 3-2-1 resume countdown overlay.
 * Uses layered geometric reticle + shockwave halo + echo ghost numeral + 3 beat pips
 * (pure RN `Animated` with `useNativeDriver: true`, zero extra deps, zero clip-seam artifacts).
 * Keeps the top-right pause hitbox active so players can re-pause mid-countdown.
 */
export function ResumeCountdownOverlay({
  step,
  beatDurationMs = RESUME_COUNTDOWN_BEAT_MS,
  insetTop = 0,
  insetRight = 0,
  onPause,
}: ResumeCountdownOverlayProps) {
  const { width, height } = useWindowDimensions();
  const isPhoneTier = width / Math.max(1, height) >= 1.75;
  const ringSize = Math.round(
    Math.max(108, Math.min(isPhoneTier ? height * 0.34 : height * 0.26, 160)),
  );
  const outerSize = Math.round(ringSize * 1.24);
  const innerSize = ringSize - 14;
  const numberFontSize = Math.round(ringSize * 0.54);
  const palette = STEP_PALETTE[step];

  const beatProgress = useRef(new Animated.Value(0)).current;
  const numberScale = useRef(new Animated.Value(1.48)).current;
  const numberOpacity = useRef(new Animated.Value(0)).current;
  const ghostProgress = useRef(new Animated.Value(0)).current;

  useEffect(() => {
    beatProgress.setValue(0);
    numberScale.setValue(1.48);
    numberOpacity.setValue(0);
    ghostProgress.setValue(0);

    const anim = Animated.parallel([
      Animated.timing(beatProgress, {
        toValue: 1,
        duration: beatDurationMs,
        easing: Easing.out(Easing.cubic),
        useNativeDriver: true,
      }),
      Animated.sequence([
        Animated.timing(numberScale, {
          toValue: 0.95,
          duration: Math.round(beatDurationMs * 0.22),
          easing: Easing.out(Easing.cubic),
          useNativeDriver: true,
        }),
        Animated.timing(numberScale, {
          toValue: 1.0,
          duration: Math.round(beatDurationMs * 0.78),
          easing: Easing.out(Easing.quad),
          useNativeDriver: true,
        }),
      ]),
      Animated.sequence([
        Animated.timing(numberOpacity, {
          toValue: 1,
          duration: Math.round(beatDurationMs * 0.14),
          easing: Easing.out(Easing.quad),
          useNativeDriver: true,
        }),
        Animated.delay(Math.round(beatDurationMs * 0.62)),
        Animated.timing(numberOpacity, {
          toValue: 0.35,
          duration: Math.round(beatDurationMs * 0.24),
          easing: Easing.in(Easing.quad),
          useNativeDriver: true,
        }),
      ]),
      Animated.timing(ghostProgress, {
        toValue: 1,
        duration: Math.round(beatDurationMs * 0.78),
        easing: Easing.out(Easing.cubic),
        useNativeDriver: true,
      }),
    ]);

    anim.start();
    return () => {
      anim.stop();
    };
  }, [step, beatDurationMs, beatProgress, ghostProgress, numberOpacity, numberScale]);

  const reticleRotate = beatProgress.interpolate({
    inputRange: [0, 1],
    outputRange: ['0deg', '90deg'],
  });

  const reticleScale = beatProgress.interpolate({
    inputRange: [0, 1],
    outputRange: [1.14, 0.96],
  });

  const shockwaveScale = beatProgress.interpolate({
    inputRange: [0, 1],
    outputRange: [0.94, 1.62],
  });

  const shockwaveOpacity = beatProgress.interpolate({
    inputRange: [0, 0.15, 1],
    outputRange: [0.82, 0.65, 0],
  });

  const ghostScale = ghostProgress.interpolate({
    inputRange: [0, 1],
    outputRange: [1.0, 1.68],
  });

  const ghostOpacity = ghostProgress.interpolate({
    inputRange: [0, 1],
    outputRange: [0.42, 0],
  });

  return (
    <View style={styles.scrim} testID="resume-countdown-overlay" pointerEvents="auto">
      {/* Keep top-right pause hitbox active during 3-2-1 so player can re-pause immediately */}
      <Pressable
        testID="countdown-pause-hitbox"
        onPress={onPause}
        style={[
          styles.pauseHitbox,
          { top: Math.max(4, insetTop + 4), right: insetRight + 8 },
        ]}
        accessibilityLabel="取消倒计时并返回暂停"
      />

      <View style={styles.emblemStack} pointerEvents="none">
        <View style={[styles.centerWrap, { width: outerSize, height: outerSize }]}>
          {/* Expanding shockwave halo */}
          <Animated.View
            style={[
              styles.shockwave,
              {
                width: ringSize,
                height: ringSize,
                borderRadius: ringSize / 2,
                borderColor: palette.main,
                transform: [{ scale: shockwaveScale }],
                opacity: shockwaveOpacity,
              },
            ]}
          />

          {/* Rotating outer orbital reticle with 4 glowing cardinal markers */}
          <Animated.View
            style={[
              styles.reticle,
              {
                width: outerSize,
                height: outerSize,
                borderRadius: outerSize / 2,
                transform: [{ scale: reticleScale }, { rotate: reticleRotate }],
              },
            ]}
          >
            <View
              style={[
                styles.marker,
                styles.markerTop,
                { backgroundColor: palette.main },
              ]}
            />
            <View
              style={[
                styles.marker,
                styles.markerBottom,
                { backgroundColor: palette.main },
              ]}
            />
            <View
              style={[
                styles.marker,
                styles.markerLeft,
                { backgroundColor: palette.main },
              ]}
            />
            <View
              style={[
                styles.marker,
                styles.markerRight,
                { backgroundColor: palette.main },
              ]}
            />
          </Animated.View>

          {/* Center frosted medallion */}
          <View
            style={[
              styles.medallion,
              {
                width: ringSize,
                height: ringSize,
                borderRadius: ringSize / 2,
                borderColor: palette.main,
              },
            ]}
          >
            <View
              style={[
                styles.innerHairline,
                {
                  width: innerSize,
                  height: innerSize,
                  borderRadius: innerSize / 2,
                },
              ]}
            />

            {/* Echo ghost numeral burst */}
            <Animated.Text
              style={[
                styles.ghostNumeral,
                {
                  fontSize: numberFontSize,
                  color: palette.main,
                  transform: [{ scale: ghostScale }],
                  opacity: ghostOpacity,
                },
              ]}
            >
              {step}
            </Animated.Text>

            {/* Primary punch numeral */}
            <Animated.Text
              testID="resume-countdown-number"
              style={[
                styles.numeral,
                {
                  fontSize: numberFontSize,
                  textShadowColor: palette.glow,
                  transform: [{ scale: numberScale }],
                  opacity: numberOpacity,
                },
              ]}
            >
              {step}
            </Animated.Text>
          </View>
        </View>

        {/* 3 crisp beat pips indicating remaining beats */}
        <View style={[styles.pipRow, { backgroundColor: palette.pipBg }]}>
          {[3, 2, 1].map((pipStep) => {
            const lit = step >= pipStep;
            return (
              <View
                key={pipStep}
                style={[
                  styles.pip,
                  lit && { backgroundColor: palette.main },
                ]}
              />
            );
          })}
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  scrim: {
    flex: 1,
    backgroundColor: 'rgba(4, 8, 18, 0.28)',
    alignItems: 'center',
    justifyContent: 'center',
  },
  pauseHitbox: {
    position: 'absolute',
    width: 48,
    height: 48,
    alignItems: 'center',
    justifyContent: 'center',
    zIndex: 10,
  },
  emblemStack: {
    alignItems: 'center',
    gap: 14,
  },
  centerWrap: {
    alignItems: 'center',
    justifyContent: 'center',
  },
  shockwave: {
    position: 'absolute',
    borderWidth: 2.5,
  },
  reticle: {
    position: 'absolute',
    borderWidth: 1.5,
    borderColor: 'rgba(255, 255, 255, 0.22)',
    alignItems: 'center',
    justifyContent: 'center',
  },
  marker: {
    position: 'absolute',
    width: 6,
    height: 6,
    borderRadius: 3,
  },
  markerTop: {
    top: -3.5,
  },
  markerBottom: {
    bottom: -3.5,
  },
  markerLeft: {
    left: -3.5,
  },
  markerRight: {
    right: -3.5,
  },
  medallion: {
    backgroundColor: 'rgba(9, 14, 28, 0.48)',
    borderWidth: 2.5,
    alignItems: 'center',
    justifyContent: 'center',
  },
  innerHairline: {
    position: 'absolute',
    borderWidth: 1,
    borderColor: 'rgba(255, 255, 255, 0.14)',
  },
  ghostNumeral: {
    position: 'absolute',
    fontWeight: '900',
    includeFontPadding: false,
  },
  numeral: {
    color: '#FFFFFF',
    fontWeight: '900',
    includeFontPadding: false,
    textShadowOffset: { width: 0, height: 0 },
    textShadowRadius: 16,
  },
  pipRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
    paddingHorizontal: 12,
    paddingVertical: 6,
    borderRadius: 999,
    borderWidth: 1,
    borderColor: 'rgba(255, 255, 255, 0.14)',
  },
  pip: {
    width: 18,
    height: 4,
    borderRadius: 999,
    backgroundColor: 'rgba(255, 255, 255, 0.22)',
  },
});
