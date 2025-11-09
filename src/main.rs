use mouse_position::mouse_position::Mouse;
use std::{
    collections::HashMap,
    num::NonZeroU64,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use strum::IntoEnumIterator;
use wgpu::util::DeviceExt;

struct CompositeResources {
    composite_pipeline: wgpu::ComputePipeline,
    composite_bind_group_layout: wgpu::BindGroupLayout,
    preview_pipeline: wgpu::ComputePipeline,
    preview_bind_group_layout: wgpu::BindGroupLayout,
}

struct TextureCompositor {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
}

struct TextureData {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl TextureData {
    fn empty() -> Self {
        Self {
            pixels: vec![0u8; 4], // 1x1 black pixel
            width: 1,
            height: 1,
        }
    }
}

impl TextureCompositor {
    fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        Self { device, queue }
    }

    // Process a single channel for preview display
    fn process_preview_texture(
        &self,
        resources: &CompositeResources,
        input_data: &TextureData,
        channel_index: u32,
        invert: bool,
        flip_h: bool,
        flip_v: bool,
    ) -> Vec<u8> {
        let texture_size = wgpu::Extent3d {
            width: input_data.width,
            height: input_data.height,
            depth_or_array_layers: 1,
        };

        // Create input texture
        let input_texture = self.create_texture_with_data(
            &input_data.pixels,
            input_data.width,
            input_data.height,
            "Input",
        );

        // Create output texture
        let output_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Preview Output"),
            size: texture_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        // Create config buffer
        let config_data = [channel_index, invert as u32, flip_h as u32, flip_v as u32];

        let config_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Preview Config Buffer"),
                contents: bytemuck::cast_slice(&config_data),
                usage: wgpu::BufferUsages::UNIFORM,
            });

        // Create bind group
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Preview Bind Group"),
            layout: &resources.preview_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &input_texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &output_texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: config_buffer.as_entire_binding(),
                },
            ],
        });

        // Execute compute shader
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Preview Encoder"),
            });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Preview Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&resources.preview_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups(
                (input_data.width + 7) / 8,
                (input_data.height + 7) / 8,
                1,
            );
        }

        // Copy output to buffer and read back
        self.read_texture_to_buffer(
            encoder,
            &output_texture,
            input_data.width,
            input_data.height,
        )
    }

    fn composite_textures(
        &self,
        resources: &CompositeResources,
        r_data: &TextureData,
        g_data: &TextureData,
        b_data: &TextureData,
        a_data: &TextureData,
        width: u32,
        height: u32,
        r_config: &ChannelConfig,
        g_config: &ChannelConfig,
        b_config: &ChannelConfig,
        a_config: &ChannelConfig,
    ) -> Vec<u8> {
        let texture_size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        // Create input textures (they may be different sizes)
        let r_texture =
            self.create_texture_with_data(&r_data.pixels, r_data.width, r_data.height, "R");
        let g_texture =
            self.create_texture_with_data(&g_data.pixels, g_data.width, g_data.height, "G");
        let b_texture =
            self.create_texture_with_data(&b_data.pixels, b_data.width, b_data.height, "B");
        let a_texture =
            self.create_texture_with_data(&a_data.pixels, a_data.width, a_data.height, "A");

        // Create output texture
        let output_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Output Texture"),
            size: texture_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        // Create uniform buffer with channel configs
        let config_data = [
            r_config.channel_index,
            r_config.invert as u32,
            r_config.flip_h as u32,
            r_config.flip_v as u32,
            g_config.channel_index,
            g_config.invert as u32,
            g_config.flip_h as u32,
            g_config.flip_v as u32,
            b_config.channel_index,
            b_config.invert as u32,
            b_config.flip_h as u32,
            b_config.flip_v as u32,
            a_config.channel_index,
            a_config.invert as u32,
            a_config.flip_h as u32,
            a_config.flip_v as u32,
        ];

        let config_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Config Buffer"),
                contents: bytemuck::cast_slice(&config_data),
                usage: wgpu::BufferUsages::UNIFORM,
            });

        // Create bind group
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Composite Bind Group"),
            layout: &resources.composite_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&r_texture.create_view(
                        &wgpu::wgt::TextureViewDescriptor {
                            label: Some("Texture View (R)"),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&g_texture.create_view(
                        &wgpu::wgt::TextureViewDescriptor {
                            label: Some("Texture View (G)"),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&b_texture.create_view(
                        &wgpu::wgt::TextureViewDescriptor {
                            label: Some("Texture View (B)"),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&a_texture.create_view(
                        &wgpu::wgt::TextureViewDescriptor {
                            label: Some("Texture View (A)"),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&output_texture.create_view(
                        &wgpu::wgt::TextureViewDescriptor {
                            label: Some("Texture View (Output)"),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: config_buffer.as_entire_binding(),
                },
            ],
        });

        // Execute compute shader
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Composite Encoder"),
            });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Composite Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&resources.composite_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups((width + 7) / 8, (height + 7) / 8, 1);
        }

        self.read_texture_to_buffer(encoder, &output_texture, width, height)
    }

    fn read_texture_to_buffer(
        &self,
        mut encoder: wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        let buffer_size = (width * height * 4) as u64;
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Output Buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));

        // Read back results
        let buffer_slice = output_buffer.slice(..);
        let (sender, receiver) = futures::channel::oneshot::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            sender.send(result).unwrap();
        });

        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        pollster::block_on(receiver).unwrap().unwrap();

        let data = buffer_slice.get_mapped_range();
        let result = data.to_vec();
        drop(data);
        output_buffer.unmap();

        result
    }

    fn create_texture_with_data(
        &self,
        data: &[u8],
        width: u32,
        height: u32,
        label: &str,
    ) -> wgpu::Texture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        self.queue.write_texture(
            texture.as_image_copy(),
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        texture
    }
}

