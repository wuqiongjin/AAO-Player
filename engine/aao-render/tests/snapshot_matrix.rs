//! 票 15：CI 离屏渲染快照矩阵（lavapipe 下的像素门禁）。
//!
//! 门禁口径是**几何不变量**，不是 golden hash——逐像素 golden 会随 mesa 版本 / 驱动漂移
//! 产生假红，所以这里只锁三件「实现偏了当场红」的事：
//!
//! 1. 判定线：跨列 ≥80% 宽的亮带行中心 = `round(line_ratio × H)`（±2px）；
//! 2. 轨宽：判定线带内 7 个轨心的等距拟合斜率 = `lane_ratio_w × W`（±1px）；
//! 3. 场地图：顶边贴 `y = 0`（与消失点共线）、底边贴判定线、左右不越出视口。
//!
//! 期望值来自**标定常量**（本文件里独立再写一遍），不复用 `StageTier` 的返回值：否则把
//! `LINE_RATIO_PHONE` 改错 2% 时，期望与渲染会一起漂、测试反而绿。
//!
//! 7 张 PNG 一并落到 `dist/snapshots/<w>x<h>.png`，由 CI 上传供人眼复核。
//! 固定帧的构造（谱面 / 触控 / 安全区 / 采样时刻）全部在 `tests/support/snapshot_matrix.rs`。
//!
//! 无适配器时：未设 `AAO_REQUIRE_GPU=1` 就跳过（裸机本地开发友好），设了就**硬失败**；
//! 有适配器但渲染/读回失败一律红，不受环境变量影响。

#[path = "support/snapshot_matrix.rs"]
mod matrix;

use aao_render::{FieldMetrics, HudLayout, StageTier};

use matrix::{SNAPSHOT_INSETS, SNAPSHOT_MATRIX, Snapshot, SnapshotError, snapshot_config};

/// 官方实测标定值（[票 14] 与 `docs/research/official-stage-geometry.md` §1）。
///
/// 改这里的数必须先有官方画面 / 真机复算证据（见票 14 的待取件：16:9 与 3:2 的官方真值）。
const CALIBRATED_LINE_RATIO_TABLET: f32 = 0.758;
const CALIBRATED_LINE_RATIO_PHONE: f32 = 0.777;
/// `154 / 1334`，即 11.54% W。
const CALIBRATED_LANE_RATIO_W_TABLET: f32 = 154.0 / 1334.0;
const CALIBRATED_LANE_RATIO_W_PHONE: f32 = 0.0872;

/// 亮带判定用的亮度门槛（0..255）：判定线兜底色 `(0.95,0.32,0.58)` 约 115，
/// 场地图约 25、背景约 21，留足余量。
const BRIGHT_LUMINANCE: f32 = 76.0;

/// 判定线亮带要求「跨列宽度」占屏比；音符 / 触控圆盘 / 顶栏都远低于这条线。
const BAND_COLUMN_COVERAGE: f32 = 0.80;

/// 轨心探针的取样带半宽（以轨宽为单位），比 7 轨外沿（`3.5`）略宽一点。
const LANE_SCAN_HALF_SPAN_LANES: f32 = 3.6;

/// 场地图顶/底探针所在的横坐标（以轨宽为单位，落在 7 轨外沿 3.5 与场地图外沿 3.766 之间）。
const FIELD_PROBE_COLUMN_LANES: f32 = 3.55;

/// 判定线带心的容差（票面口径）。
const LINE_CENTER_TOLERANCE_PX: f32 = 2.0;
/// 轨宽拟合斜率、等距残差、轨心居中的容差（票面口径）。
const LANE_TOLERANCE_PX: f32 = 1.0;
/// 场地图左右对称的容差。
const FIELD_CENTER_TOLERANCE_PX: f32 = 2.0;
/// 判定线下方继续向下扫描多少行，确认场地图没有越过判定线。
const BELOW_BAND_SCAN_ROWS: u32 = 40;

