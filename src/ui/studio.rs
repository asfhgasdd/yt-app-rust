use crate::images::ImageCache;
use crate::model::{
    AccountInfo, LiveBottomTab, LiveChatMessage, LiveStudioRail, LiveStudioState,
    StreamLatencyMode, UploadDraft, UploadStep, UploadVisibility,
};
use crate::ui::icons::{paint_icon, Icon};
use crate::ui::theme::{
    draw_avatar_circle, BG_CANVAS, BG_CHIP, BG_CHIP_HOVER, BORDER_SUBTLE, GREEN_ACTIVE, GREEN_OK,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, YT_RED,
};
use crate::ui::views::UiIntent;
use egui::{pos2, vec2, Color32, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui};
use std::path::PathBuf;

const STUDIO_BG: Color32 = Color32::from_rgb(40, 40, 40);
const STUDIO_CARD: Color32 = Color32::from_rgb(31, 31, 31);
const STUDIO_DARK: Color32 = Color32::from_rgb(24, 24, 24);
const STUDIO_BORDER: Color32 = Color32::from_rgb(62, 62, 62);
const YT_BLUE: Color32 = Color32::from_rgb(62, 166, 255);

/// Native Windows Open File Dialog via Win32 `GetOpenFileNameW` (zero extra crates!).
#[cfg(windows)]
pub fn open_native_file_dialog(title: &str, filter_pairs: &[(&str, &str)]) -> Option<PathBuf> {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct OpenFileNameW {
        lStructSize: u32,
        hwndOwner: *mut core::ffi::c_void,
        hInstance: *mut core::ffi::c_void,
        lpstrFilter: *const u16,
        lpstrCustomFilter: *mut u16,
        nMaxCustFilter: u32,
        nFilterIndex: u32,
        lpstrFile: *mut u16,
        nMaxFile: u32,
        lpstrFileTitle: *mut u16,
        nMaxFileTitle: u32,
        lpstrInitialDir: *const u16,
        lpstrTitle: *const u16,
        Flags: u32,
        nFileOffset: u16,
        nFileExtension: u16,
        lpstrDefExt: *const u16,
        lCustData: isize,
        lpfnHook: *const core::ffi::c_void,
        lpTemplateName: *const u16,
        pvReserved: *mut core::ffi::c_void,
        dwReserved: u32,
        FlagsEx: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    let mut filter_w: Vec<u16> = Vec::new();
    for (desc, pat) in filter_pairs {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let mut title_w: Vec<u16> = title.encode_utf16().collect();
    title_w.push(0);

    let mut file_buf = vec![0u16; 4096];
    let mut ofn = OpenFileNameW {
        lStructSize: std::mem::size_of::<OpenFileNameW>() as u32,
        hwndOwner: std::ptr::null_mut(),
        hInstance: std::ptr::null_mut(),
        lpstrFilter: filter_w.as_ptr(),
        lpstrCustomFilter: std::ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: std::ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: std::ptr::null(),
        lpstrTitle: title_w.as_ptr(),
        // OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
        Flags: 0x0000_1000 | 0x0000_0800 | 0x0000_0008,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: std::ptr::null(),
        lCustData: 0,
        lpfnHook: std::ptr::null(),
        lpTemplateName: std::ptr::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok != 0 {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        if len > 0 {
            let s = String::from_utf16_lossy(&file_buf[..len]);
            return Some(PathBuf::from(s));
        }
    }
    None
}

#[cfg(not(windows))]
pub fn open_native_file_dialog(_title: &str, _filter_pairs: &[(&str, &str)]) -> Option<PathBuf> {
    None
}

pub fn pick_video_file_native() -> Option<PathBuf> {
    open_native_file_dialog(
        "Select video file to upload",
        &[
            ("Video Files (*.mp4;*.mkv;*.webm;*.mov;*.avi)", "*.mp4;*.mkv;*.webm;*.mov;*.avi"),
            ("All Files (*.*)", "*.*"),
        ],
    )
}

pub fn pick_image_file_native() -> Option<PathBuf> {
    open_native_file_dialog(
        "Select custom thumbnail",
        &[("Image Files (*.jpg;*.jpeg;*.png;*.webp)", "*.jpg;*.jpeg;*.png;*.webp")],
    )
}

fn format_bytes(b: u64) -> String {
    if b >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", b as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.0} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

/// 1:1 YouTube Studio Upload Dialog (`Upload videos` -> `Details` -> `Video elements` -> `Checks` -> `Visibility`).
pub fn render_upload_modal(
    ctx: &egui::Context,
    draft: &mut UploadDraft,
    is_signed_in: bool,
    intents: &mut Vec<UiIntent>,
) {
    if !draft.open {
        return;
    }

    let screen = ctx.screen_rect();
    let scrim = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("yt_upload_scrim"),
    ));
    scrim.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 175));

    let modal_w = 940.0_f32.min(screen.width() - 48.0).max(520.0);
    let modal_h = 640.0_f32.min(screen.height() - 48.0).max(460.0);

    egui::Area::new(egui::Id::new("yt_upload_studio_modal"))
        .order(egui::Order::Tooltip)
        .fade_in(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(STUDIO_BG)
                .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(modal_w);
                    ui.set_height(modal_h);

                    // Top Modal Header
                    Frame::new()
                        .inner_margin(Margin::symmetric(24, 14))
                        .show(ui, |ui| {
                            ui.set_width(modal_w - 48.0);
                            ui.horizontal(|ui| {
                                let hdr_title = if draft.step == UploadStep::SelectFile || draft.title.is_empty() {
                                    "Upload videos".to_string()
                                } else {
                                    draft.title.clone()
                                };
                                ui.label(RichText::new(hdr_title).size(19.5).strong().color(TEXT_PRIMARY));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (cr, cresp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                                    if cresp.hovered() {
                                        ui.painter().circle_filled(cr.center(), 16.0, BG_CHIP_HOVER);
                                    }
                                    paint_icon(ui.painter(), cr.center(), 15.0, Icon::Close, TEXT_PRIMARY);
                                    if cresp.clicked() {
                                        draft.open = false;
                                    }
                                    if draft.step != UploadStep::SelectFile {
                                        ui.add_space(10.0);
                                        Frame::new()
                                            .fill(STUDIO_CARD)
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(Margin::symmetric(8, 3))
                                            .show(ui, |ui| {
                                                let st_lbl = if draft.uploading {
                                                    "Uploading..."
                                                } else if draft.uploaded_video_id.is_some() {
                                                    "Uploaded"
                                                } else {
                                                    "Saved as private"
                                                };
                                                ui.label(RichText::new(st_lbl).size(11.5).color(TEXT_SECONDARY));
                                            });
                                    }
                                });
                            });
                        });

                    // Subtle divider
                    let (div_r, _) = ui.allocate_exact_size(vec2(modal_w, 1.0), Sense::hover());
                    ui.painter().rect_filled(div_r, CornerRadius::ZERO, STUDIO_BORDER);

                    if draft.step == UploadStep::SelectFile {
                        // Step 0: Exact YouTube Studio Drag & Drop File Picker
                        let body_h = modal_h - 62.0;
                        ui.allocate_ui_with_layout(
                            vec2(modal_w, body_h),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.add_space((body_h * 0.22).max(28.0));
                                let (circ, cresp) = ui.allocate_exact_size(vec2(136.0, 136.0), Sense::click());
                                ui.painter().circle_filled(
                                    circ.center(),
                                    68.0,
                                    if cresp.hovered() { Color32::from_rgb(48, 48, 48) } else { STUDIO_CARD },
                                );
                                // Authentic upload arrow icon inside 136px circle
                                let p = ui.painter();
                                let c = circ.center();
                                let col = TEXT_SECONDARY;
                                // Shaft
                                p.rect_filled(
                                    Rect::from_center_size(pos2(c.x, c.y + 3.0), vec2(14.0, 26.0)),
                                    CornerRadius::same(2),
                                    col,
                                );
                                // Arrowhead
                                p.add(egui::Shape::convex_polygon(
                                    vec![pos2(c.x, c.y - 26.0), pos2(c.x + 22.0, c.y - 4.0), pos2(c.x - 22.0, c.y - 4.0)],
                                    col,
                                    Stroke::NONE,
                                ));
                                // Base tray line
                                p.rect_filled(
                                    Rect::from_center_size(pos2(c.x, c.y + 24.0), vec2(44.0, 5.0)),
                                    CornerRadius::same(2),
                                    col,
                                );

                                ui.add_space(22.0);
                                ui.label(RichText::new("Drag and drop video files to upload").size(15.5).color(TEXT_PRIMARY));
                                ui.add_space(4.0);
                                ui.label(RichText::new("Your videos will be private until you publish them.").size(13.0).color(TEXT_SECONDARY));
                                ui.add_space(22.0);

                                let pick_btn = egui::Button::new(
                                    RichText::new("Select files").size(14.0).strong().color(Color32::from_rgb(15, 15, 15)),
                                )
                                .fill(Color32::from_rgb(241, 241, 241))
                                .corner_radius(CornerRadius::same(18))
                                .min_size(vec2(124.0, 36.0));
                                if ui.add(pick_btn).clicked() || cresp.clicked() {
                                    intents.push(UiIntent::PickUploadVideoFile);
                                }

                                if !is_signed_in {
                                    ui.add_space(14.0);
                                    ui.label(
                                        RichText::new("Sign in with your YouTube account to publish videos directly.")
                                            .size(12.5)
                                            .color(Color32::from_rgb(255, 196, 86)),
                                    );
                                }

                                ui.add_space((body_h * 0.18).max(20.0));
                                ui.label(
                                    RichText::new("By submitting your videos to YouTube, you acknowledge that you agree to YouTube's Terms of Service and Community Guidelines.")
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                            },
                        );
                        return;
                    }

                    // Connected 4-step YouTube Studio Stepper: Details -> Video elements -> Checks -> Visibility
                    render_studio_stepper(ui, modal_w, &mut draft.step);

                    let content_h = (modal_h - 196.0).max(220.0);
                    ScrollArea::vertical()
                        .id_salt("yt_upload_step_scroll")
                        .drag_to_scroll(false)
                        .max_height(content_h)
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(28, 12))
                                .show(ui, |ui| {
                                    ui.set_width(modal_w - 56.0);
                                    match draft.step {
                                        UploadStep::SelectFile => {}
                                        UploadStep::Details => render_upload_step_details(ui, modal_w - 56.0, draft, intents),
                                        UploadStep::VideoElements => render_upload_step_elements(ui, modal_w - 56.0),
                                        UploadStep::Checks => render_upload_step_checks(ui, modal_w - 56.0, draft),
                                        UploadStep::Visibility => render_upload_step_visibility(ui, modal_w - 56.0, draft, intents),
                                    }
                                });
                        });

                    // Bottom Divider + Footer Action Bar
                    let (fdiv, _) = ui.allocate_exact_size(vec2(modal_w, 1.0), Sense::hover());
                    ui.painter().rect_filled(fdiv, CornerRadius::ZERO, STUDIO_BORDER);

                    Frame::new()
                        .inner_margin(Margin::symmetric(24, 12))
                        .show(ui, |ui| {
                            ui.set_width(modal_w - 48.0);
                            ui.horizontal(|ui| {
                                // Left: Upload / check status
                                if let Some(ref err) = draft.error_message {
                                    ui.label(RichText::new(err).size(12.0).color(Color32::from_rgb(255, 118, 118)));
                                    ui.add_space(8.0);
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("Open YouTube Studio").size(12.0).color(YT_BLUE))
                                                .fill(STUDIO_CARD)
                                                .corner_radius(CornerRadius::same(14)),
                                        )
                                        .clicked()
                                    {
                                        intents.push(UiIntent::OpenExternalUrl(
                                            "https://studio.youtube.com/channel/UC/videos/upload".to_string(),
                                        ));
                                    }
                                } else if draft.uploading {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({:.0}%)",
                                            draft.upload_status,
                                            draft.upload_progress * 100.0
                                        ))
                                        .size(12.5)
                                        .color(YT_BLUE),
                                    );
                                } else if let Some(ref vid) = draft.uploaded_video_id {
                                    ui.label(
                                        RichText::new(if vid.is_empty() {
                                            "Upload complete."
                                        } else {
                                            "Checks complete. Video uploaded!"
                                        })
                                        .size(12.5)
                                        .color(GREEN_ACTIVE),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "Ready • {} ({})",
                                            draft.filename,
                                            format_bytes(draft.file_size_bytes)
                                        ))
                                        .size(12.5)
                                        .color(TEXT_SECONDARY),
                                    );
                                }

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let is_last = draft.step == UploadStep::Visibility;
                                    let next_lbl = if is_last {
                                        if draft.uploading {
                                            "Uploading..."
                                        } else if draft.visibility == UploadVisibility::Public {
                                            "Publish"
                                        } else {
                                            "Save"
                                        }
                                    } else {
                                        "Next"
                                    };
                                    let can_proceed = !draft.title.trim().is_empty() && !draft.uploading;
                                    let next_btn = egui::Button::new(
                                        RichText::new(next_lbl)
                                            .size(13.5)
                                            .strong()
                                            .color(if can_proceed { Color32::from_rgb(15, 15, 15) } else { TEXT_MUTED }),
                                    )
                                    .fill(if can_proceed { Color32::from_rgb(241, 241, 241) } else { STUDIO_CARD })
                                    .corner_radius(CornerRadius::same(18))
                                    .min_size(vec2(88.0, 36.0));
                                    if ui.add_enabled(can_proceed, next_btn).clicked() {
                                        match draft.step {
                                            UploadStep::Details => draft.step = UploadStep::VideoElements,
                                            UploadStep::VideoElements => draft.step = UploadStep::Checks,
                                            UploadStep::Checks => draft.step = UploadStep::Visibility,
                                            UploadStep::Visibility => intents.push(UiIntent::StartVideoUpload),
                                            UploadStep::SelectFile => {}
                                        }
                                    }
                                    ui.add_space(8.0);
                                    let back_btn = egui::Button::new(
                                        RichText::new("Back").size(13.5).strong().color(TEXT_PRIMARY),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .corner_radius(CornerRadius::same(18))
                                    .min_size(vec2(72.0, 36.0));
                                    if ui.add(back_btn).clicked() {
                                        draft.step = match draft.step {
                                            UploadStep::Details => UploadStep::SelectFile,
                                            UploadStep::VideoElements => UploadStep::Details,
                                            UploadStep::Checks => UploadStep::VideoElements,
                                            UploadStep::Visibility => UploadStep::Checks,
                                            UploadStep::SelectFile => UploadStep::SelectFile,
                                        };
                                    }
                                });
                            });
                        });
                });
        });
}

