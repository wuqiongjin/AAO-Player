import { useCallback, useEffect, useRef, useState } from 'react';
import { AppState, BackHandler, Modal, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useLocalSearchParams, useNavigation, useRouter } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import {
  AaoGameplayView,
  AudioKeySoundId,
  DEFAULT_RENDER_CONFIG,
  RuleProfileCode,
  type GameplayLifecycleEventPayload,
  type JudgePresetValue,
  type JudgeSessionResult,
  type RenderConfig,
  type RuleProfileCodeValue,
  ensureBundledPacks,
  loadBgm,
  loadKeySound,
  loadRenderChartFile,
  loadRenderPacks,
  loadSlideHoldLoop,
  pauseBgm,
  playBgm,
  seekBgm,
  setPlaybackRate,
  startAudio,
  startRenderSession,
  stopRenderSession,
  triggerKeySound,
  unloadBgm,
  updateRenderConfig,
} from 'aao-engine-bridge';
import {
  BundledPackSource,
  PackLoader,
  createBundledSelections,
  expoPackFileSystem,
} from '@/assets/packs';
import { loadKeySoundPack } from '@/audio/keySoundPack';
import { ResumeCountdownOverlay } from '@/gameplay/ResumeCountdownOverlay';
import {
  RESUME_COUNTDOWN_TICK_GAIN,
  type ResumeCountdownStep,
  useResumeCountdown,
} from '@/gameplay/useResumeCountdown';
import { resolveVisualPackBundle, toNativeFilePath } from '@/render/visualPacks';

type TestChartId = '150030' | 'bgm001';

const TEST_CHARTS: Record<TestChartId, { label: string; chartRel: string; bgmRel: string }> = {
  '150030': {
    label: '150030 · Retribution (Lv.35 压测谱)',
    chartRel: 'test-media/charts/150030.json',
    bgmRel: 'test-media/bgm/150030.mp3',
  },
  bgm001: {
    label: 'bgm001 · Yes! BanG_Dream! (官谱 Expert)',
    chartRel: 'test-media/charts/bgm001-expert.json',
    bgmRel: 'test-media/bgm/bgm001.mp3',
  },
};

