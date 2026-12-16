//! 120Hz `wgpu` gameplay renderer, WGSL slide band rasterizer, and phone/tablet projection.

pub mod assets;
pub mod band;
pub mod config;
pub mod font;
pub mod geometry;
pub mod gpu;
pub mod scene;
pub mod session;
pub mod shaders;

pub use assets::{
    BAND_CROSS_LUT_SIZE, BAND_LONGITUDINAL_LUT_SIZE, BAND_LUT_ROWS, BackgroundSkinBundle,
    BandLutTextureData, BandMaterialLut, DecodedImage, DirectionalFlickBundle, DirectionalInk,
    FieldSkinBundle, GameUiBundle, GameUiJudgeBundle, JudgeKind, JudgeRegionsDesc, NoteSkinBundle,
    PackRect, VisualPackBundle,
};
pub use band::{
    BandBuilderScratch, BandPoint, BandVertex, build_slide_band_vertices,
    build_slide_band_vertices_filtered, split_band_at_folds,
};
pub use config::{
    JUDGEMENT_LINE_Y_MAX, JUDGEMENT_LINE_Y_MIN, LANE_WIDTH_SCALE_MAX, LANE_WIDTH_SCALE_MIN,
    MAX_LIFE, RenderConfig, SafeInsetsPx,
};
pub use geometry::{
    FieldMetrics, HudLayout, StageTier, ScreenRect, approach_a, approach_seconds, combo_pop_scale,
    is_visual_in_window,
};
pub use gpu::{GpuContext, render_offscreen_rgba8, render_scene_offscreen_rgba8, strip_srgb_format};
pub use scene::{
    BlendKind, FrameTelemetry, SceneFrame, SpriteBatch, SpriteBatchList, SpriteVertex,
    TextureDimensions, TextureSlot,
};
pub use session::{AudioSessionBridge, LifecycleEvent, PauseButtonHitTracker, RenderSession, SessionHotHandles, VsyncSignal};

pub const CRATE_NAME: &str = "aao-render";