fn render_studio_stepper(ui: &mut Ui, modal_w: f32, cur: &mut UploadStep) {
    let steps = [
        (UploadStep::Details, "Details"),
        (UploadStep::VideoElements, "Video elements"),
        (UploadStep::Checks, "Checks"),
        (UploadStep::Visibility, "Visibility"),
    ];
    let cur_idx = steps.iter().position(|(s, _)| s == cur).unwrap_or(0);
    let (r, _) = ui.allocate_exact_size(vec2(modal_w, 64.0), Sense::hover());
    let p = ui.painter();
    let pad_x = 120.0_f32.min(modal_w * 0.14);
    let span = (modal_w - pad_x * 2.0).max(200.0);
    let cy = r.top() + 42.0;

    // Connecting track lines
    for i in 0..3 {
        let x0 = r.left() + pad_x + span * (i as f32 / 3.0);
        let x1 = r.left() + pad_x + span * ((i + 1) as f32 / 3.0);
        let col = if i < cur_idx { Color32::WHITE } else { STUDIO_BORDER };
        p.line_segment([pos2(x0 + 10.0, cy), pos2(x1 - 10.0, cy)], Stroke::new(2.0_f32, col));
    }

    for (i, (step_val, label)) in steps.iter().enumerate() {
        let cx = r.left() + pad_x + span * (i as f32 / 3.0);
        let active = i == cur_idx;
        let done = i < cur_idx;
        let lbl_col = if active || done { TEXT_PRIMARY } else { TEXT_SECONDARY };
        p.text(
            pos2(cx, r.top() + 18.0),
            egui::Align2::CENTER_CENTER,
            *label,
            egui::FontId::proportional(13.0),
            lbl_col,
        );
        if active {
            p.circle_stroke(pos2(cx, cy), 9.0, Stroke::new(2.0_f32, Color32::WHITE));
            p.circle_filled(pos2(cx, cy), 4.5, Color32::WHITE);
        } else if done {
            p.circle_filled(pos2(cx, cy), 8.5, Color32::WHITE);
            p.line_segment([pos2(cx - 3.5, cy), pos2(cx - 1.0, cy + 3.0)], Stroke::new(1.8_f32, STUDIO_BG));
            p.line_segment([pos2(cx - 1.0, cy + 3.0), pos2(cx + 4.0, cy - 3.0)], Stroke::new(1.8_f32, STUDIO_BG));
        } else {
            p.circle_filled(pos2(cx, cy), 6.0, Color32::from_rgb(100, 100, 100));
        }
        let hit = Rect::from_center_size(pos2(cx, r.center().y), vec2(120.0, 56.0));
        if ui.interact(hit, ui.id().with(("yt_up_step", i)), Sense::click()).clicked() {
            *cur = *step_val;
        }
    }
}

