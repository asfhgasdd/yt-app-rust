use egui::{
    Color32, Context, CornerRadius, Response, Sense, Stroke, Style, TextureHandle, Ui, Vec2, Visuals,
};

// Exact desktop `youtube.com` dark theme palette
pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 15, 15);      // #0F0F0F
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(15, 15, 15);     // #0F0F0F
pub const BG_SURFACE: Color32 = Color32::from_rgb(33, 33, 33);     // #212121
pub const BG_CHIP: Color32 = Color32::from_rgb(39, 39, 39);        // #272727
pub const BG_CHIP_HOVER: Color32 = Color32::from_rgb(63, 63, 63);  // #3F3F3F
pub const BG_SEARCH: Color32 = Color32::from_rgb(18, 18, 18);      // #121212
pub const BG_SEARCH_BTN: Color32 = Color32::from_rgb(34, 34, 34);  // #222222
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 48, 48);  // #303030
pub const YT_RED: Color32 = Color32::from_rgb(255, 0, 51);         // #FF0033
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 241, 241);// #F1F1F1
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(170, 170, 170);// #AAAAAA
pub const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 113);  // #717171
pub const GREEN_OK: Color32 = Color32::from_rgb(62, 166, 255);     // YouTube blue/accent
pub const GREEN_ACTIVE: Color32 = Color32::from_rgb(43, 166, 64);

pub fn configure_egui(ctx: &Context) {
    let mut defs = egui::FontDefinitions::default();
    for entry in crate::fonts::global_font_vault().entries() {
        defs.font_data
            .insert(entry.name.to_string(), std::sync::Arc::clone(&entry.data));
        defs.families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push(entry.name.to_string());
        defs.families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push(entry.name.to_string());
    }
    ctx.set_fonts(defs);
    let mut style = Style::default();
    let mut v = Visuals::dark();
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.window_fill = BG_CANVAS;
    v.panel_fill = BG_CANVAS;
    v.extreme_bg_color = BG_SEARCH;
    v.faint_bg_color = BG_SURFACE;
    v.code_bg_color = BG_SURFACE;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.selection.bg_fill = Color32::from_rgb(62, 166, 255);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    v.widgets.inactive.bg_fill = BG_CHIP;
    v.widgets.inactive.corner_radius = CornerRadius::same(10);
    v.widgets.hovered.bg_fill = BG_CHIP_HOVER;
    v.widgets.hovered.corner_radius = CornerRadius::same(10);
    v.widgets.active.bg_fill = Color32::from_rgb(80, 80, 80);
    v.widgets.active.corner_radius = CornerRadius::same(10);
    v.window_corner_radius = CornerRadius::same(12);
    style.visuals = v;
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 8.0;
    scroll.handle_min_length = 40.0;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 2.0;
    style.spacing.scroll = scroll;
    ctx.set_style(style);
    // Match native Windows browser scroll distance: winit sends 1.0 per wheel notch
    // (NOT multiplied by SPI_GETWHEELSCROLLLINES), so multiply by Windows' real
    // wheel-scroll-lines setting (~3 * 38px = 114px/notch, exact Firefox/Chrome feel!).
    let scroll_speed = native_windows_wheel_scroll_px();
    ctx.options_mut(|o| {
        o.line_scroll_speed = scroll_speed;
    });
}

fn native_windows_wheel_scroll_px() -> f32 {
    #[cfg(windows)]
    {
        let mut lines: u32 = 3;
        let ok = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETWHEELSCROLLLINES,
                0,
                &mut lines as *mut u32 as *mut core::ffi::c_void,
                0,
            )
        };
        if ok != 0 {
            if lines == u32::MAX {
                return 420.0; // "One screen at a time"
            }
            return (lines.clamp(1, 20) as f32) * 38.0;
        }
    }
    114.0
}

pub fn skeleton_color(ui: &Ui, phase: f32) -> Color32 {
    let t = (ui.ctx().input(|i| i.time) as f32 * 2.2 + phase).sin() * 0.5 + 0.5;
    let c = (30.0 + t * 14.0) as u8;
    Color32::from_rgb(c, c, c)
}