struct ChannelConfig {
    channel_index: u32,
    invert: bool,
    flip_h: bool,
    flip_v: bool,
}

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([250.0, 250.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Channel Packer",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(ChannelPackerApp::new(cc)))
        }),
    )
}

/*---------*\
|  Channel  |
\*---------*/

#[derive(
    Debug,
    Clone,
    Copy,
    Eq,
    PartialEq,
    Hash,
    Default,
    serde::Deserialize,
    serde::Serialize,
    strum::EnumIter,
)]
enum Channel {
    #[default]
    R,
    G,
    B,
    A,
}

impl Channel {
    fn as_str(&self) -> &str {
        match self {
            Channel::R => "r",
            Channel::G => "g",
            Channel::B => "b",
            Channel::A => "a",
        }
    }

    fn get_index(&self) -> usize {
        match self {
            Channel::R => 0,
            Channel::G => 1,
            Channel::B => 2,
            Channel::A => 3,
        }
    }
}

/*--------------*\
|  InputTexture  |
\*--------------*/

#[derive(Hash, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct InputTexture {
    #[serde(skip)]
    pub path: Option<PathBuf>,
    #[serde(skip)]
    pub handle: Option<egui::TextureHandle>,

    #[serde(skip)]
    pub mouse_contained_last_frame: bool,

    pub use_channel: Channel,
    pub label: String,

    pub invert: bool,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for InputTexture {
    fn default() -> Self {
        Self {
            path: None,
            handle: None,
            mouse_contained_last_frame: false,
            use_channel: Channel::R,
            label: String::new(),
            invert: false,
            flip_h: false,
            flip_v: false,
        }
    }
}

impl Clone for InputTexture {
    fn clone(&self) -> Self {
        Self {
            path: None,
            handle: None,
            mouse_contained_last_frame: false,
            use_channel: self.use_channel,
            label: self.label.clone(),
            invert: self.invert,
            flip_h: self.flip_h,
            flip_v: self.flip_v,
        }
    }
}

/*-----------*\
|  AppPreset  |
\*-----------*/

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct AppPreset {
    input_textures: HashMap<Channel, InputTexture>,
}

impl Default for AppPreset {
    fn default() -> Self {
        Self {
            input_textures: HashMap::from([
                (Channel::R, InputTexture::default()),
                (Channel::G, InputTexture::default()),
                (Channel::B, InputTexture::default()),
                (Channel::A, InputTexture::default()),
            ]),
        }
    }
}

/*-----*\
|  App  |
\*-----*/