fn render_upload_preview_card(ui: &mut Ui, width: f32, draft: &UploadDraft, intents: &mut Vec<UiIntent>) {
    Frame::new()
        .fill(STUDIO_CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(width);
            let vid_h = (width * 9.0 / 16.0).round();
            let (pr, _) = ui.allocate_exact_size(vec2(width, vid_h), Sense::hover());
            ui.painter().rect_filled(pr, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, STUDIO_DARK);
            if draft.uploading {
                ui.painter().text(
                    pr.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Uploading {:.0}%...", draft.upload_progress * 100.0),
                    egui::FontId::proportional(14.0),
                    TEXT_PRIMARY,
                );
                let bar_y = pr.bottom() - 4.0;
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(pr.left(), bar_y), pos2(pr.right(), pr.bottom())),
                    CornerRadius::ZERO,
                    Color32::from_rgb(55, 55, 55),
                );
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        pos2(pr.left(), bar_y),
                        pos2(pr.left() + width * draft.upload_progress.clamp(0.0, 1.0), pr.bottom()),
                    ),
                    CornerRadius::ZERO,
                    YT_BLUE,
                );
            } else {
                ui.painter().text(
                    pr.center(),
                    egui::Align2::CENTER_CENTER,
                    if draft.uploaded_video_id.is_some() {
                        "Video processed"
                    } else {
                        "Local video ready"
                    },
                    egui::FontId::proportional(13.5),
                    TEXT_SECONDARY,
                );
            }

            Frame::new().inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.label(RichText::new("Video link").size(11.5).color(TEXT_SECONDARY));
                let link = match &draft.uploaded_video_id {
                    Some(id) if !id.is_empty() => format!("https://youtu.be/{id}"),
                    _ => "Assigned after upload".to_string(),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&link).size(12.5).color(YT_BLUE));
                    if draft.uploaded_video_id.as_ref().map(|s| !s.is_empty()).unwrap_or(false) {
                        if ui.small_button("Copy").clicked() {
                            intents.push(UiIntent::CopyText {
                                text: link,
                                toast: "Video link copied".to_string(),
                            });
                        }
                    }
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Filename").size(11.5).color(TEXT_SECONDARY));
                ui.add(egui::Label::new(RichText::new(&draft.filename).size(12.5).color(TEXT_PRIMARY)).truncate());
                ui.add_space(6.0);
                ui.label(RichText::new("File size").size(11.5).color(TEXT_SECONDARY));
                ui.label(RichText::new(format_bytes(draft.file_size_bytes)).size(12.5).color(TEXT_PRIMARY));
            });
        });
}