export default function GameplayScreen() {
  const router = useRouter();
  const navigation = useNavigation();
  const insets = useSafeAreaInsets();
  const { width: viewportW, height: viewportH } = useWindowDimensions();
  // Tier default mirrors `StageTier::from_size` (`W / H >= 1.75` -> phone).
  const autoLineRatio = viewportW / Math.max(1, viewportH) >= 1.75 ? 0.777 : 0.758;
  const [sessionReady] = useState<boolean>(() => {
    startAudio();
    return startRenderSession();
  });
  const params = useLocalSearchParams<{ chart?: string }>();
  const initialChart: TestChartId = params.chart === 'bgm001' ? 'bgm001' : '150030';

  const [chartId, setChartId] = useState<TestChartId>(initialChart);
  const [ruleProfile, setRuleProfile] = useState<RuleProfileCodeValue>(RuleProfileCode.Aao);
  const [config, setConfig] = useState<RenderConfig>(DEFAULT_RENDER_CONFIG);
  const [playbackRate, setPlaybackRateState] = useState<number>(1.0);
  const [sessionResult, setSessionResult] = useState<JudgeSessionResult | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string>('正在初始化 120Hz wgpu 渲染会话…');
  const [lastEvent, setLastEvent] = useState<string>('booting');
  const bundledRootRef = useRef<string | null>(null);
  const configStartRef = useRef<number>(DEFAULT_RENDER_CONFIG.startSeconds);
  const mountedRef = useRef(true);
  const allowExitRef = useRef(false);
  const menuOpenRef = useRef(false);
  const loadingChartRef = useRef(true);
  const sessionResultRef = useRef<JudgeSessionResult | null>(null);

  useEffect(() => {
    menuOpenRef.current = menuOpen;
  }, [menuOpen]);

  useEffect(() => {
    sessionResultRef.current = sessionResult;
  }, [sessionResult]);

  const loadSelectedChart = useCallback(
    async (nextChartId: TestChartId, nextRuleProfile: RuleProfileCodeValue) => {
      const root = bundledRootRef.current;
      if (!root) {
        loadingChartRef.current = false;
        setStatusMessage('未内置资源包：仅展示原生 120Hz 场地与多点触控反馈');
        return;
      }
      const spec = TEST_CHARTS[nextChartId];
      const chartPath = toNativeFilePath(`${root}/${spec.chartRel}`);
      const bgmPath = toNativeFilePath(`${root}/${spec.bgmRel}`);
      loadingChartRef.current = true;
      setStatusMessage(`加载谱面 ${spec.label}…`);

      pauseBgm();
      const chartOk = await loadRenderChartFile(chartPath, nextRuleProfile);
      const duration = await loadBgm(bgmPath);
      if (!mountedRef.current) return;

      if (!chartOk) {
        loadingChartRef.current = false;
        setStatusMessage(`谱面加载失败（确认已运行 fetch-test-charts 并使用 npm run apk:assets 或 Debug 包）：${spec.chartRel}`);
        return;
      }
      if (!(duration > 0)) {
        setStatusMessage(`谱面已就绪（BGM 未找到，走合成时钟）：${spec.label}`);
      } else {
        setStatusMessage(`运行中 · ${spec.label}`);
      }
      const startSec = configStartRef.current;
      if (startSec > 0) {
        seekBgm(Math.max(0, startSec - 1.5), startSec);
      } else {
        seekBgm(0, 0);
      }
      loadingChartRef.current = false;
      if (AppState.currentState !== 'active') {
        pauseBgm();
        menuOpenRef.current = true;
        setMenuOpen(true);
        return;
      }
      playBgm();
    },
    [],
  );

  useEffect(() => {
    mountedRef.current = true;
    let cancelled = false;

    const boot = async () => {
      try {
        if (!sessionReady) {
          setStatusMessage('Rust 渲染会话启动失败');
          return;
        }
        updateRenderConfig(DEFAULT_RENDER_CONFIG);

        const root = await ensureBundledPacks();
        if (cancelled) return;
        bundledRootRef.current = root || null;

        if (root) {
          const source = new BundledPackSource({ rootUri: root, fs: expoPackFileSystem });
          const selections = createBundledSelections('bundled');
          const loader = new PackLoader({
            sources: [source],
            fs: expoPackFileSystem,
            selections,
            defaultPacks: selections,
          });

          const [visualBundle] = await Promise.all([
            resolveVisualPackBundle(loader),
            loadKeySoundPack(loader, { loadKeySound, loadSlideHoldLoop }),
          ]);
          if (cancelled) return;
          await loadRenderPacks(visualBundle);
        }

        if (!cancelled) {
          await loadSelectedChart(initialChart, RuleProfileCode.Aao);
        }
      } catch (err) {
        loadingChartRef.current = false;
        if (!cancelled) {
          setStatusMessage(err instanceof Error ? err.message : String(err));
        }
      }
    };

    void boot();

    return () => {
      cancelled = true;
      mountedRef.current = false;
      pauseBgm();
      stopRenderSession();
      unloadBgm();
    };
  }, [initialChart, loadSelectedChart, sessionReady]);

  const applyConfig = useCallback((patch: Partial<RenderConfig>) => {
    setConfig((prev) => {
      const next = { ...prev, ...patch };
      configStartRef.current = next.startSeconds;
      updateRenderConfig(next);
      return next;
    });
  }, []);

  const handleCountdownTick = useCallback((step: ResumeCountdownStep) => {
    triggerKeySound(
      step === 1 ? AudioKeySoundId.CountdownFinal : AudioKeySoundId.Countdown,
      RESUME_COUNTDOWN_TICK_GAIN,
    );
  }, []);

  const handleCountdownComplete = useCallback(() => {
    if (
      !mountedRef.current ||
      allowExitRef.current ||
      menuOpenRef.current ||
      sessionResultRef.current !== null ||
      loadingChartRef.current ||
      AppState.currentState === 'background' ||
      AppState.currentState === 'inactive'
    ) {
      return;
    }
    playBgm();
  }, []);

  const countdown = useResumeCountdown({
    onTick: handleCountdownTick,
    onComplete: handleCountdownComplete,
  });
  const cancelCountdown = countdown.cancel;
  const startCountdown = countdown.start;

  const handleBackgroundPause = useCallback(
    (reason?: string) => {
      if (
        !mountedRef.current ||
        allowExitRef.current ||
        sessionResultRef.current !== null ||
        loadingChartRef.current
      ) {
        return;
      }
      cancelCountdown();
      pauseBgm();
      if (!menuOpenRef.current) {
        menuOpenRef.current = true;
        setMenuOpen(true);
      }
      if (reason) {
        setLastEvent(`backgroundPaused: ${reason}`);
      }
    },
    [cancelCountdown],
  );

  const handleLifecycleEvent = useCallback(
    (event: { nativeEvent: GameplayLifecycleEventPayload }) => {
      const { type, detail } = event.nativeEvent;
      if (type === 'finished') {
        cancelCountdown();
        setLastEvent('finished');
        if (detail) {
          try {
            setSessionResult(JSON.parse(detail) as JudgeSessionResult);
          } catch {
            setSessionResult(null);
          }
        } else {
          setSessionResult(null);
        }
        menuOpenRef.current = true;
        setMenuOpen(true);
      } else if (type === 'backgroundPaused') {
        handleBackgroundPause(detail || 'native');
      } else {
        setLastEvent(detail ? `${type}: ${detail}` : type);
      }
    },
    [cancelCountdown, handleBackgroundPause],
  );

  const handleOpenPause = useCallback(() => {
    cancelCountdown();
    pauseBgm();
    menuOpenRef.current = true;
    setMenuOpen(true);
  }, [cancelCountdown]);

  const handleResume = useCallback(() => {
    if (sessionResultRef.current !== null || loadingChartRef.current) {
      return;
    }
    menuOpenRef.current = false;
    setMenuOpen(false);
    startCountdown();
  }, [startCountdown]);

  const seekToStartSeconds = useCallback((startSec: number) => {
    if (startSec > 0) {
      seekBgm(Math.max(0, startSec - 1.5), startSec);
    } else {
      seekBgm(0, 0);
    }
  }, []);

  const handleRestart = useCallback(() => {
    cancelCountdown();
    setSessionResult(null);
    menuOpenRef.current = false;
    setMenuOpen(false);
    seekToStartSeconds(config.startSeconds);
    playBgm();
  }, [cancelCountdown, config.startSeconds, seekToStartSeconds]);

  const handleChangeRate = useCallback((nextRate: number) => {
    setPlaybackRateState(nextRate);
    setPlaybackRate(nextRate);
  }, []);

  const handleChangeStartSeconds = useCallback(
    (startSec: number) => {
      setSessionResult(null);
      applyConfig({ startSeconds: startSec });
      seekToStartSeconds(startSec);
    },
    [applyConfig, seekToStartSeconds],
  );

  const handleExit = useCallback(() => {
    cancelCountdown();
    allowExitRef.current = true;
    pauseBgm();
    stopRenderSession();
    unloadBgm();
    router.back();
  }, [cancelCountdown, router]);

  const canExitGameplay = useCallback(
    () => allowExitRef.current || sessionResultRef.current !== null,
    [],
  );

  useEffect(() => {
    const sub = AppState.addEventListener('change', (nextState) => {
      if (nextState === 'background' || nextState === 'inactive') {
        handleBackgroundPause(`app_state_${nextState}`);
      }
    });
    return () => sub.remove();
  }, [handleBackgroundPause]);

  useEffect(() => {
    const sub = BackHandler.addEventListener('hardwareBackPress', () => {
      if (canExitGameplay()) {
        handleExit();
        return true;
      }
      if (!menuOpenRef.current) {
        handleOpenPause();
      }
      return true;
    });
    return () => sub.remove();
  }, [canExitGameplay, handleExit, handleOpenPause]);

  useEffect(() => {
    const nav = navigation as unknown as {
      addListener: (
        event: 'beforeRemove',
        listener: (e: { preventDefault: () => void }) => void,
      ) => () => void;
    };
    const unsubscribe = nav.addListener('beforeRemove', (e) => {
      if (canExitGameplay()) {
        return;
      }
      e.preventDefault();
      if (!menuOpenRef.current) {
        handleOpenPause();
      }
    });
    return unsubscribe;
  }, [canExitGameplay, handleOpenPause, navigation]);

  const handleSwitchChart = useCallback(
    async (next: TestChartId) => {
      cancelCountdown();
      setSessionResult(null);
      setChartId(next);
      menuOpenRef.current = false;
      setMenuOpen(false);
      await loadSelectedChart(next, ruleProfile);
    },
    [cancelCountdown, loadSelectedChart, ruleProfile],
  );

  const handleToggleRule = useCallback(async () => {
    cancelCountdown();
    const next =
      ruleProfile === RuleProfileCode.Aao
        ? RuleProfileCode.BestdoriStandard
        : RuleProfileCode.Aao;
    setRuleProfile(next);
    await loadSelectedChart(chartId, next);
  }, [cancelCountdown, chartId, loadSelectedChart, ruleProfile]);

  const handleModalRequestClose = useCallback(() => {
    if (countdown.isCountingDown) {
      handleOpenPause();
      return;
    }
    if (sessionResult) {
      handleExit();
      return;
    }
    handleResume();
  }, [countdown.isCountingDown, handleExit, handleOpenPause, handleResume, sessionResult]);

  return (
    <View style={styles.root}>
      {/* 原生全屏 120Hz wgpu 视图（仅在 Rust 会话就绪后挂载，绕过 SafeAreaView，零逐帧 JS 回调） */}
      {sessionReady ? (
        <AaoGameplayView
          testID="aao-gameplay-view"
          style={StyleSheet.absoluteFill}
          onLifecycleEvent={handleLifecycleEvent}
        />
      ) : null}

      {/* 右上角透明暂停热区，按安全区对齐 Rust 绘制的真实 pause.png 图标，不遮挡素材也不干扰 7 轨触控 */}
      {!menuOpen && !countdown.isCountingDown ? (
        <Pressable
          testID="gameplay-pause-hitbox"
          onPress={handleOpenPause}
          style={[
            styles.pauseHitbox,
            { top: Math.max(4, insets.top + 4), right: insets.right + 8 },
          ]}
          accessibilityLabel="暂停与 M0 参数调试"
        />
      ) : null}

      {/* 单一 Modal 承载暂停面板与 3-2-1 恢复倒计时：避免 Android SurfaceView 裁切及双 Modal 切换触发失焦自取消 */}
      <Modal
        testID="gameplay-overlay-modal"
        visible={menuOpen || countdown.isCountingDown}
        transparent
        animationType="fade"
        statusBarTranslucent
        navigationBarTranslucent
        supportedOrientations={['landscape']}
        onRequestClose={handleModalRequestClose}
      >
        {countdown.step !== null ? (
          <ResumeCountdownOverlay
            step={countdown.step}
            insetTop={insets.top}
            insetRight={insets.right}
            onPause={handleOpenPause}
          />
        ) : (
        <View style={styles.overlayBackdrop}>
          <View style={styles.overlayCard}>
            <View style={styles.overlayHeader}>
              <View>
                <Text style={styles.overlayTitle}>打歌调试与判定验收面板</Text>
                <Text style={styles.overlaySub}>
                  {statusMessage} · 事件: {lastEvent}
                </Text>
              </View>
              <View style={styles.headerActions}>
                <Pressable onPress={handleResume} style={[styles.btn, styles.btnPrimary]}>
                  <Text style={styles.btnText}>继续播放</Text>
                </Pressable>
                <Pressable onPress={handleRestart} style={styles.btn}>
                  <Text style={styles.btnText}>重头开始</Text>
                </Pressable>
                <Pressable onPress={handleExit} style={[styles.btn, styles.btnDanger]}>
                  <Text style={styles.btnText}>退出打歌页</Text>
                </Pressable>
              </View>
            </View>

            <ScrollView style={styles.controlsScroll} contentContainerStyle={styles.controlsGrid}>
              {sessionResult ? (
                <View style={styles.resultCard} testID="gameplay-result-card">
                  <View style={styles.resultTopRow}>
                    <Text style={styles.resultBadge}>
                      {sessionResult.achievement === 'allPerfect'
                        ? 'ALL PERFECT'
                        : sessionResult.achievement === 'fullCombo'
                          ? 'FULL COMBO'
                          : sessionResult.achievement === 'clear'
                            ? 'CLEAR'
                            : 'FAIL'}
                    </Text>
                    <Text style={styles.resultScore}>
                      {String(sessionResult.score).padStart(7, '0')}
                    </Text>
                    <Text style={styles.resultMeta}>
                      档位:{sessionResult.judgePreset}
                      {sessionResult.isPractice ? ' · 练习模式' : ''}
                      {' · '}HP:{sessionResult.life}/{sessionResult.maxLife}
                    </Text>
                  </View>
                  <View style={styles.resultStatsRow}>
                    <Text style={styles.statText}>P {sessionResult.perfect}</Text>
                    <Text style={styles.statText}>GR {sessionResult.great}</Text>
                    <Text style={styles.statText}>GD {sessionResult.good}</Text>
                    <Text style={styles.statText}>B {sessionResult.bad}</Text>
                    <Text style={styles.statText}>M {sessionResult.miss}</Text>
                    <Text style={styles.statText}>MAX COMBO {sessionResult.maxCombo}</Text>
                    <Text style={styles.statText}>
                      FAST {sessionResult.fastCount} / SLOW {sessionResult.slowCount}
                    </Text>
                    <Text style={styles.statText}>
                      均值 {sessionResult.meanOffsetMs >= 0 ? '+' : ''}
                      {sessionResult.meanOffsetMs.toFixed(1)}ms
                    </Text>
                  </View>
                </View>
              ) : null}
              <View style={styles.row}>
                <Text style={styles.rowLabel}>测试谱面</Text>
                <Pressable
                  onPress={() => void handleSwitchChart('150030')}
                  style={[styles.chip, chartId === '150030' && styles.chipActive]}
                >
                  <Text style={styles.chipText}>150030 压测谱</Text>
                </Pressable>
                <Pressable
                  onPress={() => void handleSwitchChart('bgm001')}
                  style={[styles.chip, chartId === 'bgm001' && styles.chipActive]}
                >
                  <Text style={styles.chipText}>bgm001 官谱</Text>
                </Pressable>
                <Pressable onPress={() => void handleToggleRule()} style={styles.chip}>
                  <Text style={styles.chipText}>
                    规则: {ruleProfile === RuleProfileCode.Aao ? 'AAO' : 'Bestdori'}
                  </Text>
                </Pressable>
              </View>

              <View style={styles.row}>
                <Text style={styles.rowLabel}>模式开关</Text>
                <Pressable
                  onPress={() => applyConfig({ autoPlay: !config.autoPlay })}
                  style={[styles.chip, config.autoPlay && styles.chipActive]}
                >
                  <Text style={styles.chipText}>Auto 演示: {config.autoPlay ? '开' : '关'}</Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ autoKeySounds: !config.autoKeySounds })}
                  style={[styles.chip, config.autoKeySounds && styles.chipActive]}
                >
                  <Text style={styles.chipText}>
                    自动键音: {config.autoKeySounds ? '开' : '关'}
                  </Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ mirror: !config.mirror })}
                  style={[styles.chip, config.mirror && styles.chipActive]}
                >
                  <Text style={styles.chipText}>镜像: {config.mirror ? '开' : '关'}</Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ showDebugHud: !config.showDebugHud })}
                  style={[styles.chip, config.showDebugHud && styles.chipActive]}
                >
                  <Text style={styles.chipText}>调试角标: {config.showDebugHud ? '开' : '关'}</Text>
                </Pressable>
              </View>

              <View style={styles.row}>
                <Text style={styles.rowLabel}>判定档位</Text>
                {(
                  [
                    { id: 'comfortable', label: '舒适(默认)' },
                    { id: 'official', label: '官方' },
                    { id: 'strict', label: '严格' },
                  ] as const
                ).map((opt) => (
                  <Pressable
                    key={opt.id}
                    onPress={() => applyConfig({ judgePreset: opt.id as JudgePresetValue })}
                    style={[styles.chip, config.judgePreset === opt.id && styles.chipActive]}
                  >
                    <Text style={styles.chipText}>{opt.label}</Text>
                  </Pressable>
                ))}
                <Pressable
                  onPress={() =>
                    applyConfig({ adjacentLaneAntiSteal: !config.adjacentLaneAntiSteal })
                  }
                  style={[styles.chip, config.adjacentLaneAntiSteal && styles.chipActive]}
                >
                  <Text style={styles.chipText}>
                    邻轨防抢占: {config.adjacentLaneAntiSteal ? '开' : '官方原味'}
                  </Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ showFastSlow: !config.showFastSlow })}
                  style={[styles.chip, config.showFastSlow && styles.chipActive]}
                >
                  <Text style={styles.chipText}>
                    FAST/SLOW: {config.showFastSlow ? '开' : '关'}
                  </Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ invincible: !config.invincible })}
                  style={[styles.chip, config.invincible && styles.chipActive]}
                >
                  <Text style={styles.chipText}>
                    锁血(练习): {config.invincible ? '开' : '关'}
                  </Text>
                </Pressable>
              </View>

              <View style={styles.row}>
                <Text style={styles.rowLabel}>练习倍速 {playbackRate.toFixed(2)}x</Text>
                {[0.5, 0.75, 1.0, 1.25].map((r) => (
                  <Pressable
                    key={r}
                    onPress={() => handleChangeRate(r)}
                    style={[styles.chip, Math.abs(playbackRate - r) < 0.01 && styles.chipActive]}
                  >
                    <Text style={styles.chipText}>{r}x</Text>
                  </Pressable>
                ))}
                <Text style={styles.rowLabel}>起播</Text>
                {[0, 30, 60].map((sec) => (
                  <Pressable
                    key={sec}
                    onPress={() => handleChangeStartSeconds(sec)}
                    style={[
                      styles.chip,
                      Math.abs(config.startSeconds - sec) < 0.1 && styles.chipActive,
                    ]}
                  >
                    <Text style={styles.chipText}>{sec}s</Text>
                  </Pressable>
                ))}
              </View>

              <View style={styles.row}>
                <Text style={styles.rowLabel}>流速 {config.noteSpeed.toFixed(1)}</Text>
                <Pressable
                  onPress={() => applyConfig({ noteSpeed: Math.max(1.0, config.noteSpeed - 0.5) })}
                  style={styles.chip}
                >
                  <Text style={styles.chipText}>-0.5</Text>
                </Pressable>
                <Pressable
                  onPress={() => applyConfig({ noteSpeed: Math.min(12.0, config.noteSpeed + 0.5) })}
                  style={styles.chip}
                >
                  <Text style={styles.chipText}>+0.5</Text>
                </Pressable>

                <Text style={styles.rowLabel}>音符大小 {Math.round(config.noteSize * 100)}%</Text>
                {[0.8, 1.0, 1.2, 1.4].map((sz) => (
                  <Pressable
                    key={sz}
                    onPress={() => applyConfig({ noteSize: sz })}
                    style={[styles.chip, Math.abs(config.noteSize - sz) < 0.01 && styles.chipActive]}
                  >
                    <Text style={styles.chipText}>{Math.round(sz * 100)}%</Text>
                  </Pressable>
                ))}
              </View>

              <View style={styles.row}>
                <Text style={styles.rowLabel}>轨宽 {Math.round(config.laneWidthScale * 100)}%</Text>
                {[0.85, 1.0, 1.15, 1.25].map((lw) => (
                  <Pressable
                    key={lw}
                    onPress={() => applyConfig({ laneWidthScale: lw })}
                    style={[
                      styles.chip,
                      Math.abs(config.laneWidthScale - lw) < 0.01 && styles.chipActive,
                    ]}
                  >
                    <Text style={styles.chipText}>{Math.round(lw * 100)}%</Text>
                  </Pressable>
                ))}

                <Text style={styles.rowLabel}>
                  判定线{' '}
                  {config.judgementLineY == null
                    ? `自动(${Math.round(autoLineRatio * 100)}%)`
                    : `${Math.round(config.judgementLineY * 100)}%`}
                </Text>
                {[
                  { label: '自动', value: null },
                  { label: '70%', value: 0.7 },
                  { label: '78%', value: 0.78 },
                  { label: '82%', value: 0.82 },
                ].map((opt) => {
                  const active =
                    opt.value === null
                      ? config.judgementLineY == null
                      : config.judgementLineY != null &&
                        Math.abs(config.judgementLineY - opt.value) < 0.005;
                  return (
                    <Pressable
                      key={opt.label}
                      onPress={() => applyConfig({ judgementLineY: opt.value })}
                      style={[styles.chip, active && styles.chipActive]}
                    >
                      <Text style={styles.chipText}>{opt.label}</Text>
                    </Pressable>
                  );
                })}

                <Pressable
                  onPress={() => applyConfig({ laneWidthScale: 1.0, judgementLineY: null })}
                  style={styles.chip}
                >
                  <Text style={styles.chipText}>恢复官方默认</Text>
                </Pressable>
              </View>
            </ScrollView>
          </View>
        </View>
        )}
      </Modal>
    </View>
  );
}

