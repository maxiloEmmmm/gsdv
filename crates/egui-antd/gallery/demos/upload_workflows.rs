use egui::{
    Color32, ColorImage, CursorIcon, FontId, Id, Rect, Sense, TextureHandle, TextureOptions, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};
use egui_antd::{
    Button, DialogAction, DialogFooter, DialogOptions, FormLayout, FormLayoutOptions, TextKind,
    Upload, UploadAction, UploadFile, UploadOptions, UploadPicture, UploadPictureLayout,
    UploadStatus, UploadView, UploadViewOptions, form_field_with, modal_with, slider, typography,
};

/// Native picture selected and transformed by the demonstration host.
#[derive(Clone)]
struct Picture {
    /// Entry shown by the controlled Upload list.
    file: UploadFile,
    /// Pixels owned by the host and supplied to the Upload preview.
    texture: TextureHandle,
}

/// Host data shared by gallery picture upload workflows.
#[derive(Clone, Default)]
struct Pictures {
    /// Existing uploads.
    items: Vec<Picture>,
    /// Whether to show the host's sample file picker.
    picking: bool,
    /// Next stable picture ID after the last admitted upload.
    next_id: usize,
    /// Whether the user is editing the selected picture before upload.
    crop_open: bool,
    /// Source of the crop preview, retained while the draft changes.
    crop_source: Option<TextureHandle>,
    /// Parameters that produced the current draft texture.
    crop_preview: Option<(f64, f64, Vec2)>,
    /// Zoom relative to the square selection.
    zoom: f64,
    /// Rotation of the crop, in degrees.
    rotation: f64,
    /// Pointer translation in square-preview points.
    offset: Vec2,
}

impl Pictures {
    /// Add an uploaded picture. Example: a cropped photo is committed only after confirmation.
    fn add(&mut self, ui: &Ui, id: Id, name: &str, pixels: ColorImage) {
        self.next_id += 1;
        let file = UploadFile {
            id: id.with(self.next_id),
            name: name.into(),
            status: UploadStatus::Done,
        };
        let texture = ui.ctx().load_texture(name, pixels, TextureOptions::LINEAR);
        self.items.push(Picture { file, texture });
    }

    /// Paint the standard list and route browse and remove to the owner.
    /// Example: browsing changes host state without mutating existing file records.
    fn list(&mut self, ui: &mut Ui, id: Id, label: &str, layout: UploadPictureLayout) {
        let files: Vec<_> = self.items.iter().map(|item| item.file.clone()).collect();
        let upload = Upload {
            id,
            files: &files,
            enabled: true,
            options: UploadOptions {
                max_count: (layout == UploadPictureLayout::PictureCard).then_some(5),
                ..Default::default()
            },
        };
        let action = upload
            .show_with(
                ui,
                UploadView::Pictures {
                    label: label,
                    layout: layout,
                    image: &|key| {
                        self.items
                            .iter()
                            .find(|item| item.file.id == key)
                            .map(|item| UploadPicture {
                                thumbnail: item.texture.id(),
                                size: item.texture.resolution_vec2(),
                                preview: None,
                            })
                    },
                },
                UploadViewOptions::default(),
            )
            .action;
        match action {
            Some(UploadAction::Browse) => self.picking = true,
            Some(UploadAction::Remove(key)) => self.items.retain(|item| item.file.id != key),
            _ => {}
        }
    }
}