fn render_upload_step_details(ui: &mut Ui, avail_w: f32, draft: &mut UploadDraft, intents: &mut Vec<UiIntent>) {
    let left_w = (avail_w * 0.62).max(320.0);
    let right_w = (avail_w - left_w - 24.0).max(200.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.label(RichText::new("Details").size(22.0).strong().color(TEXT_PRIMARY));
            ui.add_space(12.0);

            // Title (required) bordered box
            Frame::new()
                .fill(STUDIO_BG)
                .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(left_w - 26.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Title (required)").size(11.5).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{}/100", draft.title.chars().count())).size(11.0).color(TEXT_MUTED));
                        });
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.title)
                            .frame(false)
                            .char_limit(100)
                            .desired_width(left_w - 30.0)
                            .hint_text("Add a title that describes your video"),
                    );
                });

            ui.add_space(14.0);

            // Description bordered multi-line box
            Frame::new()
                .fill(STUDIO_BG)
                .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(left_w - 26.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Description").size(11.5).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{}/5000", draft.description.chars().count())).size(11.0).color(TEXT_MUTED));
                        });
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.description)
                            .frame(false)
                            .desired_rows(4)
                            .char_limit(5000)
                            .desired_width(left_w - 30.0)
                            .hint_text("Tell viewers about your video"),
                    );
                });

            ui.add_space(16.0);
            ui.label(RichText::new("Thumbnail").size(14.5).strong().color(TEXT_PRIMARY));
            ui.label(RichText::new("Set a thumbnail that stands out and draws viewers' attention.").size(12.0).color(TEXT_SECONDARY));
            ui.add_space(8.0);
            let thumb_lbl = draft
                .thumbnail_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Upload file");
            let (tr, tresp) = ui.allocate_exact_size(vec2(156.0, 86.0), Sense::click());
            ui.painter().rect(
                tr,
                CornerRadius::same(6),
                if tresp.hovered() { Color32::from_rgb(52, 52, 52) } else { STUDIO_CARD },
                Stroke::new(1.0_f32, STUDIO_BORDER),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                tr.center(),
                egui::Align2::CENTER_CENTER,
                thumb_lbl,
                egui::FontId::proportional(12.0),
                TEXT_PRIMARY,
            );
            if tresp.clicked() {
                intents.push(UiIntent::PickUploadThumbnailFile);
            }

            ui.add_space(16.0);
            ui.label(RichText::new("Audience").size(14.5).strong().color(TEXT_PRIMARY));
            ui.label(RichText::new("Is this video made for kids? (required)").size(12.0).color(TEXT_SECONDARY));
            ui.add_space(6.0);
            let mut mfk = draft.made_for_kids.unwrap_or(false);
            if ui.radio(mfk, "Yes, it's made for kids").clicked() {
                mfk = true;
                draft.made_for_kids = Some(true);
            }
            if ui.radio(!mfk, "No, it's not made for kids").clicked() {
                draft.made_for_kids = Some(false);
            }

            ui.add_space(12.0);
            let toggle_lbl = if draft.show_more_details { "Show less" } else { "Show more" };
            if ui
                .add(
                    egui::Button::new(RichText::new(toggle_lbl).size(13.0).strong().color(TEXT_PRIMARY))
                        .fill(STUDIO_CARD)
                        .corner_radius(CornerRadius::same(16)),
                )
                .clicked()
            {
                draft.show_more_details = !draft.show_more_details;
            }
            if draft.show_more_details {
                ui.add_space(10.0);
                ui.label(RichText::new("Tags").size(13.0).strong().color(TEXT_PRIMARY));
                ui.add(
                    egui::TextEdit::singleline(&mut draft.tags)
                        .desired_width(left_w - 16.0)
                        .hint_text("Add comma-separated tags (e.g. gaming, rust, 4k)"),
                );
            }
        });

        ui.vertical(|ui| {
            ui.set_width(right_w);
            ui.add_space(34.0);
            render_upload_preview_card(ui, right_w, draft, intents);
        });
    });
}

