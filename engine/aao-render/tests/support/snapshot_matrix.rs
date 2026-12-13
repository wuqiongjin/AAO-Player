//! 票 15 阶段 1：CI 离屏渲染快照矩阵的「固定帧」与出图实现。
//!
//! 这里只负责**产出可测的像素**：同一套固定帧（固定谱面、固定 6 指触控、固定安全区、
//! 固定采样时刻）在 7 种真实屏幕比例下各出一次 RGBA8。像素探针在
//! `tests/snapshot_matrix.rs`，人眼复核用的 PNG 落盘由 `examples/render_snapshot_matrix.rs`
//! 复用本模块。
//!
//! 全程零素材：只用 `aao-render` 的**程序化兜底绘制**（背景/场地图/判定线/音符/顶栏），
//! 因此不依赖 `.local-assets`（gitignore），CI 里能真跑。真实资产包观感属阶段 2（合成 fixture）。
//!
//! # 为什么固定帧里要放 7 个同时刻 plain tap
//!
//! 兜底绘制里唯一「每个轨道都各有一份」的像素特征是音符本体：没有图集时 `emit_notes`
//! 会用轨道中心画一块纯色方块。把 7 个 tap 安排在采样时刻正好落判定线（`a = 1.0`），
//! 它们的中心就是 7 个轨心，可直接做等距拟合反推轨宽。音符默认宽度 `1.35 × 轨宽` 已超过
//! 一个轨道间距，相邻会互相吞掉，所以探针帧把 `note_size` 压到 `0.5`（音符宽 `0.675 × 轨宽`），
//! 让 7 块之间留出可分辨的缝——这是**探针帧口径**，不代表打歌默认值。
//!
//! 采样时刻取 `hit - 1µs`：Auto 的轨道闪光 / 命中粒子只在 `real_seconds <= now` 时触发，
//! 差 1µs 就不会在判定线上叠一层加色高光，而音符仍按 `a ≈ 1`（偏差 < 0.01px）落在线上。

use std::path::{Path, PathBuf};

use aao_chart::{CompileOptions, CompiledPlayChart, compile_chart, parse_chart_json};
use aao_judge::{ActiveTouchTracker, TouchEvent, TouchPhase};
use aao_render::{
    FieldMetrics, FrameTelemetry, GpuContext, RenderConfig, SafeInsetsPx, SceneFrame, StageTier,
    VisualPackBundle, render_scene_offscreen_rgba8,
};

/// 快照矩阵：`(宽, 高, 期望分档)`，覆盖五种真实比例 + 两台 iPad 原生分辨率。
///
/// 顺序固定（20:9 → 19.5:9 → 16:9 → 3:2 → 4:3 → iPad 11" → iPad 12.9"），
/// CI 日志与 PNG 文件名都按这个顺序稳定输出。加一档只改这张表。
pub const SNAPSHOT_MATRIX: [(u32, u32, StageTier); 7] = [
    (2400, 1080, StageTier::Phone), // 20:9 手机
    (2556, 1179, StageTier::Phone), // 19.5:9 手机（iPhone 14 Pro 原生）
    (1920, 1080, StageTier::Phone), // 16:9 手机（唯一踩在分档阈值上方的 16:9 样本）
    (2160, 1440, StageTier::Tablet), // 3:2 平板
    (2048, 1536, StageTier::Tablet), // 4:3 平板
    (2388, 1668, StageTier::Tablet), // iPad Pro 11"
    (2732, 2048, StageTier::Tablet), // iPad Pro 12.9"
];

/// 固定安全区（物理像素）。四边都取非零值，让顶栏/调试角标的避让逻辑真的被画出来，
/// 同时留出与刘海/圆角无关的确定性边距。
pub const SNAPSHOT_INSETS: SafeInsetsPx = SafeInsetsPx { left: 80.0, top: 32.0, right: 40.0, bottom: 24.0 };

/// 探针帧的采样时刻：7 个 tap 都在 `SNAPSHOT_HIT_SEC` 落线，采样提前 1µs 避开 Auto 命中特效。
pub const SNAPSHOT_SAMPLE_SEC: f64 = SNAPSHOT_HIT_SEC - 1e-6;

/// 7 个轨心 tap 的落线时刻（BPM 120 下 beat 20 = 10s）。
pub const SNAPSHOT_HIT_SEC: f64 = 10.0;

/// 固定谱面：BPM 120；7 个 tap 在 beat 20 同时落线；之后三拍各一个 tap 用来展示近大远小的收束。
///
/// 全部是程序化字符串，不读任何素材文件。
const SNAPSHOT_CHART_JSON: &str = r#"[
    { "type": "BPM", "beat": 0, "bpm": 120 },
    { "type": "Single", "beat": 20.0, "lane": 0 },
    { "type": "Single", "beat": 20.0, "lane": 1 },
    { "type": "Single", "beat": 20.0, "lane": 2 },
    { "type": "Single", "beat": 20.0, "lane": 3 },
    { "type": "Single", "beat": 20.0, "lane": 4 },
    { "type": "Single", "beat": 20.0, "lane": 5 },
    { "type": "Single", "beat": 20.0, "lane": 6 },
    { "type": "Single", "beat": 20.5, "lane": 1 },
    { "type": "Single", "beat": 21.0, "lane": 3 },
    { "type": "Single", "beat": 21.5, "lane": 5 }
]"#;

