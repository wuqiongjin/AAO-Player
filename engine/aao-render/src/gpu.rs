//! Singleton `wgpu` GPU runtime, precompiled pipelines, path-keyed texture cache, and offscreen smoke path.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use aao_chart::CompiledPlayChart;
use aao_judge::ActiveTouchTracker;
use bytemuck::{Pod, Zeroable};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferBindingType, BufferDescriptor, BufferUsages, Color, ColorTargetState,
    ColorWrites, CommandEncoderDescriptor, CompositeAlphaMode, Device, DeviceDescriptor,
    Extent3d, Features, FilterMode, FragmentState, Instance, Limits, LoadOp, MultisampleState,
    Operations, Origin3d, PipelineCompilationOptions, PipelineLayoutDescriptor, PollType,
    PowerPreference, PresentMode, PrimitiveState, PrimitiveTopology, Queue, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, RequestAdapterOptions, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    StoreOp, Surface, SurfaceConfiguration, SurfaceTargetUnsafe, TexelCopyBufferInfo,
    TexelCopyBufferLayout, TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewDimension, VertexAttribute, VertexBufferLayout, VertexFormat,
    VertexState, VertexStepMode,
};

use crate::assets::{
    BAND_CROSS_LUT_SIZE, BAND_LUT_ROWS, BandLutTextureData, VisualPackBundle, load_rgba_image,
};
use crate::band::{BandBuilderScratch, BandVertex, build_slide_band_vertices};
use crate::config::{RenderConfig, SafeInsetsPx};
use crate::font::{PROC_ATLAS_H, PROC_ATLAS_W, build_procedural_atlas_rgba};
use crate::geometry::FieldMetrics;
use crate::scene::{BlendKind, FrameTelemetry, SceneFrame, SpriteVertex, TextureDimensions, TextureSlot};
use crate::shaders::{BAND_WGSL, SPRITE_WGSL};

const INITIAL_BAND_VB_BYTES: u64 = 256 * 1024;
const INITIAL_SPRITE_VB_BYTES: u64 = 512 * 1024;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BandUniforms {
    size: [f32; 2],
    opacity: f32,
    _pad0: f32,
    color_normal: [f32; 4],
    color_sp: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ScreenUniforms {
    size: [f32; 2],
    _pad: [f32; 2],
}

/// Strips sRGB suffix so blending occurs directly in sRGB space (matching BanG Dream & Canvas2D).
pub fn strip_srgb_format(format: TextureFormat) -> TextureFormat {
    match format {
        TextureFormat::Bgra8UnormSrgb => TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba8UnormSrgb => TextureFormat::Rgba8Unorm,
        other => other,
    }
}

struct CachedTexture {
    _texture: Texture,
    bind_group: BindGroup,
    width: u32,
    height: u32,
}

struct PipelineSet {
    format: TextureFormat,
    band: RenderPipeline,
    sprite_alpha: RenderPipeline,
    sprite_additive: RenderPipeline,
}

/// Singleton GPU runtime reused across gameplay sessions to prevent driver leaks and enable instant re-entry.
pub struct GpuContext {
    pub instance: Instance,
    pub adapter: wgpu::Adapter,
    pub device: Device,
    pub queue: Queue,
    sampler: Sampler,
    band_bgl: BindGroupLayout,
    screen_bgl: BindGroupLayout,
    tex_bgl: BindGroupLayout,
    pipelines: Option<PipelineSet>,
    screen_ub: Buffer,
    screen_bg: BindGroup,
    band_ub: Buffer,
    band_lut_tex: Texture,
    band_bg: BindGroup,
    band_colors: ([f32; 3], [f32; 3]),
    band_lut_key: (Option<String>, Option<String>),
    band_vb: Buffer,
    band_vb_cap: u64,
    sprite_vb: Buffer,
    sprite_vb_cap: u64,
    procedural_tex: CachedTexture,
    texture_cache: HashMap<String, CachedTexture>,
    slot_paths: [Option<String>; TextureSlot::COUNT],
    pub tex_dims: TextureDimensions,
}

static GLOBAL_GPU: OnceLock<Mutex<Option<GpuContext>>> = OnceLock::new();

pub fn global_gpu_lock() -> &'static Mutex<Option<GpuContext>> {
    GLOBAL_GPU.get_or_init(|| Mutex::new(None))
}

