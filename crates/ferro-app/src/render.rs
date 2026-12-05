//! Offscreen wgpu renderer for the viewport (D-48). Draws into its own colour
//! (4× MSAA, resolved) and depth targets; the app shows the result as an egui
//! image. Independent of egui, so it can be tested headless.

use eframe::wgpu;
use glam::Mat4;
use wgpu::util::DeviceExt;

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

/// A vertex of scene text: position (camera-relative mm), glyph atlas
/// coordinates (0..1) and colour.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TextVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// The glyph atlas scene text samples: size in texels and RGBA8 pixels
/// (premultiplied, coverage in alpha), with a version that changes when
/// they do.
pub struct GlyphAtlas<'a> {
    pub version: u64,
    pub size: [u32; 2],
    pub rgba: &'a [u8],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light_dir: [f32; 4],
    /// Camera position relative to the render origin.
    eye: [f32; 4],
    /// Section plane (normal, offset): fragments with n·p > offset are cut.
    clip: [f32; 4],
    /// x: 1 for flat white faces (Hidden line style); y: 1 with a crop.
    style: [f32; 4],
    /// Section box corners (w = 1 when on): fragments outside are cut.
    box_min: [f32; 4],
    box_max: [f32; 4],
    /// Crop region planes (normal, offset), used when `style[1]` is 1.
    crop: [[f32; 4]; 4],
}

/// Geometry for one frame. `scene_*` change rarely (keyed by `scene_version`);
/// `overlay_*` are rebuilt every frame (hover, previews, snap markers).
pub struct FrameData<'a> {
    pub view_proj: Mat4,
    /// Camera position relative to the render origin.
    pub eye: [f32; 3],
    pub scene_version: u64,
    pub scene_tris: &'a [Vertex],
    pub scene_lines: &'a [Vertex],
    /// First translucent vertex in `scene_tris`: those are drawn after the
    /// selection.
    pub scene_translucent_from: u32,
    /// The selected elements, tinted: drawn over the scene at the same
    /// positions (keyed by `selection_version`).
    pub selection_version: u64,
    pub selection_tris: &'a [Vertex],
    pub selection_lines: &'a [Vertex],
    pub overlay_tris: &'a [Vertex],
    /// Scene faces do not hide edges behind them.
    pub xray: bool,
    /// Section plane for scene geometry (normal, offset), relative coords.
    pub clip: Option<[f32; 4]>,
    /// Section box for scene geometry (min, max), relative coords.
    pub clip_box: Option<([f32; 3], [f32; 3])>,
    /// Crop region planes for scene geometry (normal, offset), relative
    /// coords: a fragment beyond any of them is cut.
    pub crop: Option<[[f32; 4]; 4]>,
    /// Hidden line style.
    pub hidden_line: bool,
    pub overlay_lines: &'a [Vertex],
    /// Scene text (ADR 0016 §8 wave 2): glyph quads painted on their plane,
    /// depth tested and cut like the model.
    pub text_tris: &'a [TextVertex],
    /// The atlas `text_tris` sample; `None` keeps the last one.
    pub glyphs: Option<GlyphAtlas<'a>>,
    pub clear: [f64; 3],
}

struct Targets {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    /// Kept alive alongside its view.
    _resolve: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    depth: wgpu::TextureView,
}