#[test]
fn snapshot_matrix_locks_judgement_line_lane_width_and_field_across_seven_aspects() {
    let out_dir = matrix::default_out_dir();
    let snapshots = match matrix::render_snapshots() {
        Ok(snapshots) => snapshots,
        Err(SnapshotError::NoAdapter(err)) => {
            if std::env::var("AAO_REQUIRE_GPU").as_deref() == Ok("1") {
                panic!("AAO_REQUIRE_GPU=1 但离屏渲染不可用（CI 必须装 mesa-vulkan-drivers）：{err}");
            }
            eprintln!("[skip] snapshot_matrix: 无 wgpu 适配器，离屏快照矩阵未执行：{err}");
            return;
        }
        Err(SnapshotError::Render(err)) => {
            panic!("离屏渲染失败（有适配器却渲染不出来，属真回归）：{err}");
        }
    };
    assert_eq!(snapshots.len(), SNAPSHOT_MATRIX.len(), "矩阵分辨率数量与快照数量不一致");

    let mut failures: Vec<String> = Vec::new();
    for snapshot in &snapshots {
        let png = matrix::save_png(snapshot, &out_dir)
            .unwrap_or_else(|e| panic!("快照落盘失败（CI 产物依赖它）：{e}"));
        let report = probe_one(snapshot);
        eprintln!("[snapshot] {} -> {}", report.log, png.display());
        if !report.problems.is_empty() {
            failures.push(format!(
                "{}x{}：{}",
                snapshot.width,
                snapshot.height,
                report.problems.join("；")
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "离屏快照矩阵几何断言失败（PNG 已落 {}，可下载人眼复核）：\n{}",
        out_dir.display(),
        failures.join("\n")
    );
}

/// 单个分辨率的探针结果：一行测量摘要 + 全部失败项。
struct ProbeReport {
    log: String,
    problems: Vec<String>,
}

/// 对单个分辨率跑全部探针（一次跑完，不用逐条重跑）。
fn probe_one(snapshot: &Snapshot) -> ProbeReport {
    let (width, height) = (snapshot.width, snapshot.height);
    let cfg = snapshot_config();
    let metrics = FieldMetrics::compute(width, height, cfg);
    let (expected_line_ratio, expected_lane_ratio_w) = calibrated_ratios(snapshot.expected_tier);
    let expected_line = (expected_line_ratio * height as f32).round();
    let expected_lane = expected_lane_ratio_w * width as f32;
    let mut problems: Vec<String> = Vec::new();

    // ---- 0. 分档 ----
    let tier = StageTier::from_size(width as f32, height as f32);
    if tier != snapshot.expected_tier {
        problems.push(format!(
            "分档 {tier:?} != 期望 {:?}（比例 {:.3}）",
            snapshot.expected_tier,
            width as f32 / height as f32
        ));
    }

    // ---- 1. 判定线亮带 ----
    let band_rows = band_rows_near(snapshot, expected_line);
    if band_rows.is_empty() {
        return ProbeReport {
            log: format!("{width}x{height} {tier:?} 找不到判定线亮带"),
            problems: vec!["找不到跨列 ≥80% 宽的判定线亮带".to_string()],
        };
    }
    let band_top = band_rows[0];
    let band_bottom = band_rows[band_rows.len() - 1];
    let band_center = (band_top as f32 + band_bottom as f32 + 1.0) * 0.5;
    if (band_center - expected_line).abs() > LINE_CENTER_TOLERANCE_PX {
        problems.push(format!(
            "判定线亮带中心 {band_center:.2} 偏离 {expected_line_ratio}×{height} = {expected_line:.2} 超过 {LINE_CENTER_TOLERANCE_PX}px（带行 {band_top}..{band_bottom}）"
        ));
    }

    // ---- 2. 轨宽（判定线带内 7 个轨心的等距拟合） ----
    let mut measured_lane = f32::NAN;
    let mut measured_residual = f32::NAN;
    let band_row = band_rows[band_rows.len() / 2];
    match lane_centers_in_band(snapshot, metrics.center_x, metrics.lane_width, band_row) {
        Ok(centers) => {
            let fit = linear_fit(&centers);
            measured_lane = fit.slope;
            measured_residual = fit.max_residual;
            if (fit.slope - expected_lane).abs() > LANE_TOLERANCE_PX {
                problems.push(format!(
                    "轨宽拟合斜率 {:.3} 偏离 {expected_lane_ratio_w:.4}×{width} = {expected_lane:.3} 超过 {LANE_TOLERANCE_PX}px",
                    fit.slope
                ));
            }
            if fit.max_residual > LANE_TOLERANCE_PX {
                problems.push(format!("7 个轨心不等距，最大残差 {:.3}px", fit.max_residual));
            }
            if (fit.x_at(3.0) - metrics.center_x).abs() > LANE_TOLERANCE_PX {
                problems.push(format!(
                    "轨心拟合中心 {:.2} 偏离消失点 x {:.2} 超过 {LANE_TOLERANCE_PX}px",
                    fit.x_at(3.0),
                    metrics.center_x
                ));
            }
        }
        Err(err) => problems.push(err),
    }

    // ---- 3. 场地图 ----
    let bg = background_reference(snapshot);
    let probe_col = (metrics.center_x + FIELD_PROBE_COLUMN_LANES * metrics.lane_width)
        .clamp(1.0, (width - 2) as f32) as u32;

    if !is_field_like(snapshot.pixel(probe_col, 0), bg) {
        problems.push(format!(
            "场地图顶边没贴 y=0：x={probe_col} 第 0 行像素 {:?}（背景 {bg:?}）",
            snapshot.pixel(probe_col, 0)
        ));
    }
    let above_band = band_top.saturating_sub(1);
    if !is_field_like(snapshot.pixel(probe_col, above_band), bg) {
        problems.push(format!(
            "场地图没贴到判定线：x={probe_col} 判定线上方 1 行（y={above_band}）不是场地图色 {:?}",
            snapshot.pixel(probe_col, above_band)
        ));
    }
    for y in (band_bottom + 2)..height.min(band_bottom + 2 + BELOW_BAND_SCAN_ROWS) {
        if is_field_like(snapshot.pixel(probe_col, y), bg) {
            problems.push(format!("场地图越过判定线：x={probe_col} y={y} 仍是场地图色"));
            break;
        }
    }

    let field_row = (0.30 * metrics.lane_height) as u32;
    match field_run_in_row(snapshot, field_row, bg) {
        Some((left, right)) => {
            if left == 0 || right >= width - 1 {
                problems.push(format!("场地图越出视口：左右 {left}..{right}（屏宽 {width}）"));
            }
            let span_center = (left as f32 + right as f32 + 1.0) * 0.5;
            if (span_center - metrics.center_x).abs() > FIELD_CENTER_TOLERANCE_PX {
                problems.push(format!(
                    "场地图左右不对称：中心 {span_center:.2} vs 消失点 {:.2}",
                    metrics.center_x
                ));
            }
        }
        None => problems.push(format!("y={field_row} 这一行找不到场地图")),
    }

    // ---- 4. 顶栏 HUD（票 15 回填 + 票 16 口径锁测）----
    let hud = HudLayout::compute(&metrics, SNAPSHOT_INSETS);
    let usable_w = (width as f32 - SNAPSHOT_INSETS.left - SNAPSHOT_INSETS.right).max(1.0);
    let expected_score_ratio = (652.0 / 1920.0) * match tier {
        StageTier::Phone => CALIBRATED_LANE_RATIO_W_PHONE / CALIBRATED_LANE_RATIO_W_TABLET,
        StageTier::Tablet => 1.0,
    };
    let actual_score_ratio = hud.score_box.w / usable_w;
    if (actual_score_ratio - expected_score_ratio).abs() > 1e-4 {
        problems.push(format!(
            "HUD 顶栏档内占比漂移：score_box/usable_w = {actual_score_ratio:.5} vs 期望 {expected_score_ratio:.3}"
        ));
    }
    if hud.top_y < SNAPSHOT_INSETS.top - 0.5
        || hud.score_box.x < SNAPSHOT_INSETS.left - 0.5
        || hud.pause_box.right() > width as f32 - SNAPSHOT_INSETS.right + 0.5
    {
        problems.push(format!(
            "HUD 顶栏越过安全区：top_y={:.1}, score_x={:.1}, pause_right={:.1}",
            hud.top_y,
            hud.score_box.x,
            hud.pause_box.right()
        ));
    }
    if hud.score_box.right() >= hud.life_box.x || hud.life_box.right() >= hud.pause_box.x {
        problems.push(format!(
            "HUD 顶栏左右/暂停重叠：score_r={:.1}, life={:.1}..{:.1}, pause_x={:.1}",
            hud.score_box.right(),
            hud.life_box.x,
            hud.life_box.right(),
            hud.pause_box.x
        ));
    }
    if hud.score_band.x < hud.score_box.x || hud.score_band.right() > hud.score_box.right()
        || hud.life_fill_max.x < hud.life_box.x || hud.life_fill_max.right() > hud.life_box.right()
    {
        problems.push("HUD 内槽越出外框".to_string());
    }
    let score_mid_y = (hud.score_box.y + hud.score_box.h * 0.5).round() as u32;
    let s_scan_x0 = (hud.score_box.x - 16.0).max(0.0).floor() as u32;
    let s_scan_x1 = (hud.score_box.right() + 16.0).min(hud.life_box.x - 2.0).ceil() as u32;
    let mut sbox_min = u32::MAX;
    let mut sbox_max = 0u32;
    for x in s_scan_x0..=s_scan_x1 {
        let px = snapshot.pixel(x, score_mid_y);
        if px[2] >= bg[2].saturating_add(20) {
            sbox_min = sbox_min.min(x);
            sbox_max = sbox_max.max(x);
        }
    }
    if sbox_min == u32::MAX {
        problems.push(format!("分数框 y={score_mid_y} 未检测到实绘像素"));
    } else {
        let measured_sw = (sbox_max - sbox_min + 1) as f32;
        if (measured_sw - hud.score_box.w).abs() > 3.0 || (sbox_min as f32) < SNAPSHOT_INSETS.left - 1.0 {
            problems.push(format!(
                "分数框像素越界/宽度偏移：实测 x={sbox_min}..{sbox_max} (宽 {measured_sw:.1}) vs 期望 {:.1}..{:.1} (宽 {:.1})",
                hud.score_box.x, hud.score_box.right(), hud.score_box.w
            ));
        }
    }
    let life_mid_y = (hud.life_fill_max.y + hud.life_fill_max.h * 0.5).round() as u32;
    let scan_x0 = (hud.life_fill_max.x - 16.0).max(0.0).floor() as u32;
    let scan_x1 = (hud.life_fill_max.right() + 16.0).min(width as f32 - 1.0).ceil() as u32;
    let mut green_min = u32::MAX;
    let mut green_max = 0u32;
    for x in scan_x0..=scan_x1 {
        let px = snapshot.pixel(x, life_mid_y);
        if px[1] > px[0].saturating_add(40) && px[1] > px[2].saturating_add(40) {
            green_min = green_min.min(x);
            green_max = green_max.max(x);
        }
    }
    if green_min == u32::MAX {
        problems.push(format!("生命条 y={life_mid_y} 未检测到绿色填充"));
    } else {
        let measured_life_w = (green_max - green_min + 1) as f32;
        if (measured_life_w - hud.life_fill_max.w).abs() > 3.0
            || (green_min as f32 - hud.life_fill_max.x).abs() > 3.0
        {
            problems.push(format!(
                "生命条像素未对齐内槽：实测 x={green_min}..{green_max} (宽 {measured_life_w:.1}) vs 期望 {:.1}..{:.1} (宽 {:.1})",
                hud.life_fill_max.x,
                hud.life_fill_max.right(),
                hud.life_fill_max.w
            ));
        }
    }

    ProbeReport {
        log: format!(
            "{width}x{height} {tier:?} 判定线 {band_center:.2}/{expected_line:.2} 轨宽 {measured_lane:.3}/{expected_lane:.3}（残差 {measured_residual:.3}） HUD_w={:.1}%",
            actual_score_ratio * 100.0
        ),
        problems,
    }
}

fn calibrated_ratios(tier: StageTier) -> (f32, f32) {
    match tier {
        StageTier::Tablet => (CALIBRATED_LINE_RATIO_TABLET, CALIBRATED_LANE_RATIO_W_TABLET),
        StageTier::Phone => (CALIBRATED_LINE_RATIO_PHONE, CALIBRATED_LANE_RATIO_W_PHONE),
    }
}

#[inline]
fn luminance(px: [u8; 4]) -> f32 {
    0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32
}

/// 判定线亮带：跨列 ≥80% 的亮行里，取离期望判定线**最近的那一段连续行**。
///
/// 只取一段（而不是全局首末行）是为了将来画面上多出一条全宽亮带时，探针不会把两段
/// 一起算进带心、量出一个既不是判定线也不是新带子的中间值。
fn band_rows_near(snapshot: &Snapshot, expected_line: f32) -> Vec<u32> {
    let need = (snapshot.width as f32 * BAND_COLUMN_COVERAGE).ceil() as u32;
    let mut best: Vec<u32> = Vec::new();
    let mut run: Vec<u32> = Vec::new();
    for y in 0..snapshot.height {
        let bright = (0..snapshot.width)
            .filter(|&x| luminance(snapshot.pixel(x, y)) >= BRIGHT_LUMINANCE)
            .count() as u32;
        if bright >= need {
            run.push(y);
            continue;
        }
        keep_band_closer(&mut best, std::mem::take(&mut run), expected_line);
    }
    keep_band_closer(&mut best, run, expected_line);
    best
}

fn keep_band_closer(best: &mut Vec<u32>, candidate: Vec<u32>, expected_line: f32) {
    if candidate.is_empty() {
        return;
    }
    let distance = |rows: &[u32]| {
        let center = (rows[0] as f32 + rows[rows.len() - 1] as f32 + 1.0) * 0.5;
        (center - expected_line).abs()
    };
    if best.is_empty() || distance(&candidate) < distance(best) {
        *best = candidate;
    }
}

/// 判定线带内（`y` 行）按颜色找 7 个轨心：返回每段连续列的几何中心。
///
/// 兜底绘制下 7 个 tap 是纯色方块（`note_size = 0.5` 时宽 `0.675 × 轨宽`，彼此留缝），
/// 判定线本身是粉色（R > G），所以「G 明显大于 R」的列只会命中音符本体。
fn lane_centers_in_band(
    snapshot: &Snapshot,
    center_x: f32,
    lane_width: f32,
    y: u32,
) -> Result<Vec<f32>, String> {
    let half = LANE_SCAN_HALF_SPAN_LANES * lane_width;
    let x0 = (center_x - half).max(0.0) as u32;
    let x1 = (center_x + half).min((snapshot.width - 1) as f32) as u32;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut start: Option<u32> = None;
    for x in x0..=x1 {
        match (is_note_like(snapshot.pixel(x, y)), start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                runs.push((s, x - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, x1));
    }
    // 只保留够宽的段，滤掉纯色方块边缘的零星像素。
    let min_run = (lane_width * 0.25) as u32;
    let centers: Vec<f32> = runs
        .iter()
        .filter(|(a, b)| b - a + 1 >= min_run)
        .map(|(a, b)| (*a as f32 + *b as f32 + 1.0) * 0.5)
        .collect();
    if centers.len() != 7 {
        return Err(format!(
            "y={y} 行轨心识别失败：宽度达标的连续段 {} 个，原始段 {runs:?}",
            centers.len()
        ));
    }
    Ok(centers)
}

/// 音符兜底色（没有图集时的 plain tap）是青蓝色：G 明显高于 R，且 B 接近满值。
#[inline]
fn is_note_like(px: [u8; 4]) -> bool {
    px[1] as i32 - px[0] as i32 >= 40 && px[2] >= 200
}

/// 场地图比背景亮一档（`(0.08,0.11,0.18) @ 0.78` 叠在 `(0.05,0.07,0.11)` 上）。
#[inline]
fn is_field_like(px: [u8; 4], bg: [u8; 4]) -> bool {
    px[0] as i32 >= bg[0] as i32 + 4 && px[2] as i32 >= bg[2] as i32 + 8
}

/// 背景是整屏最暗的东西：四角取最暗的一个当参照，单点取样一旦将来被角标盖住就换角。
fn background_reference(snapshot: &Snapshot) -> [u8; 4] {
    let (w, h) = (snapshot.width, snapshot.height);
    [(2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)]
        .into_iter()
        .map(|(x, y)| snapshot.pixel(x, y))
        .min_by(|a, b| luminance(*a).total_cmp(&luminance(*b)))
        .expect("四角取样不为空")
}

/// 某一行的场地图左右边界（列索引，含端点）。
fn field_run_in_row(snapshot: &Snapshot, y: u32, bg: [u8; 4]) -> Option<(u32, u32)> {
    let y = y.min(snapshot.height - 1);
    let first = (0..snapshot.width).find(|&x| is_field_like(snapshot.pixel(x, y), bg))?;
    let last = (0..snapshot.width).rev().find(|&x| is_field_like(snapshot.pixel(x, y), bg))?;
    Some((first, last))
}

struct LinearFit {
    slope: f32,
    intercept: f32,
    max_residual: f32,
}

impl LinearFit {
    /// 拟合出的第 `lane` 号轨心横坐标。
    fn x_at(&self, lane: f32) -> f32 {
        self.intercept + self.slope * lane
    }
}

/// 以轨道序号为自变量对轨心横坐标做最小二乘：斜率即轨宽。
fn linear_fit(xs: &[f32]) -> LinearFit {
    let n = xs.len() as f32;
    let mean_i = (n - 1.0) * 0.5;
    let mean_x = xs.iter().sum::<f32>() / n;
    let mut num = 0.0f32;
    let mut den = 0.0f32;
    for (i, x) in xs.iter().enumerate() {
        let di = i as f32 - mean_i;
        num += di * (x - mean_x);
        den += di * di;
    }
    let slope = num / den;
    let intercept = mean_x - slope * mean_i;
    let fit = LinearFit { slope, intercept, max_residual: 0.0 };
    let max_residual = xs
        .iter()
        .enumerate()
        .map(|(i, x)| (x - fit.x_at(i as f32)).abs())
        .fold(0.0f32, f32::max);
    LinearFit { max_residual, ..fit }
}