fn render_upload_step_elements(ui: &mut Ui, avail_w: f32) {
    ui.label(RichText::new("Video elements").size(22.0).strong().color(TEXT_PRIMARY));
    ui.label(RichText::new("Use cards and an end screen to show viewers related videos, websites, and calls to action.").size(13.0).color(TEXT_SECONDARY));
    ui.add_space(16.0);
    for (title, sub) in [
        ("Add subtitles", "Reach a broader audience by adding subtitles to your video"),
        ("Add an end screen", "Promote related content at the end of your video"),
        ("Add cards", "Promote related content during your video"),
    ] {
        Frame::new()
            .fill(STUDIO_CARD)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(avail_w - 36.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(14.5).strong().color(TEXT_PRIMARY));
                        ui.label(RichText::new(sub).size(12.5).color(TEXT_SECONDARY));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let _ = ui.add(
                            egui::Button::new(RichText::new("Add").size(13.0).strong().color(TEXT_PRIMARY))
                                .fill(BG_CHIP)
                                .corner_radius(CornerRadius::same(16))
                                .min_size(vec2(66.0, 32.0)),
                        );
                    });
                });
            });
        ui.add_space(10.0);
    }
}

fn render_upload_step_checks(ui: &mut Ui, avail_w: f32, draft: &UploadDraft) {
    ui.label(RichText::new("Checks").size(22.0).strong().color(TEXT_PRIMARY));
    ui.label(RichText::new("We'll check your video for issues that may restrict its visibility and then you will have the opportunity to fix issues before publishing your video.").size(13.0).color(TEXT_SECONDARY));
    ui.add_space(18.0);
    Frame::new()
        .fill(STUDIO_CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(avail_w - 36.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Copyright").size(15.0).strong().color(TEXT_PRIMARY));
                    ui.label(
                        RichText::new(if draft.uploading {
                            "Checking after upload completes..."
                        } else {
                            "No issues found"
                        })
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("✓").size(18.0).strong().color(GREEN_ACTIVE));
                });
            });
        });
}

fn render_upload_step_visibility(ui: &mut Ui, avail_w: f32, draft: &mut UploadDraft, intents: &mut Vec<UiIntent>) {
    let left_w = (avail_w * 0.62).max(320.0);
    let right_w = (avail_w - left_w - 24.0).max(200.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.label(RichText::new("Visibility").size(22.0).strong().color(TEXT_PRIMARY));
            ui.label(RichText::new("Choose when to publish and who can see your video").size(13.0).color(TEXT_SECONDARY));
            ui.add_space(14.0);

            Frame::new()
                .fill(STUDIO_BG)
                .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(left_w - 34.0);
                    ui.label(RichText::new("Save or publish").size(14.5).strong().color(TEXT_PRIMARY));
                    ui.label(RichText::new("Make your video public, unlisted, or private").size(12.0).color(TEXT_SECONDARY));
                    ui.add_space(10.0);

                    for (vis, desc) in [
                        (UploadVisibility::Private, "Only you and people you choose can watch your video"),
                        (UploadVisibility::Unlisted, "Anyone with the video link can watch your video"),
                        (UploadVisibility::Public, "Everyone can watch your video"),
                    ] {
                        if ui.radio(draft.visibility == vis, RichText::new(vis.label()).size(14.0).strong().color(TEXT_PRIMARY)).clicked() {
                            draft.visibility = vis;
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(RichText::new(desc).size(12.0).color(TEXT_SECONDARY));
                        });
                        if vis == UploadVisibility::Public && draft.visibility == UploadVisibility::Public {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.checkbox(&mut draft.instant_premiere, "Set as instant Premiere");
                            });
                        }
                        ui.add_space(6.0);
                    }
                });
        });

        ui.vertical(|ui| {
            ui.set_width(right_w);
            ui.add_space(34.0);
            render_upload_preview_card(ui, right_w, draft, intents);
        });
    });
}

