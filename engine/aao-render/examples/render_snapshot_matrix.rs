//! 票 15：本地出图入口——把离屏快照矩阵的 7 张 PNG 落到 `dist/snapshots/`。
//!
//! ```sh
//! # 兜底绘制（CI 同款、零素材、探针在 tests/snapshot_matrix.rs 里跑）
//! cargo run --manifest-path engine/Cargo.toml -p aao-render --example render_snapshot_matrix
//!
//! # 真实素材（本地人眼复核观感；需要一份 VisualPackBundle JSON，见票 15 的 Comments）
//! cargo run ... --example render_snapshot_matrix -- --bundle dist/snapshots-real/bundle.json
//! ```
//!
//! 无 Vulkan 适配器时（Linux 未装 `mesa-vulkan-drivers`）直接报错退出，不静默出空图。

#[allow(dead_code)]
#[path = "../tests/support/snapshot_matrix.rs"]
mod matrix;

use std::path::PathBuf;

use aao_render::{RenderConfig, VisualPackBundle};

fn main() {
    let mut out_dir: Option<PathBuf> = None;
    let mut bundle: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bundle" => bundle = args.next().map(PathBuf::from),
            path => out_dir = Some(PathBuf::from(path)),
        }
    }

    let (packs, config, with_touches, out_dir, label) = match bundle {
        Some(path) => {
            let text = std::fs::read_to_string(&path).unwrap_or_else(|err| {
                eprintln!("读不到资源包描述 {}：{err}", path.display());
                std::process::exit(1);
            });
            let packs: VisualPackBundle = serde_json::from_str(&text).unwrap_or_else(|err| {
                eprintln!("解析 VisualPackBundle 失败 {}：{err}", path.display());
                std::process::exit(1);
            });
            // 观感口径：音符还原打歌默认大小（探针帧的 0.5 只服务几何测量），
            // 也不再叠那 6 个只为探针服务的假触控点。
            (
                packs,
                RenderConfig::default(),
                false,
                out_dir.unwrap_or_else(|| matrix::default_out_dir().with_file_name("snapshots-real")),
                "真实素材",
            )
        }
        None => (
            VisualPackBundle::default(),
            matrix::snapshot_config(),
            true,
            out_dir.unwrap_or_else(matrix::default_out_dir),
            "兜底绘制",
        ),
    };

    println!("离屏快照矩阵（{label}）→ {}", out_dir.display());
    let snapshots = match matrix::render_snapshots_with(&packs, config, with_touches) {
        Ok(snapshots) => snapshots,
        Err(err) => {
            eprintln!("离屏渲染失败（Linux 需要 mesa-vulkan-drivers / lavapipe）：{err}");
            std::process::exit(1);
        }
    };

    for snapshot in &snapshots {
        match matrix::save_png(snapshot, &out_dir) {
            Ok(path) => println!("  {}x{}  ->  {}", snapshot.width, snapshot.height, path.display()),
            Err(err) => {
                eprintln!("写 PNG 失败：{err}");
                std::process::exit(1);
            }
        }
    }
}