impl GpuContext {
    /// Initializes a `GpuContext` compatible with an optional `Surface` (or headless offscreen).
    pub fn new(compatible_surface: Option<&Surface<'_>>) -> Result<Self, String> {
        Self::new_with_instance(Instance::default(), compatible_surface)
    }

    /// Initializes a `GpuContext` reusing an existing `wgpu::Instance` (required when creating
    /// the first surface before requesting a compatible adapter).
    pub fn new_with_instance(
        instance: Instance,
        compatible_surface: Option<&Surface<'_>>,
    ) -> Result<Self, String> {
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            compatible_surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no compatible wgpu GPU adapter: {e}"))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("aao-render-device"),
            required_features: Features::empty(),
            required_limits: Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("failed to request wgpu device: {e}"))?;

        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("aao-linear-sampler"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });

        let band_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("aao-band-bgl"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX_FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        // Mobile-safe: non-filterable R32Float sampled strictly via textureLoad.
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let screen_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("aao-screen-bgl"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("aao-sprite-tex-bgl"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let screen_ub = device.create_buffer(&BufferDescriptor {
            label: Some("aao-screen-ub"),
            size: std::mem::size_of::<ScreenUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("aao-screen-bg"),
            layout: &screen_bgl,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: screen_ub.as_entire_binding(),
            }],
        });

        let band_ub = device.create_buffer(&BufferDescriptor {
            label: Some("aao-band-ub"),
            size: std::mem::size_of::<BandUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let band_lut_tex = device.create_texture(&TextureDescriptor {
            label: Some("aao-band-lut"),
            size: Extent3d {
                width: BAND_CROSS_LUT_SIZE as u32,
                height: BAND_LUT_ROWS as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::R32Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let band_lut_view = band_lut_tex.create_view(&TextureViewDescriptor::default());
        let band_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("aao-band-bg"),
            layout: &band_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: band_ub.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&band_lut_view),
                },
            ],
        });

        let band_vb = device.create_buffer(&BufferDescriptor {
            label: Some("aao-band-vb"),
            size: INITIAL_BAND_VB_BYTES,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sprite_vb = device.create_buffer(&BufferDescriptor {
            label: Some("aao-sprite-vb"),
            size: INITIAL_SPRITE_VB_BYTES,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let proc_rgba = build_procedural_atlas_rgba();
        let procedural_tex =
            upload_rgba_texture(&device, &queue, &tex_bgl, &sampler, PROC_ATLAS_W, PROC_ATLAS_H, &proc_rgba, "aao-proc-atlas");

        let mut tex_dims = TextureDimensions::default();
        tex_dims.dims[TextureSlot::Procedural as usize] = (PROC_ATLAS_W, PROC_ATLAS_H);
        tex_dims.loaded[TextureSlot::Procedural as usize] = true;

        let mut ctx = Self {
            instance,
            adapter,
            device,
            queue,
            sampler,
            band_bgl,
            screen_bgl,
            tex_bgl,
            pipelines: None,
            screen_ub,
            screen_bg,
            band_ub,
            band_lut_tex,
            band_bg,
            band_colors: ([0.22, 0.86, 0.47], [0.30, 0.92, 0.55]),
            band_lut_key: (None, None),
            band_vb,
            band_vb_cap: INITIAL_BAND_VB_BYTES,
            sprite_vb,
            sprite_vb_cap: INITIAL_SPRITE_VB_BYTES,
            procedural_tex,
            texture_cache: HashMap::new(),
            slot_paths: std::array::from_fn(|_| None),
            tex_dims,
        };

        // Upload default band LUT immediately so fallback bands are valid even before skin packs load.
        let default_lut = BandLutTextureData::load_from_paths(None, None);
        ctx.upload_band_lut(&default_lut);
        Ok(ctx)
    }

    /// Ensures shader pipelines are precompiled for `target_format` (non-sRGB).
    pub fn ensure_pipelines(&mut self, format: TextureFormat) {
        let format = strip_srgb_format(format);
        if self.pipelines.as_ref().is_some_and(|p| p.format == format) {
            return;
        }
        let band_shader = self.device.create_shader_module(ShaderModuleDescriptor {
            label: Some("aao-band-wgsl"),
            source: ShaderSource::Wgsl(BAND_WGSL.into()),
        });
        let sprite_shader = self.device.create_shader_module(ShaderModuleDescriptor {
            label: Some("aao-sprite-wgsl"),
            source: ShaderSource::Wgsl(SPRITE_WGSL.into()),
        });

        let band_layout = self.device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("aao-band-pl"),
            bind_group_layouts: &[Some(&self.band_bgl)],
            immediate_size: 0,
        });
        let sprite_layout = self.device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("aao-sprite-pl"),
            bind_group_layouts: &[Some(&self.screen_bgl), Some(&self.tex_bgl)],
            immediate_size: 0,
        });

        let alpha_blend = BlendState::ALPHA_BLENDING;
        let additive_blend = BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::SrcAlpha,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
        };

        let band_attrs = [
            VertexAttribute { format: VertexFormat::Float32x2, offset: 0, shader_location: 0 },
            VertexAttribute { format: VertexFormat::Float32x3, offset: 8, shader_location: 1 },
            VertexAttribute { format: VertexFormat::Float32, offset: 20, shader_location: 2 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 24, shader_location: 3 },
        ];
        let band = self.device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("aao-band-pipeline"),
            layout: Some(&band_layout),
            vertex: VertexState {
                module: &band_shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: std::mem::size_of::<BandVertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &band_attrs,
                })],
            },
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &band_shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sprite_attrs = [
            VertexAttribute { format: VertexFormat::Float32x2, offset: 0, shader_location: 0 },
            VertexAttribute { format: VertexFormat::Float32x2, offset: 8, shader_location: 1 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 16, shader_location: 2 },
            VertexAttribute { format: VertexFormat::Uint32, offset: 32, shader_location: 3 },
        ];
        let make_sprite = |label, blend| {
            self.device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sprite_layout),
                vertex: VertexState {
                    module: &sprite_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &[Some(VertexBufferLayout {
                        array_stride: std::mem::size_of::<SpriteVertex>() as u64,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &sprite_attrs,
                    })],
                },
                primitive: PrimitiveState { topology: PrimitiveTopology::TriangleList, ..Default::default() },
                depth_stencil: None,
                multisample: MultisampleState::default(),
                fragment: Some(FragmentState {
                    module: &sprite_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let sprite_alpha = make_sprite("aao-sprite-alpha", alpha_blend);
        let sprite_additive = make_sprite("aao-sprite-additive", additive_blend);
        self.pipelines = Some(PipelineSet { format, band, sprite_alpha, sprite_additive });
    }

    /// Configures a `wgpu::Surface` with non-sRGB Unorm format and `desired_maximum_frame_latency = 2` (triple buffering).
    pub fn configure_surface(
        &mut self,
        surface: &Surface<'_>,
        width: u32,
        height: u32,
    ) -> TextureFormat {
        let caps = surface.get_capabilities(&self.adapter);
        let preferred = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(TextureFormat::Bgra8Unorm);
        let format = strip_srgb_format(preferred);
        let view_formats = if preferred != format { vec![format] } else { Vec::new() };
        let present_mode = if caps.present_modes.contains(&PresentMode::AutoVsync) {
            PresentMode::AutoVsync
        } else {
            PresentMode::Fifo
        };
        let alpha_mode = if caps.alpha_modes.contains(&CompositeAlphaMode::Opaque) {
            CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes.first().copied().unwrap_or(CompositeAlphaMode::Auto)
        };

        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format: preferred,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats,
        };
        surface.configure(&self.device, &config);
        self.ensure_pipelines(format);
        format
    }

    /// Loads or reuses cached GPU textures for all paths declared in `packs` (skin swap only loads changed paths).
    pub fn apply_visual_packs(&mut self, packs: &VisualPackBundle) {
        let mappings: [(TextureSlot, Option<&str>); 16] = [
            (TextureSlot::Background, packs.bg_skin.background_path.as_deref()),
            (TextureSlot::Field, packs.field_skin.field_path.as_deref()),
            (TextureSlot::PlayLine, packs.field_skin.play_line_path.as_deref()),
            (TextureSlot::Simultaneous, packs.note_skin.simultaneous_path.as_deref()),
            (TextureSlot::NoteAtlas, packs.note_skin.atlas_path.as_deref()),
            (TextureSlot::DirectionalAtlas, packs.directional_flick.atlas_path.as_deref()),
            (TextureSlot::Particles, packs.game_ui.particles_path.as_deref()),
            (TextureSlot::JudgeAtlas, packs.game_ui.judge.atlas_path.as_deref()),
            (TextureSlot::Digits, packs.game_ui.digits_path.as_deref()),
            (TextureSlot::Combo, packs.game_ui.combo_path.as_deref()),
            (TextureSlot::ScoreBar, packs.game_ui.score_bar_path.as_deref()),
            (TextureSlot::ScoreFill, packs.game_ui.score_fill_path.as_deref()),
            (TextureSlot::StarFlow, packs.game_ui.star_flow_path.as_deref()),
            (TextureSlot::LifeBar, packs.game_ui.life_bar_path.as_deref()),
            (TextureSlot::Pause, packs.game_ui.pause_path.as_deref()),
            (TextureSlot::AutoLive, packs.game_ui.auto_live_path.as_deref()),
        ];

        let mut active_paths = Vec::with_capacity(16);
        for (slot, maybe_path) in mappings {
            let idx = slot as usize;
            let clean = maybe_path.filter(|p| !p.is_empty()).map(str::to_owned);
            if let Some(ref path) = clean {
                active_paths.push(path.clone());
                if !self.texture_cache.contains_key(path)
                    && let Ok(decoded) = load_rgba_image(Path::new(path))
                {
                    let cached = upload_rgba_texture(
                        &self.device,
                        &self.queue,
                        &self.tex_bgl,
                        &self.sampler,
                        decoded.width,
                        decoded.height,
                        &decoded.rgba,
                        path,
                    );
                    self.texture_cache.insert(path.clone(), cached);
                }
                if let Some(tex) = self.texture_cache.get(path) {
                    self.tex_dims.dims[idx] = (tex.width, tex.height);
                    self.tex_dims.loaded[idx] = true;
                    self.slot_paths[idx] = Some(path.clone());
                } else {
                    self.tex_dims.loaded[idx] = false;
                    self.slot_paths[idx] = None;
                }
            } else {
                self.tex_dims.loaded[idx] = false;
                self.slot_paths[idx] = None;
            }
        }

        // Evict stale skin textures that are no longer referenced by the active pack selection.
        self.texture_cache.retain(|k, _| active_paths.iter().any(|p| p == k));

        let lut_key = (packs.note_skin.band_path.clone(), packs.note_skin.band_sp_path.clone());
        if self.band_lut_key != lut_key {
            let lut = BandLutTextureData::load_from_paths(
                lut_key.0.as_deref(),
                lut_key.1.as_deref(),
            );
            self.upload_band_lut(&lut);
            self.band_lut_key = lut_key;
        }
    }

    fn upload_band_lut(&mut self, lut: &BandLutTextureData) {
        self.band_colors = (lut.normal_rgb, lut.sp_rgb);
        self.queue.write_texture(
            TexelCopyTextureInfo {
                texture: &self.band_lut_tex,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(&lut.texels),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((BAND_CROSS_LUT_SIZE * std::mem::size_of::<f32>()) as u32),
                rows_per_image: Some(BAND_LUT_ROWS as u32),
            },
            Extent3d {
                width: BAND_CROSS_LUT_SIZE as u32,
                height: BAND_LUT_ROWS as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    fn ensure_vertex_buffer_capacity(
        device: &Device,
        buf: &mut Buffer,
        cap: &mut u64,
        needed: u64,
        label: &'static str,
    ) {
        if needed <= *cap {
            return;
        }
        let next_cap = needed.next_power_of_two().max(*cap * 2);
        *buf = device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size: next_cap,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *cap = next_cap;
    }

    fn bind_group_for_slot(&self, slot: TextureSlot) -> &BindGroup {
        if slot == TextureSlot::Procedural {
            return &self.procedural_tex.bind_group;
        }
        if let Some(ref path) = self.slot_paths[slot as usize]
            && let Some(tex) = self.texture_cache.get(path)
        {
            return &tex.bind_group;
        }
        &self.procedural_tex.bind_group
    }

    /// Uploads pre-built vertices and executes the single non-sRGB RenderPass (~12-18 Draw Calls).
    pub fn render_to_view(
        &mut self,
        view: &TextureView,
        width: u32,
        height: u32,
        config: RenderConfig,
        band_vertices: &[BandVertex],
        scene: &SceneFrame,
    ) {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;

        let screen_u = ScreenUniforms { size: [w, h], _pad: [0.0, 0.0] };
        self.queue.write_buffer(&self.screen_ub, 0, bytemuck::bytes_of(&screen_u));

        let band_u = BandUniforms {
            size: [w, h],
            opacity: config.slide_opacity,
            _pad0: 0.0,
            color_normal: [self.band_colors.0[0], self.band_colors.0[1], self.band_colors.0[2], 1.0],
            color_sp: [self.band_colors.1[0], self.band_colors.1[1], self.band_colors.1[2], 1.0],
        };
        self.queue.write_buffer(&self.band_ub, 0, bytemuck::bytes_of(&band_u));

        let band_bytes: &[u8] = bytemuck::cast_slice(band_vertices);
        if !band_bytes.is_empty() {
            Self::ensure_vertex_buffer_capacity(
                &self.device,
                &mut self.band_vb,
                &mut self.band_vb_cap,
                band_bytes.len() as u64,
                "aao-band-vb",
            );
            self.queue.write_buffer(&self.band_vb, 0, band_bytes);
        }

        let pre_bytes: &[u8] = bytemuck::cast_slice(&scene.pre_band.vertices);
        let post_bytes: &[u8] = bytemuck::cast_slice(&scene.post_band.vertices);
        let total_sprite_bytes = (pre_bytes.len() + post_bytes.len()) as u64;
        if total_sprite_bytes > 0 {
            Self::ensure_vertex_buffer_capacity(
                &self.device,
                &mut self.sprite_vb,
                &mut self.sprite_vb_cap,
                total_sprite_bytes,
                "aao-sprite-vb",
            );
            if !pre_bytes.is_empty() {
                self.queue.write_buffer(&self.sprite_vb, 0, pre_bytes);
            }
            if !post_bytes.is_empty() {
                self.queue.write_buffer(&self.sprite_vb, pre_bytes.len() as u64, post_bytes);
            }
        }

        let Some(pipes) = self.pipelines.as_ref() else {
            return;
        };

        let mut encoder = self.device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("aao-frame-encoder"),
        });

        {
            let mut rp = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("aao-main-pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color { r: 0.04, g: 0.06, b: 0.10, a: 1.0 }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // 1. Pre-band sprites (background, field, lane flashes, play line)
            if !scene.pre_band.batches.is_empty() {
                rp.set_vertex_buffer(0, self.sprite_vb.slice(..));
                rp.set_bind_group(0, &self.screen_bg, &[]);
                for batch in &scene.pre_band.batches {
                    let pipe = match batch.blend {
                        BlendKind::Alpha => &pipes.sprite_alpha,
                        BlendKind::Additive => &pipes.sprite_additive,
                    };
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(1, self.bind_group_for_slot(batch.slot), &[]);
                    rp.draw(batch.vertex_start..batch.vertex_start + batch.vertex_count, 0..1);
                }
            }

            // 2. WGSL integrated AA slide bands (single draw call for all normal + SP bands!)
            if !band_vertices.is_empty() {
                rp.set_pipeline(&pipes.band);
                rp.set_bind_group(0, &self.band_bg, &[]);
                rp.set_vertex_buffer(0, self.band_vb.slice(..));
                rp.draw(0..band_vertices.len() as u32, 0..1);
            }

            // 3. Post-band sprites (simultaneous lines, notes, hit effects, hold rings, HUD)
            if !scene.post_band.batches.is_empty() {
                let post_vtx_offset = scene.pre_band.vertices.len() as u32;
                rp.set_vertex_buffer(0, self.sprite_vb.slice(..));
                rp.set_bind_group(0, &self.screen_bg, &[]);
                for batch in &scene.post_band.batches {
                    let pipe = match batch.blend {
                        BlendKind::Alpha => &pipes.sprite_alpha,
                        BlendKind::Additive => &pipes.sprite_additive,
                    };
                    rp.set_pipeline(pipe);
                    rp.set_bind_group(1, self.bind_group_for_slot(batch.slot), &[]);
                    let start = post_vtx_offset + batch.vertex_start;
                    rp.draw(start..start + batch.vertex_count, 0..1);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
    }

    /// Creates a `wgpu::Surface` from an unsafe platform handle (`ANativeWindow` / `CAMetalLayer`).
    ///
    /// # Safety
    /// Caller must ensure the underlying native handle remains alive until the returned `Surface` is dropped.
    pub unsafe fn create_surface(&self, target: SurfaceTargetUnsafe) -> Result<Surface<'static>, String> {
        unsafe { self.instance.create_surface_unsafe(target) }
            .map_err(|e| format!("failed to create wgpu surface: {e}"))
    }
}

#[allow(clippy::too_many_arguments)]
fn upload_rgba_texture(
    device: &Device,
    queue: &Queue,
    tex_bgl: &BindGroupLayout,
    sampler: &Sampler,
    width: u32,
    height: u32,
    rgba: &[u8],
    label: &str,
) -> CachedTexture {
    let w = width.max(1);
    let h = height.max(1);
    let texture = device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        // Strictly Rgba8Unorm (non-sRGB) so blending matches BanG Dream / Canvas2D.
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        rgba,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    let view = texture.create_view(&TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout: tex_bgl,
        entries: &[
            BindGroupEntry { binding: 0, resource: BindingResource::TextureView(&view) },
            BindGroupEntry { binding: 1, resource: BindingResource::Sampler(sampler) },
        ],
    });
    CachedTexture { _texture: texture, bind_group, width: w, height: h }
}

/// Opportunistic offscreen `wgpu` smoke render returning `width * height * 4` RGBA8 pixels.
pub fn render_offscreen_rgba8(
    width: u32,
    height: u32,
    chart: Option<&CompiledPlayChart>,
    packs: &VisualPackBundle,
    config: RenderConfig,
    now_sec: f64,
) -> Result<Vec<u8>, String> {
    let mut ctx = GpuContext::new(None)?;
    ctx.ensure_pipelines(TextureFormat::Rgba8Unorm);
    ctx.apply_visual_packs(packs);

    let metrics = FieldMetrics::compute(width, height, config);
    let mut band_scratch = BandBuilderScratch::with_capacity();
    let mut band_verts = Vec::with_capacity(2048);
    if let Some(c) = chart {
        let now_v = c.time_scale_timeline.visual_distance_at(now_sec);
        build_slide_band_vertices(c, &metrics, config, now_sec, now_v, &mut band_scratch, &mut band_verts);
    }
    let touches = ActiveTouchTracker::new();
    let mut scene = SceneFrame::new();
    scene.build(
        chart,
        packs,
        &ctx.tex_dims,
        &metrics,
        config,
        SafeInsetsPx::default(),
        &touches,
        FrameTelemetry { fps: 120.0, now_sec, is_playing: true, ..Default::default() },
    );

    render_scene_offscreen_rgba8(&mut ctx, width, height, config, &band_verts, &scene)
}

/// Renders an already-built [`SceneFrame`] offscreen and reads it back as RGBA8 pixels.
///
/// Reuses the caller's [`GpuContext`] so a multi-resolution matrix pays adapter/device setup only
/// once; pipelines for `Rgba8Unorm` are compiled on demand. The context must already have the
/// frame's atlas textures applied (see [`GpuContext::apply_visual_packs`]).
///
/// Blocking readback: this is a capture path, never call it from the 120Hz frame loop.
pub fn render_scene_offscreen_rgba8(
    ctx: &mut GpuContext,
    width: u32,
    height: u32,
    config: RenderConfig,
    band_vertices: &[BandVertex],
    scene: &SceneFrame,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err(format!("offscreen render needs a non-zero size, got {width}x{height}"));
    }
    ctx.ensure_pipelines(TextureFormat::Rgba8Unorm);
    let target = ctx.device.create_texture(&TextureDescriptor {
        label: Some("aao-offscreen-target"),
        size: Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&TextureViewDescriptor::default());

    ctx.render_to_view(&view, width, height, config, band_vertices, scene);

    let unpadded_bpr = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let readback = ctx.device.create_buffer(&BufferDescriptor {
        label: Some("aao-offscreen-readback"),
        size: u64::from(padded_bpr) * u64::from(height),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut enc = ctx.device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("aao-offscreen-copy"),
    });
    enc.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(height),
            },
        },
        Extent3d { width, height, depth_or_array_layers: 1 },
    );
    ctx.queue.submit(std::iter::once(enc.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = ctx.device.poll(PollType::wait_indefinitely());
    rx.recv()
        .map_err(|_| "offscreen readback channel closed".to_string())?
        .map_err(|e| format!("offscreen map failed: {e:?}"))?;

    let mapped = slice.get_mapped_range().map_err(|e| format!("offscreen get_mapped_range failed: {e}"))?;
    let mut pixels = Vec::with_capacity((unpadded_bpr * height) as usize);
    for row in 0..height as usize {
        let start = row * (padded_bpr as usize);
        pixels.extend_from_slice(&mapped[start..start + (unpadded_bpr as usize)]);
    }
    drop(mapped);
    readback.unmap();
    Ok(pixels)
}