/// 1:1 YouTube Live Control Room (`Stream` / `Webcam` / `Manage`, RTMP ingest, latency, and Live Chat).
pub fn render_live_studio_page(
    ui: &mut Ui,
    state: &mut LiveStudioState,
    account: Option<&AccountInfo>,
    images: &mut ImageCache,
    intents: &mut Vec<UiIntent>,
) {
    let avail = ui.available_size();
    let rail_w = 172.0_f32;
    let chat_w = 320.0_f32.min((avail.x * 0.28).max(250.0));
    let center_w = (avail.x - rail_w - chat_w - 28.0).max(420.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;

        // 1. Left Studio Rail (Stream / Webcam / Manage)
        Frame::new()
            .fill(STUDIO_DARK)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(8, 12))
            .show(ui, |ui| {
                ui.set_width(rail_w - 16.0);
                ui.set_min_height((avail.y - 24.0).max(480.0));
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Live Control Room").size(14.5).strong().color(TEXT_PRIMARY));
                });
                ui.add_space(12.0);
                for (rail, lbl) in [
                    (LiveStudioRail::Stream, "Stream"),
                    (LiveStudioRail::Webcam, "Webcam"),
                    (LiveStudioRail::Manage, "Manage"),
                ] {
                    let active = state.rail == rail;
                    let (r, resp) = ui.allocate_exact_size(vec2(rail_w - 24.0, 40.0), Sense::click());
                    if active {
                        ui.painter().rect_filled(r, CornerRadius::same(8), STUDIO_BG);
                        ui.painter().rect_filled(
                            Rect::from_min_max(pos2(r.left(), r.top() + 8.0), pos2(r.left() + 3.0, r.bottom() - 8.0)),
                            CornerRadius::same(2),
                            YT_RED,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(8), Color32::from_rgb(34, 34, 34));
                    }
                    ui.painter().text(
                        pos2(r.left() + 18.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        lbl,
                        egui::FontId::proportional(14.0),
                        if active { Color32::WHITE } else { TEXT_SECONDARY },
                    );
                    if resp.clicked() {
                        state.rail = rail;
                    }
                }
                ui.add_space(18.0);
                ui.separator();
                ui.add_space(12.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Refresh Studio").size(12.5).color(TEXT_PRIMARY))
                            .fill(STUDIO_BG)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(vec2(rail_w - 28.0, 32.0)),
                    )
                    .clicked()
                {
                    intents.push(UiIntent::RefreshLiveStudio);
                }
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Open Studio Web").size(12.5).color(YT_BLUE))
                            .fill(STUDIO_CARD)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(vec2(rail_w - 28.0, 32.0)),
                    )
                    .clicked()
                {
                    intents.push(UiIntent::OpenExternalUrl("https://studio.youtube.com/channel/UC/livestreaming".to_string()));
                }
            });

        // 2. Center Stream Monitor + Settings Panel
        ScrollArea::vertical()
            .id_salt("yt_live_studio_center")
            .drag_to_scroll(false)
            .show(ui, |ui| {
                ui.set_width(center_w);

                // Top Live Monitor Card
                Frame::new()
                    .fill(STUDIO_CARD)
                    .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(center_w - 38.0);
                        let mon_w = (center_w * 0.42).clamp(220.0, 340.0);
                        let mon_h = (mon_w * 9.0 / 16.0).round();
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 18.0;
                            // 16:9 Live Preview Box
                            let (mr, _) = ui.allocate_exact_size(vec2(mon_w, mon_h), Sense::hover());
                            ui.painter().rect_filled(mr, CornerRadius::same(8), Color32::from_rgb(15, 15, 15));
                            if state.is_live {
                                let badge = Rect::from_min_size(pos2(mr.left() + 10.0, mr.top() + 10.0), vec2(54.0, 22.0));
                                ui.painter().rect_filled(badge, CornerRadius::same(4), YT_RED);
                                ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, "● LIVE", egui::FontId::proportional(11.5), Color32::WHITE);
                                ui.painter().text(mr.center(), egui::Align2::CENTER_CENTER, "Broadcasting to YouTube RTMP", egui::FontId::proportional(13.0), TEXT_PRIMARY);
                            } else {
                                ui.painter().text(
                                    mr.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Connect streaming software\nto go live",
                                    egui::FontId::proportional(13.0),
                                    TEXT_SECONDARY,
                                );
                            }

                            // Stream Metadata Summary + Edit Button
                            ui.vertical(|ui| {
                                ui.set_width((center_w - mon_w - 60.0).max(160.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Title").size(11.5).color(TEXT_SECONDARY));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new("Edit").size(13.0).strong().color(TEXT_PRIMARY))
                                                    .fill(BG_CHIP)
                                                    .corner_radius(CornerRadius::same(16))
                                                    .min_size(vec2(58.0, 32.0)),
                                            )
                                            .clicked()
                                        {
                                            state.edit_modal_open = !state.edit_modal_open;
                                        }
                                    });
                                });
                                ui.label(RichText::new(&state.title).size(15.5).strong().color(TEXT_PRIMARY));
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Category").size(11.0).color(TEXT_SECONDARY));
                                        ui.label(RichText::new(&state.category).size(13.0).color(TEXT_PRIMARY));
                                    });
                                    ui.add_space(22.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Privacy").size(11.0).color(TEXT_SECONDARY));
                                        ui.label(RichText::new(state.visibility.label()).size(13.0).color(TEXT_PRIMARY));
                                    });
                                    ui.add_space(22.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Concurrent viewers").size(11.0).color(TEXT_SECONDARY));
                                        ui.label(RichText::new(state.concurrent_viewers.to_string()).size(13.0).strong().color(TEXT_PRIMARY));
                                    });
                                    ui.add_space(22.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Likes").size(11.0).color(TEXT_SECONDARY));
                                        ui.label(RichText::new(state.live_likes.to_string()).size(13.0).strong().color(TEXT_PRIMARY));
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    let dot_col = if state.is_live { GREEN_ACTIVE } else { TEXT_MUTED };
                                    ui.label(RichText::new(format!("● {}", state.stream_health)).size(12.5).color(dot_col));
                                    ui.add_space(12.0);
                                    let live_btn_lbl = if state.is_live { "End stream" } else { "Go live" };
                                    let live_btn = egui::Button::new(
                                        RichText::new(live_btn_lbl).size(13.0).strong().color(Color32::WHITE),
                                    )
                                    .fill(if state.is_live { YT_RED } else { Color32::from_rgb(38, 128, 235) })
                                    .corner_radius(CornerRadius::same(16))
                                    .min_size(vec2(96.0, 32.0));
                                    if ui.add(live_btn).clicked() {
                                        state.is_live = !state.is_live;
                                        state.stream_health = if state.is_live {
                                            "Excellent connection".to_string()
                                        } else {
                                            "No data".to_string()
                                        };
                                    }
                                });
                            });
                        });

                        if state.edit_modal_open {
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(10.0);
                            ui.label(RichText::new("Edit stream metadata").size(14.0).strong().color(TEXT_PRIMARY));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Title:").size(12.5).color(TEXT_SECONDARY));
                                ui.add(egui::TextEdit::singleline(&mut state.title).desired_width(280.0));
                                ui.add_space(10.0);
                                ui.label(RichText::new("Category:").size(12.5).color(TEXT_SECONDARY));
                                ui.add(egui::TextEdit::singleline(&mut state.category).desired_width(140.0));
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Privacy:").size(12.5).color(TEXT_SECONDARY));
                                for vis in [UploadVisibility::Public, UploadVisibility::Unlisted, UploadVisibility::Private] {
                                    if ui.selectable_label(state.visibility == vis, vis.label()).clicked() {
                                        state.visibility = vis;
                                    }
                                }
                            });
                        }
                    });

                ui.add_space(14.0);

                // Bottom 3-Tab Panel: Stream settings | Analytics | Stream health
                Frame::new()
                    .fill(STUDIO_CARD)
                    .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(center_w - 38.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 22.0;
                            for (tab, lbl) in [
                                (LiveBottomTab::StreamSettings, "Stream settings"),
                                (LiveBottomTab::Analytics, "Analytics"),
                                (LiveBottomTab::StreamHealth, "Stream health"),
                            ] {
                                let active = state.bottom_tab == tab;
                                let resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(lbl)
                                            .size(14.0)
                                            .strong()
                                            .color(if active { Color32::WHITE } else { TEXT_SECONDARY }),
                                    )
                                    .sense(Sense::click()),
                                );
                                if active {
                                    ui.painter().line_segment(
                                        [pos2(resp.rect.left(), resp.rect.bottom() + 4.0), pos2(resp.rect.right(), resp.rect.bottom() + 4.0)],
                                        Stroke::new(2.0_f32, Color32::WHITE),
                                    );
                                }
                                if resp.clicked() {
                                    state.bottom_tab = tab;
                                }
                            }
                        });
                        ui.add_space(14.0);

                        match state.bottom_tab {
                            LiveBottomTab::StreamSettings => {
                                let col_w = ((center_w - 72.0) * 0.5).max(200.0);
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 24.0;
                                    // Left: Stream key & RTMP URLs
                                    ui.vertical(|ui| {
                                        ui.set_width(col_w);
                                        ui.label(RichText::new("Stream key (paste in encoder)").size(12.0).color(TEXT_SECONDARY));
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut state.stream_key)
                                                    .password(!state.show_stream_key)
                                                    .hint_text("xxxx-xxxx-xxxx-xxxx-xxxx")
                                                    .desired_width((col_w - 115.0).max(120.0)),
                                            );
                                            if ui.small_button(if state.show_stream_key { "Hide" } else { "Show" }).clicked() {
                                                state.show_stream_key = !state.show_stream_key;
                                            }
                                            if ui.small_button("Copy").clicked() && !state.stream_key.is_empty() {
                                                intents.push(UiIntent::CopyText {
                                                    text: state.stream_key.clone(),
                                                    toast: "Stream key copied".to_string(),
                                                });
                                            }
                                        });
                                        ui.add_space(12.0);
                                        ui.label(RichText::new("Stream URL").size(12.0).color(TEXT_SECONDARY));
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&state.rtmp_url).size(12.5).color(TEXT_PRIMARY));
                                            if ui.small_button("Copy").clicked() {
                                                intents.push(UiIntent::CopyText {
                                                    text: state.rtmp_url.clone(),
                                                    toast: "RTMP Stream URL copied".to_string(),
                                                });
                                            }
                                        });
                                        ui.add_space(10.0);
                                        ui.label(RichText::new("Backup server URL").size(12.0).color(TEXT_SECONDARY));
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&state.backup_rtmp_url).size(12.5).color(TEXT_PRIMARY));
                                            if ui.small_button("Copy").clicked() {
                                                intents.push(UiIntent::CopyText {
                                                    text: state.backup_rtmp_url.clone(),
                                                    toast: "Backup RTMP URL copied".to_string(),
                                                });
                                            }
                                        });
                                    });

                                    // Right: Latency & Additional Settings
                                    ui.vertical(|ui| {
                                        ui.set_width(col_w);
                                        ui.label(RichText::new("Stream latency").size(13.0).strong().color(TEXT_PRIMARY));
                                        ui.add_space(4.0);
                                        for (m, lbl) in [
                                            (StreamLatencyMode::Normal, "Normal latency"),
                                            (StreamLatencyMode::Low, "Low-latency"),
                                            (StreamLatencyMode::UltraLow, "Ultra low-latency"),
                                        ] {
                                            if ui.radio(state.latency == m, lbl).clicked() {
                                                state.latency = m;
                                            }
                                        }
                                        ui.add_space(10.0);
                                        ui.label(RichText::new("Additional settings").size(13.0).strong().color(TEXT_PRIMARY));
                                        ui.checkbox(&mut state.enable_dvr, "Enable DVR");
                                        ui.checkbox(&mut state.enable_auto_start, "Enable auto-start");
                                        ui.checkbox(&mut state.enable_auto_stop, "Enable auto-stop");
                                        ui.checkbox(&mut state.added_delay, "Added delay (30s)");
                                    });
                                });
                            }
                            LiveBottomTab::Analytics => {
                                ui.horizontal(|ui| {
                                    for (lbl, val) in [
                                        ("Concurrent viewers", state.concurrent_viewers.to_string()),
                                        ("Chat rate", format!("{} msgs", state.chat_messages.len())),
                                        ("Likes", state.live_likes.to_string()),
                                        ("Status", state.stream_health.clone()),
                                    ] {
                                        Frame::new()
                                            .fill(STUDIO_BG)
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::same(12))
                                            .show(ui, |ui| {
                                                ui.set_min_width(120.0);
                                                ui.label(RichText::new(lbl).size(11.5).color(TEXT_SECONDARY));
                                                ui.label(RichText::new(val).size(18.0).strong().color(TEXT_PRIMARY));
                                            });
                                    }
                                });
                            }
                            LiveBottomTab::StreamHealth => {
                                ui.label(
                                    RichText::new(if state.is_live {
                                        "● Excellent connection — RTMP ingest active"
                                    } else {
                                        "● Waiting for encoder — paste your Stream URL & Stream key into OBS Studio or FFmpeg to start streaming."
                                    })
                                    .size(13.5)
                                    .color(if state.is_live { GREEN_ACTIVE } else { TEXT_SECONDARY }),
                                );
                            }
                        }
                    });
            });

        // 3. Right Live Chat Panel (1:1 YouTube Studio Live Chat)
        render_live_chat_panel(
            ui,
            chat_w,
            (avail.y - 24.0).max(480.0),
            &state.chat_messages,
            &mut state.chat_draft,
            account,
            images,
            true,
            intents,
        );
    });
}

