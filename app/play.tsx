import { useCallback, useEffect, useRef, useState } from 'react';
import { Modal, Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import { useLocalSearchParams, useRouter } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import {
  AaoGameplayView,
  DEFAULT_RENDER_CONFIG,
  RuleProfileCode,
  type GameplayLifecycleEventPayload,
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
  startAudio,
  startRenderSession,
  stopRenderSession,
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
  const [menuOpen, setMenuOpen] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string>('正在初始化 120Hz wgpu 渲染会话…');
  const [lastEvent, setLastEvent] = useState<string>('booting');
  const bundledRootRef = useRef<string | null>(null);
  const mountedRef = useRef(true);

  const loadSelectedChart = useCallback(
    async (nextChartId: TestChartId, nextRuleProfile: RuleProfileCodeValue) => {
      const root = bundledRootRef.current;
      if (!root) {
        setStatusMessage('未内置资源包：仅展示原生 120Hz 场地与多点触控反馈');
        return;
      }
      const spec = TEST_CHARTS[nextChartId];
      const chartPath = toNativeFilePath(`${root}/${spec.chartRel}`);
      const bgmPath = toNativeFilePath(`${root}/${spec.bgmRel}`);
      setStatusMessage(`加载谱面 ${spec.label}…`);

      pauseBgm();
      const chartOk = await loadRenderChartFile(chartPath, nextRuleProfile);
      const duration = await loadBgm(bgmPath);
      if (!mountedRef.current) return;

      if (!chartOk) {
        setStatusMessage(`谱面加载失败（确认已运行 fetch-test-charts 并使用 npm run apk:assets 或 Debug 包）：${spec.chartRel}`);
        return;
      }
      if (!(duration > 0)) {
        setStatusMessage(`谱面已就绪（BGM 未找到，走合成时钟）：${spec.label}`);
      } else {
        setStatusMessage(`运行中 · ${spec.label}`);
      }
      seekBgm(0);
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
      updateRenderConfig(next);
      return next;
    });
  }, []);

  const handleLifecycleEvent = useCallback(
    (event: { nativeEvent: GameplayLifecycleEventPayload }) => {
      const { type, detail } = event.nativeEvent;
      setLastEvent(detail ? `${type}: ${detail}` : type);
      if (type === 'finished') {
        setMenuOpen(true);
      }
    },
    [],
  );

  const handleOpenPause = useCallback(() => {
    pauseBgm();
    setMenuOpen(true);
  }, []);

  const handleResume = useCallback(() => {
    setMenuOpen(false);
    playBgm();
  }, []);

  const handleRestart = useCallback(() => {
    setMenuOpen(false);
    seekBgm(0);
    playBgm();
  }, []);

  const handleExit = useCallback(() => {
    pauseBgm();
    stopRenderSession();
    unloadBgm();
    router.back();
  }, [router]);

  const handleSwitchChart = useCallback(
    async (next: TestChartId) => {
      setChartId(next);
      setMenuOpen(false);
      await loadSelectedChart(next, ruleProfile);
    },
    [loadSelectedChart, ruleProfile],
  );

  const handleToggleRule = useCallback(async () => {
    const next =
      ruleProfile === RuleProfileCode.Aao
        ? RuleProfileCode.BestdoriStandard
        : RuleProfileCode.Aao;
    setRuleProfile(next);
    await loadSelectedChart(chartId, next);
  }, [chartId, loadSelectedChart, ruleProfile]);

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
      {!menuOpen ? (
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

      {/* 离散暂停 / M0 真机验收调参面板：置于 Modal 独立 Window，避免被 Android SurfaceView 透明洞裁掉 */}
      <Modal
        visible={menuOpen}
        transparent
        animationType="fade"
        statusBarTranslucent
        navigationBarTranslucent
        supportedOrientations={['landscape']}
        onRequestClose={handleResume}
      >
        <View style={styles.overlayBackdrop}>
          <View style={styles.overlayCard}>
            <View style={styles.overlayHeader}>
              <View>
                <Text style={styles.overlayTitle}>M0 渲染与触控验收面板</Text>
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
});
