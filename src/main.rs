use image::GenericImageView;
use mouse_position::mouse_position::Mouse;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use strum::IntoEnumIterator;

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([250.0, 250.0])
            .with_drag_and_drop(true),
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

#[derive(Default)]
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
}

impl eframe::App for ChannelPackerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
                                        self.load_preset(ctx, name.as_str());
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
                    );
                    self.draw_channel_texture_input(
                        ui,
                        Channel::G,
                        egui::Color32::from_rgb(0, 255, 0),
                    );
                });
                ui.horizontal(|ui| {
                    self.draw_channel_texture_input(
                        ui,
                        Channel::B,
                        egui::Color32::from_rgb(0, 0, 255),
                    );
                    self.draw_channel_texture_input(
                        ui,
                        Channel::A,
                        egui::Color32::from_rgb(255, 255, 255),
                    );
                });
            });
            self.draw_output_texture(ui);

            //> Saving preset layer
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

        // Check for completed file loads at the very end
        if let Some((channel, result)) = self.pending_file_load.take() {
            if let Ok(mut guard) = result.try_lock() {
                if let Some(path) = guard.take() {
                    self.load_texture_into_channel(ctx, path, channel);
                } else {
                    // Put it back if not ready yet
                    self.pending_file_load = Some((channel, result.clone()));
                }
            } else {
                // Put it back if locked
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

        // Load presets
        app.presets = match cc.storage {
            Some(storage) => {
                eframe::get_value(storage, format!("{}_presets", eframe::APP_KEY).as_str())
                    .unwrap_or_default()
            }
            _ => Default::default(),
        };

        return app;
    }

    fn save_preset(&mut self, name: &str) {
        self.presets
            .insert(name.to_string(), self.current_preset.clone());
    }

    fn load_preset(&mut self, ctx: &egui::Context, name: &str) {
        let mut channels_to_update: Vec<Channel> = vec![];
        if let Some(preset) = self.presets.get(name) {
            for (channel, tex) in self.current_preset.input_textures.iter_mut() {
                let loading_tex = preset.input_textures.get(&channel.clone()).unwrap();

                let should_update = tex.use_channel != loading_tex.use_channel
                    || tex.invert != loading_tex.invert
                    || tex.flip_h != loading_tex.flip_h
                    || tex.flip_v != loading_tex.flip_v;

                if should_update {
                    channels_to_update.push(channel.clone());
                }

                tex.label = loading_tex.label.clone();
                tex.use_channel = loading_tex.use_channel;
                tex.invert = loading_tex.invert;
                tex.flip_h = loading_tex.flip_h;
                tex.flip_v = loading_tex.flip_v;
            }
        }

        for channel in channels_to_update.iter() {
            self.update_input_texture(ctx, *channel);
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

    fn load_texture_into_channel(&mut self, ctx: &egui::Context, path: PathBuf, channel: Channel) {
        let tex = self
            .current_preset
            .input_textures
            .get_mut(&channel)
            .unwrap();
        tex.path = Some(path.clone());
        self.update_input_texture(ctx, channel);
    }

    fn load_input_texture(tex: &InputTexture) -> Option<image::DynamicImage> {
        Some(
            image::ImageReader::open(tex.path.clone()?)
                .ok()?
                .decode()
                .ok()?,
        )
    }

    fn update_input_texture(&mut self, ctx: &egui::Context, channel: Channel) {
        let tex = self
            .current_preset
            .input_textures
            .get_mut(&channel)
            .unwrap();
        if tex.path.is_none() {
            return;
        }

        // let mut img = image::ImageReader::open(tex.path.clone().unwrap())
        //     .unwrap()
        //     .decode()
        //     .unwrap();
        let mut img = Self::load_input_texture(tex).unwrap();

        if tex.flip_h {
            img.apply_orientation(image::metadata::Orientation::FlipHorizontal)
        }

        if tex.flip_v {
            img.apply_orientation(image::metadata::Orientation::FlipVertical);
        }

        let rgba = img.to_rgba8();
        let mut pixels = rgba.as_raw().clone();

        for pixel in pixels.chunks_exact_mut(4) {
            match tex.use_channel {
                Channel::R => {
                    let r = if tex.invert { 255 - pixel[0] } else { pixel[0] };
                    pixel[0] = r;
                    pixel[1] = 0;
                    pixel[2] = 0;
                    pixel[3] = 255;
                }
                Channel::G => {
                    let g = if tex.invert { 255 - pixel[1] } else { pixel[1] };
                    pixel[0] = 0;
                    pixel[1] = g;
                    pixel[2] = 0;
                    pixel[3] = 255;
                }
                Channel::B => {
                    let b = if tex.invert { 255 - pixel[2] } else { pixel[2] };
                    pixel[0] = 0;
                    pixel[1] = 0;
                    pixel[2] = b;
                    pixel[3] = 255;
                }
                Channel::A => {
                    let a = if tex.invert { 255 - pixel[3] } else { pixel[3] };
                    pixel[0] = a;
                    pixel[1] = a;
                    pixel[2] = a;
                    pixel[3] = 255;
                }
            }
        }

        tex.handle = Some(ctx.load_texture(
            format!("channel_texture_{}", channel.as_str()),
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                &pixels, // correct owned bytes
            ),
            egui::TextureOptions::default(),
        ));

        self.update_output_texture(ctx);
    }

    fn update_output_texture(&mut self, ctx: &egui::Context) {
        let r_tex = self.current_preset.input_textures.get(&Channel::R).unwrap();
        let g_tex = self.current_preset.input_textures.get(&Channel::G).unwrap();
        let b_tex = self.current_preset.input_textures.get(&Channel::B).unwrap();
        let a_tex = self.current_preset.input_textures.get(&Channel::A).unwrap();

        let r_img = Self::load_input_texture(&r_tex);
        let g_img = Self::load_input_texture(&g_tex);
        let b_img = Self::load_input_texture(&b_tex);
        let a_img = Self::load_input_texture(&a_tex);

        let mut width = 0;
        let mut height = 0;

        for img in [&r_img, &g_img, &b_img, &a_img]
            .into_iter()
            .filter(|i| i.is_some())
            .flatten()
        {
            width = width.max(img.width());
            height = height.max(img.height());
        }

        #[inline]
        fn ensure_size(
            img: Option<image::DynamicImage>,
            w: u32,
            h: u32,
            flip_h: bool,
            flip_v: bool,
        ) -> Option<image::DynamicImage> {
            img.map(|mut i| {
                if flip_h {
                    i.apply_orientation(image::metadata::Orientation::FlipHorizontal);
                }
                if flip_v {
                    i.apply_orientation(image::metadata::Orientation::FlipVertical);
                }
                i.resize_exact(w, h, image::imageops::FilterType::Nearest)
            })
        }

        let r = ensure_size(r_img, width, height, r_tex.flip_h, r_tex.flip_v);
        let g = ensure_size(g_img, width, height, g_tex.flip_h, g_tex.flip_v);
        let b = ensure_size(b_img, width, height, b_tex.flip_h, b_tex.flip_v);
        let a = ensure_size(a_img, width, height, a_tex.flip_h, a_tex.flip_v);

        let mut pixels = Vec::with_capacity((width * height * 4) as usize);

        #[inline]
        fn get_pixel(x: u32, y: u32, img: &Option<image::DynamicImage>, tex: &InputTexture) -> u8 {
            if let Some(i) = img {
                let mut value = i.get_pixel(x, y)[tex.use_channel.get_index()];
                if tex.invert {
                    value = 255 - value;
                }
                return value;
            } else {
                return if tex.invert { 255 } else { 0 };
            }
        }

        for y in 0..height {
            for x in 0..width {
                pixels.push(get_pixel(x, y, &r, &r_tex));
                pixels.push(get_pixel(x, y, &g, &g_tex));
                pixels.push(get_pixel(x, y, &b, &b_tex));
                pixels.push(get_pixel(x, y, &a, &a_tex));
            }
        }

        self.output_texture_handle = Some(ctx.load_texture(
            "output_texture",
            egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                &pixels, // correct owned bytes
            ),
            egui::TextureOptions::default(),
        ));
    }

    fn draw_channel_texture_input(
        &mut self,
        ui: &mut egui::Ui,
        channel: Channel,
        color: egui::Color32,
    ) {
        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(2.0, color))
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                let size = egui::Vec2::new(200.0, 200.0);
                let (rect, response) =
                    ui.allocate_exact_size(size, egui::Sense::click().union(egui::Sense::hover()));

                //-! USE THIS FOR OUTPUT IMAGE INSTEAD, AND MAKE BACKGROUND BLACK DEFAULT
                //-! USE THIS FOR OUTPUT IMAGE INSTEAD, AND MAKE BACKGROUND BLACK DEFAULT
                egui::Image::new(egui::include_image!("../assets/transparent.png"))
                    .uv(egui::Rect::from_min_max(
                        egui::Pos2::ZERO,
                        egui::Pos2::new(10.0, 10.0),
                    ))
                    .texture_options(egui::TextureOptions::NEAREST_REPEAT)
                    .paint_at(ui, rect);
                //-! USE THIS FOR OUTPUT IMAGE INSTEAD, AND MAKE BACKGROUND BLACK DEFAULT
                //-! USE THIS FOR OUTPUT IMAGE INSTEAD, AND MAKE BACKGROUND BLACK DEFAULT

                let tex = &self.current_preset.input_textures.get(&channel).unwrap();
                if let Some(handle) = &tex.handle {
                    ui.painter().image(
                        handle.id(),
                        rect,
                        [(0.0, 0.0).into(), (1.0, 1.0).into()].into(),
                        egui::Color32::WHITE,
                    );
                }

                let combo_id = ui.make_persistent_id(("channel_select", channel.clone()));
                let combo_hovered_or_open = ui.rect_contains_pointer(rect)
                    || egui::Tooltip::was_tooltip_open_last_frame(ui.ctx(), combo_id);

                let mouse_contained_last_frame = tex.mouse_contained_last_frame;
                if mouse_contained_last_frame && self.newly_dropped_files {
                    let path = self.dropped_files.first().unwrap().path.clone().unwrap();
                    self.load_texture_into_channel(ui.ctx(), path, channel.clone());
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

                        if rect.contains((mouse_position.unwrap() - inner.left_top()).to_pos2()) {
                            contained = true;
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
                                for channel in Channel::iter() {
                                    if ui
                                        .radio_value(
                                            &mut tex.use_channel,
                                            channel,
                                            channel.as_str().to_uppercase(),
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
                                self.update_input_texture(ui.ctx(), channel);
                            }
                        },
                    );

                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink(6.0))
                            .layout(egui::Layout::left_to_right(egui::Align::BOTTOM)),
                        |ui| {
                            if ui.button("Remove").clicked() {
                                self.unload_texture_from_channel(channel.clone());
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
                    let channel_clone = channel.clone();
                    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let result_clone = result.clone();

                    // Store the pending operation
                    self.pending_file_load = Some((channel_clone, result.clone()));

                    // Spawn async file dialog (non-blocking)
                    let ctx = ui.ctx().clone();
                    let task = async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .add_filter("png", &["png"])
                            .pick_file()
                            .await
                        {
                            *result_clone.lock().unwrap() = Some(file.path().to_path_buf());
                            ctx.request_repaint(); // Trigger UI update
                        }
                    };

                    self.executor.spawn(task).detach();
                }

                let mut completed_load = None;
                if let Some((channel, result)) = &self.pending_file_load {
                    if let Ok(mut guard) = result.try_lock() {
                        if let Some(path) = guard.take() {
                            completed_load = Some((*channel, path));
                        }
                    }
                }

                // Now process the completed load without borrowing self
                if let Some((channel, path)) = completed_load {
                    self.pending_file_load = None;
                    self.load_texture_into_channel(ui.ctx(), path, channel);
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

        // Collect dropped files:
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

        // Collect hovering files:
        ctx.input(|i| {
            self.hovering_files = i
                .raw
                .hovered_files
                .iter()
                .filter_map(|f| {
                    // Safely check for a .png extension:
                    match f
                        .path
                        .as_ref()
                        .and_then(|p| p.extension())
                        .and_then(|e| e.to_str())
                    {
                        Some("png") => Some(f.clone()), // clone the DroppedFile itself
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