struct ChannelPackerApp {
    dropped_files: Vec<egui::DroppedFile>,
    hovering_files: Vec<egui::HoveredFile>,

    pending_file_load: Option<(Channel, Arc<Mutex<Option<PathBuf>>>)>,
    executor: async_executor::LocalExecutor<'static>,

    newly_dropped_files: bool,

    output_texture_handle: Option<egui::TextureHandle>,

    current_preset: AppPreset,
    presets: HashMap<String, AppPreset>,

    saving_preset: bool,
    saving_preset_name: String,

    compositor: Option<TextureCompositor>,
}

impl Default for ChannelPackerApp {
    fn default() -> Self {
        Self {
            dropped_files: Vec::new(),
            hovering_files: Vec::new(),
            pending_file_load: None,
            executor: async_executor::LocalExecutor::new(),
            newly_dropped_files: false,
            output_texture_handle: None,
            current_preset: AppPreset::default(),
            presets: HashMap::new(),
            saving_preset: false,
            saving_preset_name: String::new(),
            compositor: None,
        }
    }
}

impl eframe::App for ChannelPackerApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        while self.executor.try_tick() {}

        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            egui::MenuBar::new()
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        ui.menu_button("Load Preset", |ui| {
                            for (name, _preset) in self.presets.clone().iter() {
                                ui.horizontal(|ui| {
                                    if ui.button(name).clicked() {
                                        self.load_preset(ctx, name.as_str(), frame);
                                        ui.close();
                                    }

                                    let delete_icon = egui::include_image!("../assets/delete.png");
                                    let response = ui
                                        .add_sized([20.0, 20.0], egui::Button::image(delete_icon));
                                    if response.double_clicked() {
                                        ui.close();
                                        self.remove_preset(name);
                                    }
                                });
                            }
                        });

                        if ui.button("Save Preset").clicked() {
                            self.saving_preset = true;
                            ui.close();
                        }

                        ui.separator();
                        if ui.button("Quit").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.collect_files(ctx);

            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    self.draw_channel_texture_input(
                        ui,
                        Channel::R,
                        egui::Color32::from_rgb(255, 0, 0),
                        frame,
                    );
                    self.draw_channel_texture_input(
                        ui,
                        Channel::G,
                        egui::Color32::from_rgb(0, 255, 0),
                        frame,
                    );
                });
                ui.horizontal(|ui| {
                    self.draw_channel_texture_input(
                        ui,
                        Channel::B,
                        egui::Color32::from_rgb(0, 0, 255),
                        frame,
                    );
                    self.draw_channel_texture_input(
                        ui,
                        Channel::A,
                        egui::Color32::from_rgb(255, 255, 255),
                        frame,
                    );
                });
            });
            self.draw_output_texture(ui);

            if self.saving_preset {
                let rect = ctx.content_rect();
                let response =
                    ui.allocate_rect(rect, egui::Sense::click().union(egui::Sense::hover()));

                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(192));

                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                    |_ui| {
                        Self::dialog_window(ctx, "Save Preset")
                            .max_width(200.0)
                            .show(ctx, |ui| {
                                ui.label("Name");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = (2.0, 0.0).into();
                                    ui.text_edit_singleline(&mut self.saving_preset_name);
                                    let response = ui.add_sized(
                                        [20.0, 20.0],
                                        egui::Button::image(egui::include_image!(
                                            "../assets/more.png"
                                        )),
                                    );
                                    egui::Popup::menu(&response).show(|ui| {
                                        for (name, _preset) in self.presets.iter() {
                                            if ui.button(name).clicked() {
                                                self.saving_preset_name = name.clone();
                                            }
                                        }
                                    });
                                });
                                ui.add_space(10.0);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Min),
                                    |ui| {
                                        if ui.button("Save").clicked()
                                            && !self.saving_preset_name.is_empty()
                                        {
                                            self.save_preset(
                                                self.saving_preset_name.clone().as_str(),
                                            );
                                            self.saving_preset = false;
                                        }

                                        if ui.button("Cancel").clicked() {
                                            self.saving_preset = false;
                                        }
                                    },
                                );
                            });
                    },
                );

                if response.clicked() {
                    self.saving_preset = false;
                }
            }
        });

        if let Some((channel, result)) = self.pending_file_load.take() {
            if let Ok(mut guard) = result.try_lock() {
                if let Some(path) = guard.take() {
                    self.load_texture_into_channel(ctx, path, channel, frame);
                } else {
                    self.pending_file_load = Some((channel, result.clone()));
                }
            } else {
                self.pending_file_load = Some((channel, result));
            }
        }

        if !self.hovering_files.is_empty() {
            ctx.request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(
            storage,
            format!("{}_presets", eframe::APP_KEY).as_str(),
            &self.presets,
        );
    }
}