pub fn draw_thumb(
    ui: &mut Ui,
    tex: Option<&TextureHandle>,
    size: Vec2,
    radius: u8,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if let Some(t) = tex {
        egui::Image::new((t.id(), size))
            .corner_radius(CornerRadius::same(radius))
            .paint_at(ui, rect);
    } else {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius), skeleton_color(ui, rect.left() * 0.01));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn draw_avatar_circle(
    ui: &mut Ui,
    tex: Option<&TextureHandle>,
    diameter: f32,
    fallback_initial: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let r = diameter * 0.5;
    if let Some(t) = tex {
        egui::Image::new((t.id(), Vec2::splat(diameter)))
            .corner_radius(CornerRadius::same((r.ceil() as u32).min(255) as u8))
            .paint_at(ui, rect);
    } else {
        let p = ui.painter();
        p.circle_filled(rect.center(), r, Color32::from_rgb(56, 56, 56));
        let ch = fallback_initial
            .chars()
            .next()
            .unwrap_or('Y')
            .to_ascii_uppercase()
            .to_string();
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            ch,
            egui::FontId::proportional(diameter * 0.44),
            Color32::WHITE,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Automatically switches the OS cursor to `PointingHand` whenever the pointer hovers ANY enabled
/// clickable widget in the app (custom-painted buttons, thumbnails, tabs, sliders, clickable labels),
/// while preserving text I-beam, resize cursors, and Default cursor over empty ScrollArea canvas!
pub fn apply_hover_pointer_cursor(ctx: &Context) {
    let cur_icon = ctx.output(|o| o.cursor_icon);
    if cur_icon == egui::CursorIcon::Default {
        // IMPORTANT: collect hovered IDs first so the interaction_snapshot lock is released
        // before calling ctx.read_response(id) (avoiding a reentrant RwLock deadlock).
        let hovered_ids: Vec<egui::Id> =
            ctx.interaction_snapshot(|snap| snap.hovered.iter().copied().collect());
        let hovering_clickable = hovered_ids.into_iter().any(|id| {
            ctx.read_response(id)
                .map(|r| r.sense.senses_click() && r.enabled())
                .unwrap_or(false)
        });
        if hovering_clickable {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    #[test]
    fn pointer_cursor_activates_for_all_clickable_widgets_and_preserves_text_and_default() {
        let ctx = Context::default();
        configure_egui(&ctx);

        let mut text = String::from("hello");
        let mut slider_val = 0.5_f32;
        let run_at = |pt: egui::Pos2, t: f64, txt: &mut String, sv: &mut f32| -> egui::CursorIcon {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(600.0, 400.0),
                )),
                time: Some(t),
                ..Default::default()
            };
            raw.events.push(egui::Event::PointerMoved(pt));
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let _ = draw_thumb(ui, None, egui::vec2(160.0, 90.0), 12);
                        let _ = ui.add(
                            egui::Label::new("Clickable Title").sense(Sense::click()),
                        );
                        let _ = ui.add(egui::TextEdit::singleline(txt).desired_width(180.0));
                        let _ = ui.add(egui::Slider::new(sv, 0.0..=1.0));
                        ui.allocate_space(egui::vec2(500.0, 200.0));
                    });
                });
                apply_hover_pointer_cursor(ctx);
            });
            out.platform_output.cursor_icon
        };

        // Frame 1 primes widget rects; frame 2 verifies exact hover cursor!
        let _ = run_at(egui::pos2(50.0, 40.0), 1.0, &mut text, &mut slider_val);
        assert_eq!(
            run_at(egui::pos2(50.0, 40.0), 2.0, &mut text, &mut slider_val),
            egui::CursorIcon::PointingHand,
            "Hovering thumbnail inside ScrollArea MUST show PointingHand"
        );

        let _ = run_at(egui::pos2(40.0, 112.0), 3.0, &mut text, &mut slider_val);
        assert_eq!(
            run_at(egui::pos2(40.0, 112.0), 4.0, &mut text, &mut slider_val),
            egui::CursorIcon::PointingHand,
            "Hovering clickable label MUST show PointingHand"
        );

        let _ = run_at(egui::pos2(50.0, 140.0), 5.0, &mut text, &mut slider_val);
        assert_eq!(
            run_at(egui::pos2(50.0, 140.0), 6.0, &mut text, &mut slider_val),
            egui::CursorIcon::Text,
            "Hovering TextEdit MUST preserve I-beam Text cursor"
        );

        let _ = run_at(egui::pos2(500.0, 350.0), 7.0, &mut text, &mut slider_val);
        assert_eq!(
            run_at(egui::pos2(500.0, 350.0), 8.0, &mut text, &mut slider_val),
            egui::CursorIcon::Default,
            "Hovering empty ScrollArea canvas MUST stay Default cursor"
        );
    }
}