const styles = StyleSheet.create({
  root: {
    flex: 1,
    backgroundColor: '#000000',
  },
  pauseHitbox: {
    position: 'absolute',
    top: 4,
    right: 8,
    width: 48,
    height: 48,
    alignItems: 'center',
    justifyContent: 'center',
  },
  overlayBackdrop: {
    position: 'absolute',
    top: 0,
    right: 0,
    bottom: 0,
    left: 0,
    backgroundColor: 'rgba(6, 10, 20, 0.78)',
    alignItems: 'center',
    justifyContent: 'center',
    padding: 20,
  },
  overlayCard: {
    width: '100%',
    maxWidth: 760,
    maxHeight: '90%',
    backgroundColor: '#111827',
    borderColor: '#334155',
    borderWidth: 1,
    borderRadius: 14,
    padding: 16,
    gap: 12,
  },
  overlayHeader: {
    flexDirection: 'row',
    justifyContent: 'space-between',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: 10,
  },
  overlayTitle: {
    color: '#F8FAFC',
    fontSize: 16,
    fontWeight: '800',
  },
  overlaySub: {
    color: '#94A3B8',
    fontSize: 12,
    marginTop: 2,
  },
  headerActions: {
    flexDirection: 'row',
    gap: 8,
  },
  btn: {
    backgroundColor: '#1E293B',
    borderColor: '#475569',
    borderWidth: 1,
    borderRadius: 8,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  btnPrimary: {
    backgroundColor: '#0284C7',
    borderColor: '#38BDF8',
  },
  btnDanger: {
    backgroundColor: '#BE123C',
    borderColor: '#FB7185',
  },
  btnText: {
    color: '#F8FAFC',
    fontSize: 12,
    fontWeight: '700',
  },
  controlsScroll: {
    flexGrow: 0,
  },
  controlsGrid: {
    gap: 10,
  },
  row: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: 8,
  },
  rowLabel: {
    color: '#CBD5E1',
    fontSize: 12,
    fontWeight: '700',
    marginRight: 4,
  },
  chip: {
    backgroundColor: '#1E293B',
    borderColor: '#334155',
    borderWidth: 1,
    borderRadius: 8,
    paddingHorizontal: 10,
    paddingVertical: 6,
  },
  chipActive: {
    backgroundColor: '#164E63',
    borderColor: '#38D9F5',
  },
  chipText: {
    color: '#E2E8F0',
    fontSize: 12,
    fontWeight: '600',
  },
  resultCard: {
    backgroundColor: '#0F172A',
    borderColor: '#38BDF8',
    borderWidth: 1,
    borderRadius: 10,
    padding: 12,
    gap: 8,
  },
  resultTopRow: {
    flexDirection: 'row',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: 12,
  },
  resultBadge: {
    color: '#FDE047',
    fontSize: 16,
    fontWeight: '900',
  },
  resultScore: {
    color: '#F8FAFC',
    fontSize: 18,
    fontWeight: '800',
    fontVariant: ['tabular-nums'],
  },
  resultMeta: {
    color: '#94A3B8',
    fontSize: 12,
    fontWeight: '600',
  },
  resultStatsRow: {
    flexDirection: 'row',
    flexWrap: 'wrap',
    gap: 10,
  },
  statText: {
    color: '#E2E8F0',
    fontSize: 12,
    fontWeight: '700',
  },
});