/// 1:1 YouTube Desktop Live Chat card (reused on both Watch Live Streams and Live Control Room!).
#[allow(clippy::too_many_arguments)]
pub fn render_live_chat_panel(
    ui: &mut Ui,
    width: f32,
    height: f32,
    messages: &[LiveChatMessage],
    draft: &mut String,
    account: Option<&AccountInfo>,
    images: &mut ImageCache,
    is_studio: bool,
    intents: &mut Vec<UiIntent>,
) {
    Frame::new()
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(width);
            ui.set_height(height);

            // Header
            Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Top chat ▾").size(15.0).strong().color(TEXT_PRIMARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("LIVE").size(11.0).strong().color(YT_RED));
                    });
                });
            });
            let (d1, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
            ui.painter().rect_filled(d1, CornerRadius::ZERO, BORDER_SUBTLE);

            // Messages list
            let feed_h = (height - 118.0).max(160.0);
            ScrollArea::vertical()
                .id_salt(if is_studio { "yt_studio_chat_scroll" } else { "yt_watch_chat_scroll" })
                .stick_to_bottom(true)
                .drag_to_scroll(false)
                .max_height(feed_h)
                .show(ui, |ui| {
                    Frame::new().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        if messages.is_empty() {
                            ui.label(RichText::new("Welcome to live chat! Remember to guard your privacy and abide by our community guidelines.").size(12.0).color(TEXT_SECONDARY));
                        } else {
                            for msg in messages {
                                if let Some(ref amt) = msg.superchat_amount {
                                    Frame::new()
                                        .fill(Color32::from_rgb(21, 101, 192))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.set_width(width - 46.0);
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(&msg.author).size(12.5).strong().color(Color32::WHITE));
                                                ui.label(RichText::new(amt).size(12.5).strong().color(Color32::from_rgb(255, 224, 130)));
                                            });
                                            if !msg.text.is_empty() {
                                                ui.add(egui::Label::new(RichText::new(&msg.text).size(12.5).color(Color32::WHITE)).wrap());
                                            }
                                        });
                                } else {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let av = images.get_or_load_row(None, msg.author_avatar_url.as_deref());
                                        let _ = draw_avatar_circle(ui, av.as_ref(), 24.0, &msg.author);
                                        ui.vertical(|ui| {
                                            ui.set_max_width((width - 62.0).max(140.0));
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                                                let name_col = if msg.is_owner {
                                                    Color32::from_rgb(255, 214, 0)
                                                } else if msg.is_moderator {
                                                    YT_BLUE
                                                } else if msg.is_member {
                                                    GREEN_ACTIVE
                                                } else {
                                                    TEXT_SECONDARY
                                                };
                                                ui.label(RichText::new(&msg.author).size(12.5).strong().color(name_col));
                                                ui.label(RichText::new(&msg.text).size(12.5).color(TEXT_PRIMARY));
                                            });
                                        });
                                    });
                                }
                                ui.add_space(8.0);
                            }
                        }
                    });
                });

            let (d2, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
            ui.painter().rect_filled(d2, CornerRadius::ZERO, BORDER_SUBTLE);

            // Bottom Composer ("Chat..." pill + 0/200 + Send)
            Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(width - 24.0);
                ui.horizontal(|ui| {
                    let av = account
                        .and_then(|a| a.avatar_url.as_deref())
                        .and_then(|u| images.get_or_load_row(None, Some(u)));
                    let _ = draw_avatar_circle(
                        ui,
                        av.as_ref(),
                        24.0,
                        account.map(|a| a.name.as_str()).unwrap_or("You"),
                    );
                    let edit_resp = Frame::new()
                        .fill(BG_CHIP)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(draft)
                                    .frame(false)
                                    .char_limit(200)
                                    .desired_width((width - 134.0).max(100.0))
                                    .hint_text("Chat..."),
                            )
                        })
                        .inner;
                    let enter_send = edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can_send = !draft.trim().is_empty();
                    let send_btn = egui::Button::new(
                        RichText::new("➤").size(13.0).color(if can_send { GREEN_OK } else { TEXT_MUTED }),
                    )
                    .fill(Color32::TRANSPARENT);
                    if ui.add_enabled(can_send, send_btn).clicked() || (enter_send && can_send) {
                        let txt = draft.trim().to_string();
                        draft.clear();
                        if is_studio {
                            intents.push(UiIntent::SendStudioLiveChat(txt));
                        } else {
                            intents.push(UiIntent::SendWatchLiveChat(txt));
                        }
                    }
                });
            });
        });
}