/// Replace selected pixels before they reach the controlled list.
/// Example: choosing landscape.png adds the picture with an Ant Design watermark.
pub(super) fn transform(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Pictures>(id))
        .unwrap_or_default();
    state.list(ui, id, "Upload", UploadPictureLayout::Picture);
    if state.picking && ui.add(Button::new("Select landscape.png")).clicked() {
        let mut image = super::super::super::visual::landscape();
        watermark(ui, &mut image);
        state.add(ui, id, "landscape.png", image);
        state.picking = false;
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Rasterize text over decoded pixels before they are queued. Example: the output contains red glyph pixels.
fn watermark(ui: &mut Ui, image: &mut ColorImage) {
    let text = ui.painter().layout_no_wrap(
        "Ant Design".to_owned(),
        FontId::proportional(33.0),
        Color32::RED,
    );
    let shape = egui::epaint::TextShape::new(pos2(20.0, 0.0), text, Color32::RED);
    let meshes = ui.ctx().tessellate(
        vec![egui::epaint::ClippedShape {
            clip_rect: Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(image.width() as f32, image.height() as f32),
            ),
            shape: shape.into(),
            transform_after_tessellation: egui::emath::TSTransform::IDENTITY,
        }],
        ui.ctx().pixels_per_point(),
    );
    let atlas = ui.ctx().fonts_mut(|fonts| fonts.image());
    for item in meshes {
        if let egui::epaint::Primitive::Mesh(mesh) = item.primitive {
            for indices in mesh.indices.chunks_exact(3) {
                let [a, b, c] =
                    [indices[0], indices[1], indices[2]].map(|index| mesh.vertices[index as usize]);
                let bounds = Rect::from_points(&[a.pos, b.pos, c.pos]);
                let area = determinant(b.pos - a.pos, c.pos - a.pos);
                if area.abs() <= f32::EPSILON {
                    continue;
                }
                for y in bounds.top().floor().max(0.0) as usize
                    ..(bounds.bottom().ceil() as usize).min(image.height())
                {
                    for x in bounds.left().floor().max(0.0) as usize
                        ..(bounds.right().ceil() as usize).min(image.width())
                    {
                        let relative = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let b_weight = determinant(relative, c.pos - a.pos) / area;
                        let c_weight = determinant(b.pos - a.pos, relative) / area;
                        if b_weight < 0.0 || c_weight < 0.0 || b_weight + c_weight > 1.0 {
                            continue;
                        }
                        let uv =
                            a.uv.to_vec2() + (b.uv - a.uv) * b_weight + (c.uv - a.uv) * c_weight;
                        let atlas_x =
                            ((uv.x * atlas.width() as f32) as usize).min(atlas.width() - 1);
                        let atlas_y =
                            ((uv.y * atlas.height() as f32) as usize).min(atlas.height() - 1);
                        image[(x, y)] = image[(x, y)].lerp_to_gamma(
                            Color32::RED,
                            f32::from(atlas[(atlas_x, atlas_y)].a()) / 255.0,
                        );
                    }
                }
            }
        }
    }
}