impl ChannelPackerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::default();

        // Initialize GPU compositor
        if let Some(wgpu_state) = &cc.wgpu_render_state {
            let device = wgpu_state.device.clone();
            let queue = wgpu_state.queue.clone();

            // Create shader modules
            let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Composite Shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../assets/composite.wgsl").into()),
            });

            let preview_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Preview Shader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../assets/preview.wgsl").into()),
            });

            // Create bind group layout for composite
            let composite_bind_group_layout =
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Composite Bind Group Layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::StorageTexture {
                                access: wgpu::StorageTextureAccess::WriteOnly,
                                format: wgpu::TextureFormat::Rgba8Unorm,
                                view_dimension: wgpu::TextureViewDimension::D2,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 5,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: NonZeroU64::new(64),
                            },
                            count: None,
                        },
                    ],
                });

            // Create bind group layout for preview
            let preview_bind_group_layout =
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Preview Bind Group Layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::StorageTexture {
                                access: wgpu::StorageTextureAccess::WriteOnly,
                                format: wgpu::TextureFormat::Rgba8Unorm,
                                view_dimension: wgpu::TextureViewDimension::D2,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: NonZeroU64::new(16),
                            },
                            count: None,
                        },
                    ],
                });

            let composite_pipeline_layout =
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("Composite Pipeline Layout"),
                    bind_group_layouts: &[&composite_bind_group_layout],
                    push_constant_ranges: &[],
                });

            let preview_pipeline_layout =
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("Preview Pipeline Layout"),
                    bind_group_layouts: &[&preview_bind_group_layout],
                    push_constant_ranges: &[],
                });

            let composite_pipeline =
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Composite Pipeline"),
                    layout: Some(&composite_pipeline_layout),
                    module: &composite_shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

            let preview_pipeline =
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("Preview Pipeline"),
                    layout: Some(&preview_pipeline_layout),
                    module: &preview_shader,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

            // Store resources
            wgpu_state
                .renderer
                .write()
                .callback_resources
                .insert(CompositeResources {
                    composite_pipeline,
                    composite_bind_group_layout,
                    preview_pipeline,
                    preview_bind_group_layout,
                });

            app.compositor = Some(TextureCompositor::new(Arc::new(device), Arc::new(queue)));
        }

        // Load presets
        app.presets = match cc.storage {
            Some(storage) => {
                eframe::get_value(storage, format!("{}_presets", eframe::APP_KEY).as_str())
                    .unwrap_or_default()
            }
            _ => Default::default(),
        };

        app
    }

    fn save_preset(&mut self, name: &str) {
        self.presets
            .insert(name.to_string(), self.current_preset.clone());
    }

    fn load_preset(&mut self, ctx: &egui::Context, name: &str, frame: &eframe::Frame) {
        let mut channels_to_update: Vec<Channel> = vec![];
        if let Some(preset) = self.presets.get(name) {
            for (channel, tex) in self.current_preset.input_textures.iter_mut() {
                let loading_tex = preset.input_textures.get(&channel).unwrap();

                let should_update = tex.use_channel != loading_tex.use_channel
                    || tex.invert != loading_tex.invert
                    || tex.flip_h != loading_tex.flip_h
                    || tex.flip_v != loading_tex.flip_v;

                if should_update {
                    channels_to_update.push(*channel);
                }

                tex.label = loading_tex.label.clone();
                tex.use_channel = loading_tex.use_channel;
                tex.invert = loading_tex.invert;
                tex.flip_h = loading_tex.flip_h;
                tex.flip_v = loading_tex.flip_v;
            }
        }

        for channel in channels_to_update.iter() {
            self.update_input_texture(ctx, *channel, frame);
        }
    }

    fn remove_preset(&mut self, name: &str) {
        self.presets.remove(name);
    }

    fn unload_texture_from_channel(&mut self, channel: Channel) {
        let tex = self
            .current_preset
            .input_textures
            .get_mut(&channel)
            .unwrap();
        tex.handle = None;
        tex.path = None;
    }

    fn load_texture_into_channel(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        channel: Channel,
        frame: &eframe::Frame,
    ) {
        let tex = self
            .current_preset
            .input_textures
            .get_mut(&channel)
            .unwrap();
        tex.path = Some(path.clone());
        self.update_input_texture(ctx, channel, frame);
    }

    fn load_input_image_raw(path: &PathBuf) -> Option<TextureData> {
        let img = image::ImageReader::open(path).ok()?.decode().ok()?;
        let rgba = img.to_rgba8();
        let width = rgba.width();
        let height = rgba.height();
        Some(TextureData {
            pixels: rgba.into_raw(),
            width,
            height,
        })
    }

    fn update_input_texture(
        &mut self,
        ctx: &egui::Context,
        channel: Channel,
        frame: &eframe::Frame,
    ) {
        let compositor = match &self.compositor {
            Some(c) => c,
            None => return,
        };

        let tex = self
            .current_preset
            .input_textures
            .get_mut(&channel)
            .unwrap();

        if tex.path.is_none() {
            return;
        }

        // Load raw image data
        let texture_data = match Self::load_input_image_raw(tex.path.as_ref().unwrap()) {
            Some(data) => data,
            None => return,
        };

        // Get resources
        let wgpu_state = frame.wgpu_render_state().unwrap();
        let binding = wgpu_state.renderer.read();
        let resources = binding
            .callback_resources
            .get::<CompositeResources>()
            .unwrap();

        // Process on GPU
        let preview_pixels = compositor.process_preview_texture(
            &resources,
            &texture_data,
            tex.use_channel.get_index() as u32,
            tex.invert,
            tex.flip_h,
            tex.flip_v,
        );

        tex.handle = Some(ctx.load_texture(
            format!("channel_texture_{}", channel.as_str()),
            egui::ColorImage::from_rgba_unmultiplied(
                [texture_data.width as usize, texture_data.height as usize],
                &preview_pixels,
            ),
            egui::TextureOptions::default(),
        ));

        self.update_output_texture_gpu(ctx, frame);
    }

    fn update_output_texture_gpu(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let compositor = match &self.compositor {
            Some(c) => c,
            None => return,
        };

        let r_tex = self.current_preset.input_textures.get(&Channel::R).unwrap();
        let g_tex = self.current_preset.input_textures.get(&Channel::G).unwrap();
        let b_tex = self.current_preset.input_textures.get(&Channel::B).unwrap();
        let a_tex = self.current_preset.input_textures.get(&Channel::A).unwrap();

        // Load raw image data
        let r_data = r_tex
            .path
            .as_ref()
            .and_then(Self::load_input_image_raw)
            .unwrap_or_else(TextureData::empty);
        let g_data = g_tex
            .path
            .as_ref()
            .and_then(Self::load_input_image_raw)
            .unwrap_or_else(TextureData::empty);
        let b_data = b_tex
            .path
            .as_ref()
            .and_then(Self::load_input_image_raw)
            .unwrap_or_else(TextureData::empty);
        let a_data = a_tex
            .path
            .as_ref()
            .and_then(Self::load_input_image_raw)
            .unwrap_or_else(TextureData::empty);

        // Find maximum dimensions
        let width = r_data
            .width
            .max(g_data.width)
            .max(b_data.width)
            .max(a_data.width);
        let height = r_data
            .height
            .max(g_data.height)
            .max(b_data.height)
            .max(a_data.height);

        if width == 0 || height == 0 {
            return;
        }

        let r_config = ChannelConfig {
            channel_index: r_tex.use_channel.get_index() as u32,
            invert: r_tex.invert,
            flip_h: r_tex.flip_h,
            flip_v: r_tex.flip_v,
        };
        let g_config = ChannelConfig {
            channel_index: g_tex.use_channel.get_index() as u32,
            invert: g_tex.invert,
            flip_h: g_tex.flip_h,
            flip_v: g_tex.flip_v,
        };
        let b_config = ChannelConfig {
            channel_index: b_tex.use_channel.get_index() as u32,
            invert: b_tex.invert,
            flip_h: b_tex.flip_h,
            flip_v: b_tex.flip_v,
        };
        let a_config = ChannelConfig {
            channel_index: a_tex.use_channel.get_index() as u32,
            invert: a_tex.invert,
            flip_h: a_tex.flip_h,
            flip_v: a_tex.flip_v,
        };

        // Get resources
        let wgpu_state = frame.wgpu_render_state().unwrap();
        let binding = wgpu_state.renderer.read();
        let resources = binding
            .callback_resources
            .get::<CompositeResources>()
            .unwrap();

        let output_pixels = compositor.composite_textures(
            &resources, &r_data, &g_data, &b_data, &a_data, width, height, &r_config, &g_config,
            &b_config, &a_config,
        );

        self.output_texture_handle = Some(ctx.load_texture(
            "output_texture",
            egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                &output_pixels,
            ),
            egui::TextureOptions::default(),
        ));
    }

    fn draw_channel_texture_input(
        &mut self,
        ui: &mut egui::Ui,
        channel: Channel,
        color: egui::Color32,
        frame: &eframe::Frame,
    ) {
        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(2.0, color))
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                let size = egui::Vec2::new(200.0, 200.0);
                let (rect, response) =
                    ui.allocate_exact_size(size, egui::Sense::click().union(egui::Sense::hover()));

                egui::Image::new(egui::include_image!("../assets/transparent.png"))
                    .uv(egui::Rect::from_min_max(
                        egui::Pos2::ZERO,
                        egui::Pos2::new(10.0, 10.0),
                    ))
                    .texture_options(egui::TextureOptions::NEAREST_REPEAT)
                    .paint_at(ui, rect);

                let tex = &self.current_preset.input_textures.get(&channel).unwrap();
                if let Some(handle) = &tex.handle {
                    ui.painter().image(
                        handle.id(),
                        rect,
                        [(0.0, 0.0).into(), (1.0, 1.0).into()].into(),
                        egui::Color32::WHITE,
                    );
                }

                let combo_id = ui.make_persistent_id(("channel_select", channel));
                let combo_hovered_or_open = ui.rect_contains_pointer(rect)
                    || egui::Tooltip::was_tooltip_open_last_frame(ui.ctx(), combo_id);

                let mouse_contained_last_frame = tex.mouse_contained_last_frame;
                if mouse_contained_last_frame && self.newly_dropped_files {
                    let path = self.dropped_files.first().unwrap().path.clone().unwrap();
                    self.load_texture_into_channel(ui.ctx(), path, channel, frame);
                }

                if let Some(_file) = self.hovering_files.first() {
                    let mouse_position = match Mouse::get_mouse_position() {
                        Mouse::Position { x, y } => Some(egui::Pos2::new(x as f32, y as f32)),
                        _ => None,
                    };
                    let mut contained = false;
                    ui.input(|i| {
                        if i.viewport().inner_rect.is_none() {
                            return;
                        }
                        let inner = i.viewport().inner_rect.unwrap();

                        if let Some(mouse_pos) = mouse_position {
                            if rect.contains((mouse_pos - inner.left_top()).to_pos2()) {
                                contained = true;
                            }
                        }
                    });

                    if contained {
                        ui.painter()
                            .rect_filled(rect, 0.0, egui::Color32::from_white_alpha(50));
                    }

                    let tex = &mut self
                        .current_preset
                        .input_textures
                        .get_mut(&channel)
                        .unwrap();
                    tex.mouse_contained_last_frame = contained;
                }

                if combo_hovered_or_open {
                    ui.painter()
                        .rect_filled(rect, 0.0, egui::Color32::from_white_alpha(50));

                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink(6.0))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        |ui| {
                            let tex = &mut self
                                .current_preset
                                .input_textures
                                .get_mut(&channel)
                                .unwrap();
                            ui.text_edit_singleline(&mut tex.label);
                            let mut any_changed: bool = false;

                            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                                for ch in Channel::iter() {
                                    if ui
                                        .radio_value(
                                            &mut tex.use_channel,
                                            ch,
                                            ch.as_str().to_uppercase(),
                                        )
                                        .changed()
                                    {
                                        any_changed = true;
                                    }
                                }
                            });

                            any_changed |= ui
                                .checkbox(&mut tex.invert, "Invert")
                                .on_hover_text("Inverts the value of the channel")
                                .changed();

                            any_changed |= ui
                                .checkbox(&mut tex.flip_h, "Flip H")
                                .on_hover_text("Flips texture horizontally")
                                .changed();

                            any_changed |= ui
                                .checkbox(&mut tex.flip_v, "Flip V")
                                .on_hover_text("Flips texture vertically")
                                .changed();

                            if any_changed {
                                self.update_input_texture(ui.ctx(), channel, frame);
                            }
                        },
                    );

                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink(6.0))
                            .layout(egui::Layout::left_to_right(egui::Align::BOTTOM)),
                        |ui| {
                            if ui.button("Remove").clicked() {
                                self.unload_texture_from_channel(channel);
                            }
                        },
                    );
                } else {
                    let tex = self.current_preset.input_textures.get(&channel).unwrap();
                    ui.painter().text(
                        rect.shrink(6.0).left_top(),
                        egui::Align2::LEFT_TOP,
                        tex.label.as_str(),
                        egui::TextStyle::Small.resolve(&ui.style()),
                        color,
                    );
                }

                if response.clicked() {
                    let channel_clone = channel;
                    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let result_clone = result.clone();

                    self.pending_file_load = Some((channel_clone, result.clone()));

                    let ctx = ui.ctx().clone();
                    let task = async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .add_filter("png", &["png"])
                            .pick_file()
                            .await
                        {
                            *result_clone.lock().unwrap() = Some(file.path().to_path_buf());
                            ctx.request_repaint();
                        }
                    };

                    self.executor.spawn(task).detach();
                }
            });
    }

    fn draw_output_texture(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(
                2.0,
                egui::Color32::from_rgb(255, 255, 255),
            ))
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                let size = egui::Vec2::new(400.0, 400.0);
                let (rect, _response) =
                    ui.allocate_exact_size(size, egui::Sense::click().union(egui::Sense::hover()));

                egui::Image::new(egui::include_image!("../assets/transparent.png"))
                    .uv(egui::Rect::from_min_max(
                        egui::Pos2::ZERO,
                        egui::Pos2::new(10.0, 10.0),
                    ))
                    .texture_options(egui::TextureOptions::NEAREST_REPEAT)
                    .paint_at(ui, rect);

                if let Some(handle) = &self.output_texture_handle {
                    ui.painter().image(
                        handle.id(),
                        rect,
                        [(0.0, 0.0).into(), (1.0, 1.0).into()].into(),
                        egui::Color32::WHITE,
                    );
                }
            });
    }

    fn collect_files(&mut self, ctx: &egui::Context) {
        self.newly_dropped_files = false;

        let dropped_png_files: Vec<egui::DroppedFile> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| {
                    match f
                        .path
                        .as_ref()
                        .and_then(|p| p.extension())
                        .and_then(|e| e.to_str())
                    {
                        Some("png") => Some(f.clone()),
                        _ => None,
                    }
                })
                .collect()
        });

        if !dropped_png_files.is_empty() {
            self.dropped_files = dropped_png_files;
            self.newly_dropped_files = true;
        }

        ctx.input(|i| {
            self.hovering_files = i
                .raw
                .hovered_files
                .iter()
                .filter_map(|f| {
                    match f
                        .path
                        .as_ref()
                        .and_then(|p| p.extension())
                        .and_then(|e| e.to_str())
                    {
                        Some("png") => Some(f.clone()),
                        _ => None,
                    }
                })
                .collect();
        });
    }

    pub fn dialog_window<'open>(
        ctx: &egui::Context,
        title: impl Into<egui::WidgetText>,
    ) -> egui::Window<'open> {
        let frame = egui::Frame::window(&ctx.style());

        egui::Window::new(title.into())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .fade_in(true)
            .fade_out(true)
            .interactable(true)
    }
}