pub struct Renderer {
    mesh_pipeline: wgpu::RenderPipeline,
    /// Faces that do not hide what is behind them (X-ray style).
    xray_pipeline: wgpu::RenderPipeline,
    /// Overlay faces: like X-ray, pulled slightly towards the camera so
    /// they win against the model faces they lie on.
    overlay_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    text_pipeline: wgpu::RenderPipeline,
    glyph_layout: wgpu::BindGroupLayout,
    glyph_sampler: wgpu::Sampler,
    /// Atlas version, texture (kept alive) and its bind group.
    glyphs: Option<(u64, wgpu::Texture, wgpu::BindGroup)>,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Globals for overlays: never cut by the section plane.
    overlay_globals: wgpu::Buffer,
    overlay_bind_group: wgpu::BindGroup,
    scene_version: Option<u64>,
    scene_tris: Option<(wgpu::Buffer, u32)>,
    scene_lines: Option<(wgpu::Buffer, u32)>,
    selection_version: Option<u64>,
    selection_tris: Option<(wgpu::Buffer, u32)>,
    selection_lines: Option<(wgpu::Buffer, u32)>,
    targets: Option<Targets>,
    samples: u32,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ferro shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = |buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globals"),
                layout: &bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            })
        };
        let bind_group = bind(&globals);
        let overlay_globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let overlay_bind_group = bind(&overlay_globals);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ferro layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let samples = 4;
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
        let pipeline = |vs: &str,
                        fs: &str,
                        topology: wgpu::PrimitiveTopology,
                        label: &str,
                        bias: wgpu::DepthBiasState,
                        depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let glyph_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyphs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("text layout"),
            bind_group_layouts: &[Some(&bgl), Some(&glyph_layout)],
            immediate_size: 0,
        });
        let text_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4];
        let text_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene text"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_text"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TextVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &text_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_text"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let glyph_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glyphs"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Renderer {
            text_pipeline,
            glyph_layout,
            glyph_sampler,
            glyphs: None,
            mesh_pipeline: pipeline(
                "vs_mesh",
                "fs_mesh",
                wgpu::PrimitiveTopology::TriangleList,
                "mesh",
                Default::default(),
                true,
            ),
            xray_pipeline: pipeline(
                "vs_mesh",
                "fs_mesh",
                wgpu::PrimitiveTopology::TriangleList,
                "mesh xray",
                // Pulled toward the camera: a ghost over its unchanged
                // original is coplanar with it and would z-fight in blocks.
                wgpu::DepthBiasState {
                    constant: -4,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
                false,
            ),
            overlay_pipeline: pipeline(
                "vs_overlay",
                "fs_mesh",
                wgpu::PrimitiveTopology::TriangleList,
                "overlay faces",
                Default::default(),
                false,
            ),
            line_pipeline: pipeline(
                "vs_line",
                "fs_line",
                wgpu::PrimitiveTopology::LineList,
                "lines",
                Default::default(),
                true,
            ),
            globals,
            bind_group,
            overlay_globals,
            overlay_bind_group,
            scene_version: None,
            scene_tris: None,
            scene_lines: None,
            selection_version: None,
            selection_tris: None,
            selection_lines: None,
            targets: None,
            samples,
        }
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2]) -> bool {
        let size = [size[0].clamp(1, 8192), size[1].clamp(1, 8192)];
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return false;
        }
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let tex = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let msaa = tex(
            "msaa",
            COLOR_FORMAT,
            self.samples,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let resolve = tex(
            "viewport",
            COLOR_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = tex(
            "depth",
            DEPTH_FORMAT,
            self.samples,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        self.targets = Some(Targets {
            size,
            msaa: msaa.create_view(&Default::default()),
            resolve_view: resolve.create_view(&Default::default()),
            _resolve: resolve,
            depth: depth.create_view(&Default::default()),
        });
        true
    }

    /// Render a frame. Returns `true` if the output texture was (re)created,
    /// so the caller must re-register it with egui.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        f: &FrameData,
    ) -> bool {
        let recreated = self.ensure_targets(device, size);
        if self.scene_version != Some(f.scene_version) {
            self.scene_tris = upload(device, f.scene_tris, "scene tris");
            self.scene_lines = upload(device, f.scene_lines, "scene lines");
            self.scene_version = Some(f.scene_version);
        }
        if self.selection_version != Some(f.selection_version) {
            self.selection_tris = upload(device, f.selection_tris, "selection tris");
            self.selection_lines = upload(device, f.selection_lines, "selection lines");
            self.selection_version = Some(f.selection_version);
        }
        let overlay_tris = upload(device, f.overlay_tris, "overlay tris");
        let overlay_lines = upload(device, f.overlay_lines, "overlay lines");
        if let Some(a) = &f.glyphs {
            self.upload_glyphs(device, queue, a);
        }
        let text_tris = upload_text(device, f.text_tris);
        let g = Globals {
            view_proj: f.view_proj.to_cols_array_2d(),
            light_dir: [0.35, -0.55, 0.75, 0.0],
            eye: [f.eye[0], f.eye[1], f.eye[2], 1.0],
            // n = 0, offset 1: nothing is cut.
            clip: f.clip.unwrap_or([0.0, 0.0, 0.0, 1.0]),
            style: [
                if f.hidden_line { 1.0 } else { 0.0 },
                if f.crop.is_some() { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
            box_min: f
                .clip_box
                .map(|(a, _)| [a[0], a[1], a[2], 1.0])
                .unwrap_or([0.0; 4]),
            box_max: f
                .clip_box
                .map(|(_, b)| [b[0], b[1], b[2], 1.0])
                .unwrap_or([0.0; 4]),
            crop: f.crop.unwrap_or([[0.0; 4]; 4]),
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        let og = Globals {
            clip: [0.0, 0.0, 0.0, 1.0],
            style: [0.0; 4],
            box_min: [0.0; 4],
            box_max: [0.0; 4],
            ..g
        };
        queue.write_buffer(&self.overlay_globals, 0, bytemuck::bytes_of(&og));

        let t = self.targets.as_ref().expect("ensured");
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viewport"),
        });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f.clear[0],
                            g: f.clear[1],
                            b: f.clear[2],
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(if f.xray {
                &self.xray_pipeline
            } else {
                &self.mesh_pipeline
            });
            let split = |n: u32| f.scene_translucent_from.min(n);
            if let Some((buf, n)) = &self.scene_tris {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..split(*n), 0..1);
            }
            pass.set_pipeline(&self.line_pipeline);
            if let Some((buf, n)) = &self.scene_lines {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            if let (Some((buf, n)), Some((_, _, glyphs))) = (&text_tris, &self.glyphs) {
                pass.set_pipeline(&self.text_pipeline);
                pass.set_bind_group(1, glyphs, &[]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            // The selection repeats its elements' vertices exactly, so the
            // depth test (less-or-equal) lets it win over them and nothing
            // else; opaque even in X-ray.
            pass.set_pipeline(&self.mesh_pipeline);
            if let Some((buf, n)) = &self.selection_tris {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            pass.set_pipeline(&self.line_pipeline);
            if let Some((buf, n)) = &self.selection_lines {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            pass.set_pipeline(if f.xray {
                &self.xray_pipeline
            } else {
                &self.mesh_pipeline
            });
            if let Some((buf, n)) = &self.scene_tris {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(split(*n)..*n, 0..1);
            }
            pass.set_bind_group(0, &self.overlay_bind_group, &[]);
            // Overlay faces are translucent highlights: depth-tested, but
            // they never hide the overlay lines drawn after them.
            pass.set_pipeline(&self.overlay_pipeline);
            if let Some((buf, n)) = &overlay_tris {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            pass.set_pipeline(&self.line_pipeline);
            if let Some((buf, n)) = &overlay_lines {
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        queue.submit(Some(enc.finish()));
        recreated
    }

    pub fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.resolve_view)
    }

    /// Replace the glyph atlas texture when its version changed.
    fn upload_glyphs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, a: &GlyphAtlas) {
        if self.glyphs.as_ref().is_some_and(|g| g.0 == a.version) {
            return;
        }
        let [w, h] = a.size;
        if w == 0 || h == 0 || a.rgba.len() != (w as usize) * (h as usize) * 4 {
            return;
        }
        let tex = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("glyph atlas"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            a.rgba,
        );
        let view = tex.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyphs"),
            layout: &self.glyph_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.glyph_sampler),
                },
            ],
        });
        self.glyphs = Some((a.version, tex, bind));
    }
}

fn upload_text(device: &wgpu::Device, v: &[TextVertex]) -> Option<(wgpu::Buffer, u32)> {
    if v.is_empty() {
        return None;
    }
    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("scene text"),
        contents: bytemuck::cast_slice(v),
        usage: wgpu::BufferUsages::VERTEX,
    });
    Some((buf, v.len() as u32))
}

fn upload(device: &wgpu::Device, v: &[Vertex], label: &str) -> Option<(wgpu::Buffer, u32)> {
    if v.is_empty() {
        return None;
    }
    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(v),
        usage: wgpu::BufferUsages::VERTEX,
    });
    Some((buf, v.len() as u32))
}