/// Return the signed area of the two vectors. Example: the x-axis followed by y gives one.
fn determinant(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// Open a square crop before submitting a new picture. Example: Cancel keeps the existing list.
pub(super) fn crop(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Pictures>(id))
        .unwrap_or_else(|| {
            let mut state = Pictures::default();
            state.add(
                ui,
                id,
                "image.png",
                super::super::super::visual::landscape(),
            );
            state
        });
    state.list(ui, id, "Upload", UploadPictureLayout::PictureCard);
    if state.picking && ui.add(Button::new("Select landscape.png")).clicked() {
        state.picking = false;
        state.crop_open = true;
        state.zoom = 1.0;
        state.rotation = 0.0;
        state.offset = Vec2::ZERO;
    }
    let preview_parameters = (state.zoom, state.rotation, state.offset);
    if state.crop_open && state.crop_preview != Some(preview_parameters) {
        let draft = crop_pixels(
            &super::super::super::visual::landscape(),
            state.zoom,
            state.rotation,
            state.offset,
        );
        if let Some(texture) = &mut state.crop_source {
            texture.set(draft, TextureOptions::LINEAR);
        } else {
            state.crop_source = Some(ui.ctx().load_texture(
                "crop draft",
                draft,
                TextureOptions::LINEAR,
            ));
        }
        state.crop_preview = Some(preview_parameters);
    }
    let result = modal_with(
        ui.ctx(),
        id.with("modal"),
        &mut state.crop_open,
        "Edit image",
        DialogOptions {
            size: 520.0,
            footer: Some(DialogFooter::default()),
            ..Default::default()
        },
        |ui| {
            if let Some(source) = &state.crop_source {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 240.0), Sense::hover());
                let crop_rect = Rect::from_center_size(rect.center(), Vec2::splat(240.0));
                let crop = ui
                    .interact(crop_rect, id.with("position crop"), Sense::drag())
                    .on_hover_cursor(CursorIcon::Grab);
                crop.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Crop position"));
                if crop.dragged() {
                    state.offset += crop.drag_delta();
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    ui.ctx().request_repaint();
                }
                ui.painter().rect_filled(rect, 0.0, Color32::from_gray(25));
                ui.painter().image(
                    source.id(),
                    crop_rect,
                    Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            slider(ui, "Zoom", &mut state.zoom, 1.0..=3.0);
            slider(ui, "Rotation", &mut state.rotation, -180.0..=180.0);
        },
        None,
    );
    if result.is_some_and(|result| result.action == Some(DialogAction::Confirm)) {
        let image = crop_pixels(
            &super::super::super::visual::landscape(),
            state.zoom,
            state.rotation,
            state.offset,
        );
        state.add(ui, id, "landscape.png", image);
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Create a square from the rotated and zoomed image. Example: 90° maps the sky to the right edge.
fn crop_pixels(source: &ColorImage, zoom: f64, rotation: f64, offset: Vec2) -> ColorImage {
    let size = source.width().min(source.height());
    let (sine, cosine) = rotation.to_radians().sin_cos();
    // Transform the pointer movement into source-pixel axes and keep the square within the image.
    let offset_scale = size as f64 / (240.0 * zoom);
    let offset_x = (cosine * f64::from(offset.x) + sine * f64::from(offset.y)) * offset_scale;
    let offset_y = (-sine * f64::from(offset.x) + cosine * f64::from(offset.y)) * offset_scale;
    let half_extent = (cosine.abs() + sine.abs()) * size as f64 / (2.0 * zoom);
    let limit_x = (source.width() as f64 / 2.0 - half_extent).max(0.0);
    let limit_y = (source.height() as f64 / 2.0 - half_extent).max(0.0);
    let center_x = source.width() as f64 / 2.0 - offset_x.clamp(-limit_x, limit_x);
    let center_y = source.height() as f64 / 2.0 - offset_y.clamp(-limit_y, limit_y);
    let pixels = (0..size * size)
        .map(|index| {
            let x = (index % size) as f64 - size as f64 * 0.5;
            let y = (index / size) as f64 - size as f64 * 0.5;
            let source_x = ((cosine * x + sine * y) / zoom + center_x).round() as usize;
            let source_y = ((-sine * x + cosine * y) / zoom + center_y).round() as usize;
            source[(
                source_x.min(source.width() - 1),
                source_y.min(source.height() - 1),
            )]
        })
        .collect();
    ColorImage::new([size, size], pixels)
}

/// Host state for an expired OSS policy and its queue.
#[derive(Clone, Default)]
struct Oss {
    /// Whether the sample picker is open.
    picking: bool,
    /// Number of policy refreshes.
    policy_generation: u64,
    /// Object keys and the file entries displayed in the parent form.
    files: Vec<(String, UploadFile)>,
}

/// Compose an Upload inside a form; the host refreshes its expired upload policy and owns the queue.
/// Example: Photos contains an admitted file with an object key below user-dir/.
pub(super) fn oss(ui: &mut Ui, id: Id) {
    let mut state = ui.data(|data| data.get_temp::<Oss>(id)).unwrap_or_default();
    let files: Vec<_> = state.files.iter().map(|(_, file)| file.clone()).collect();
    let upload = Upload {
        id,
        files: &files,
        enabled: true,
        options: UploadOptions::default(),
    };
    let layout = FormLayoutOptions {
        layout: FormLayout::Horizontal,
        label_width: 110.0,
        ..Default::default()
    };
    let action = form_field_with(ui, "Photos", false, &[], layout, None, |ui, _, _| {
        upload
            .show_with(
                ui,
                UploadView::Button {
                    label: "Click to Upload",
                },
                UploadViewOptions::default(),
            )
            .action
    });
    match action {
        Some(UploadAction::Browse) => state.picking = true,
        Some(UploadAction::Remove(id)) => state.files.retain(|(_, file)| file.id != id),
        _ => {}
    }
    if state.picking && ui.add(Button::new("Select photo.png")).clicked() {
        state.picking = false;
        state.policy_generation += 1;
        let key = format!("user-dir/{}.png", state.policy_generation);
        let file = UploadFile {
            id: id.with(state.policy_generation),
            name: "photo.png".into(),
            status: UploadStatus::Done,
        };
        state.files.push((key, file));
    }
    if let Some((key, _)) = state.files.last() {
        typography(ui, TextKind::Code, format!("Object key {key}"));
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}