/// 固定 6 指落点：左侧 3 指 + 右侧 3 指（`(距该侧边缘的物理像素偏移, 屏高比例)`）。
///
/// 刻意放在 7 轨跨度**之外**的外空白：`lane_height` 处那圈触控指示圆盘会一直画出来，
/// 若落在轨道内就会盖住判定线亮带与 7 个轨心音符，探针便量不到原始几何。
/// 偏移量取小值是为了在最窄的边距（iPad 12.9" 的场地图左边缘约 178px）里也不越界。
pub const SNAPSHOT_TOUCH_EDGE_OFFSETS: [(f32, f32); 6] = [
    (24.0, 0.80),
    (60.0, 0.86),
    (96.0, 0.74),
    (-24.0, 0.80),
    (-60.0, 0.86),
    (-96.0, 0.74),
];

/// 探针帧渲染配置：只压 `note_size`（见模块注释），其余全用默认值。
pub fn snapshot_config() -> RenderConfig {
    RenderConfig { note_size: 0.5, ..RenderConfig::default() }
}

/// 编译固定谱面。解析失败属实现事故，直接 panic 让门禁红。
pub fn snapshot_chart() -> CompiledPlayChart {
    let parsed = parse_chart_json(SNAPSHOT_CHART_JSON).expect("固定谱面必须是合法 Bestdori JSON");
    compile_chart(&parsed, CompileOptions::default())
}

/// 固定 6 指触控轨迹（`height` 决定纵向落点比例）。
pub fn snapshot_touches(width: u32, height: u32) -> ActiveTouchTracker {
    let mut touches = ActiveTouchTracker::new();
    let (w, h) = (width as f32, height as f32);
    for (id, (dx, fy)) in SNAPSHOT_TOUCH_EDGE_OFFSETS.into_iter().enumerate() {
        let x = if dx < 0.0 { w + dx } else { dx };
        touches.apply(TouchEvent {
            pointer_id: id as u32,
            phase: TouchPhase::Down,
            x_px: x,
            y_px: h * fy,
            host_time_ns: 1_000_000 + id as u64,
            is_historical: false,
        });
    }
    touches
}

/// 一帧离屏渲染结果（RGBA8，未做行对齐填充）与它应有的分档。
pub struct Snapshot {
    pub width: u32,
    pub height: u32,
    pub expected_tier: StageTier,
    pub rgba: Vec<u8>,
}

impl Snapshot {
    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * self.width + x) * 4) as usize;
        [self.rgba[idx], self.rgba[idx + 1], self.rgba[idx + 2], self.rgba[idx + 3]]
    }
}

/// 矩阵渲染的失败原因。区分「没有适配器」与「有适配器但渲染失败」——
/// 后者是真回归，调用方必须红，不能当环境缺失跳过。
pub enum SnapshotError {
    NoAdapter(String),
    Render(String),
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAdapter(err) | Self::Render(err) => f.write_str(err),
        }
    }
}

/// 一次性渲染整张矩阵（程序化兜底绘制，CI 口径）。
///
/// 只创建一次 `GpuContext`：7 个分辨率共用同一个 `wgpu::Device`，在 lavapipe 上也只要
/// 一次适配器握手。管线由 `render_scene_offscreen_rgba8` 按需编译。
pub fn render_snapshots() -> Result<Vec<Snapshot>, SnapshotError> {
    render_snapshots_with(&VisualPackBundle::default(), snapshot_config(), true)
}

/// 同一固定帧，换成调用方给的资源包 / 渲染配置 / 是否叠加固定 6 指（本地真实素材复核走这条）。
///
/// **不走门禁**：真实图集下「7 块纯色轨心 / 场地图比背景亮一档」这些像素前提不成立，
/// 探针会失效，所以探针只跑 [`render_snapshots`]（兜底绘制）。
pub fn render_snapshots_with(
    packs: &VisualPackBundle,
    config: RenderConfig,
    with_touches: bool,
) -> Result<Vec<Snapshot>, SnapshotError> {
    let mut ctx = GpuContext::new(None).map_err(SnapshotError::NoAdapter)?;
    ctx.apply_visual_packs(packs);

    let chart = snapshot_chart();
    let mut out = Vec::with_capacity(SNAPSHOT_MATRIX.len());
    for (width, height, expected_tier) in SNAPSHOT_MATRIX {
        let metrics = FieldMetrics::compute(width, height, config);
        let touches = if with_touches { snapshot_touches(width, height) } else { ActiveTouchTracker::new() };
        let mut scene = SceneFrame::new();
        scene.build(
            Some(&chart),
            packs,
            &ctx.tex_dims,
            &metrics,
            config,
            SNAPSHOT_INSETS,
            &touches,
            FrameTelemetry {
                fps: 120.0,
                now_sec: SNAPSHOT_SAMPLE_SEC,
                is_playing: true,
                display_link_ms: 8.3,
                acquire_ms: 0.4,
                cpu_ms: 1.1,
                wait_ms: 6.8,
            },
        );
        let rgba = render_scene_offscreen_rgba8(&mut ctx, width, height, config, &[], &scene)
            .map_err(|e| SnapshotError::Render(format!("{width}x{height}: {e}")))?;
        if rgba.len() != (width as usize) * (height as usize) * 4 {
            return Err(SnapshotError::Render(format!(
                "{width}x{height}: readback length {} != {}",
                rgba.len(),
                (width as usize) * (height as usize) * 4
            )));
        }
        out.push(Snapshot { width, height, expected_tier, rgba });
    }
    Ok(out)
}

/// 仓库根下的 `dist/snapshots/`（gitignore）；CI 直接把该目录上传为构建产物。
pub fn default_out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dist/snapshots")
}

/// 落盘为 `<w>x<h>.png`，返回实际写入路径。
pub fn save_png(snapshot: &Snapshot, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{}x{}.png", snapshot.width, snapshot.height));
    image::save_buffer(&path, &snapshot.rgba, snapshot.width, snapshot.height, image::ColorType::Rgba8)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}
