#![allow(dead_code)]
use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Home,
    HomeFilled,
    Shorts,
    ShortsFilled,
    Subscriptions,
    SubscriptionsFilled,
    History,
    WatchLater,
    ThumbUp,
    ThumbUpFilled,
    ThumbDown,
    ThumbDownFilled,
    Downloads,
    Trending,
    Gaming,
    Music,
    Settings,
    Search,
    Play,
    Pause,
    Next,
    Prev,
    VolumeHigh,
    VolumeLow,
    VolumeMute,
    Pip,
    Theater,
    Fullscreen,
    FullscreenExit,
    Share,
    MoreVert,
    MoreHoriz,
    Close,
    Trash,
    Account,
    Refresh,
    Sparkles,
    Ghost,
    ChevronRight,
    ChevronLeft,
    ChevronDown,
    ChevronUp,
    ArrowUp,
    ArrowDown,
    Playlist,
    Comment,
    SaveList,
    Bookmark,
    Check,
    Offline,
    Sliders,
    Speed,
    Sort,
    Expand,
    SignOut,
}

/// Authentic YouTube desktop top-left red rounded-rectangle play logo + crisp bold "YouTube" wordmark!
pub fn draw_youtube_logo(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(106.0, 28.0), Sense::click());
    let p = ui.painter();
    let badge = Rect::from_min_size(pos2(rect.left(), rect.center().y - 10.0), vec2(29.0, 20.0));
    p.rect_filled(badge, CornerRadius::same(6), Color32::from_rgb(255, 0, 51));
    let c = badge.center();
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(c.x - 3.4, c.y - 4.8),
            pos2(c.x + 5.6, c.y),
            pos2(c.x - 3.4, c.y + 4.8),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
    let tx = pos2(badge.right() + 5.0, rect.center().y);
    let font = egui::FontId::proportional(18.5);
    // Double-pass crisp bold YouTube wordmark
    p.text(tx, egui::Align2::LEFT_CENTER, "YouTube", font.clone(), Color32::from_rgb(244, 244, 244));
    p.text(pos2(tx.x + 0.45, tx.y), egui::Align2::LEFT_CENTER, "YouTube", font, Color32::from_rgb(244, 244, 244));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    icon_size: f32,
    hit_size: f32,
    color: Color32,
    hover_color: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(hit_size), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().circle_filled(
            rect.center(),
            hit_size * 0.48,
            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
        );
    }
    let col = if resp.hovered() { hover_color } else { color };
    paint_icon(ui.painter(), rect.center(), icon_size, icon, col);
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn paint_icon(p: &Painter, c: Pos2, size: f32, icon: Icon, color: Color32) {
    let s = size * 0.5;
    let st = Stroke::new((size * 0.095).clamp(1.3, 2.2), color);

    match icon {
        Icon::Menu => {
            for dy in [-0.52, 0.0, 0.52] {
                p.line_segment([pos2(c.x - s * 0.72, c.y + s * dy), pos2(c.x + s * 0.72, c.y + s * dy)], st);
            }
        }
        Icon::Home => {
            p.add(egui::Shape::closed_line(
                vec![
                    pos2(c.x, c.y - s * 0.76),
                    pos2(c.x + s * 0.74, c.y - s * 0.06),
                    pos2(c.x + s * 0.52, c.y - s * 0.06),
                    pos2(c.x + s * 0.52, c.y + s * 0.74),
                    pos2(c.x - s * 0.52, c.y + s * 0.74),
                    pos2(c.x - s * 0.52, c.y - s * 0.06),
                    pos2(c.x - s * 0.74, c.y - s * 0.06),
                ],
                st,
            ));
        }
        Icon::HomeFilled => {
            // Authentic solid white desktop YouTube active Home house icon
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x, c.y - s * 0.78),
                    pos2(c.x + s * 0.78, c.y - s * 0.08),
                    pos2(c.x - s * 0.78, c.y - s * 0.08),
                ],
                color,
                Stroke::NONE,
            ));
            p.rect_filled(
                Rect::from_min_max(pos2(c.x - s * 0.56, c.y - s * 0.12), pos2(c.x + s * 0.56, c.y + s * 0.76)),
                CornerRadius::same(1),
                color,
            );
            // Dark door cutout
            p.rect_filled(
                Rect::from_min_max(pos2(c.x - s * 0.18, c.y + s * 0.18), pos2(c.x + s * 0.18, c.y + s * 0.78)),
                CornerRadius::same(1),
                Color32::from_rgb(39, 39, 39),
            );
        }
        Icon::Shorts | Icon::ShortsFilled => {
            // Authentic YouTube Shorts tilted S-capsule icon with centered play triangle!
            let pts = vec![
                pos2(c.x + s * 0.22, c.y - s * 0.80),
                pos2(c.x + s * 0.68, c.y - s * 0.44),
                pos2(c.x + s * 0.42, c.y - s * 0.04),
                pos2(c.x + s * 0.68, c.y + s * 0.16),
                pos2(c.x + s * 0.52, c.y + s * 0.56),
                pos2(c.x - s * 0.22, c.y + s * 0.80),
                pos2(c.x - s * 0.68, c.y + s * 0.44),
                pos2(c.x - s * 0.42, c.y + s * 0.04),
                pos2(c.x - s * 0.68, c.y - s * 0.16),
                pos2(c.x - s * 0.52, c.y - s * 0.56),
            ];
            if icon == Icon::ShortsFilled {
                // Split into two overlapping convex lobes for clean fill in egui
                let top_lobe = vec![
                    pos2(c.x + s * 0.24, c.y - s * 0.80),
                    pos2(c.x + s * 0.66, c.y - s * 0.46),
                    pos2(c.x + s * 0.44, c.y + s * 0.12),
                    pos2(c.x - s * 0.58, c.y + s * 0.06),
                    pos2(c.x - s * 0.54, c.y - s * 0.52),
                ];
                let bot_lobe = vec![
                    pos2(c.x + s * 0.58, c.y - s * 0.06),
                    pos2(c.x + s * 0.54, c.y + s * 0.52),
                    pos2(c.x - s * 0.24, c.y + s * 0.80),
                    pos2(c.x - s * 0.66, c.y + s * 0.46),
                    pos2(c.x - s * 0.44, c.y - s * 0.12),
                ];
                p.add(egui::Shape::convex_polygon(top_lobe, color, Stroke::NONE));
                p.add(egui::Shape::convex_polygon(bot_lobe, color, Stroke::NONE));
                let tri_col = if color == Color32::WHITE || color == Color32::from_rgb(241, 241, 241) {
                    Color32::from_rgb(24, 24, 24)
                } else {
                    Color32::WHITE
                };
                p.add(egui::Shape::convex_polygon(
                    vec![
                        pos2(c.x - s * 0.18, c.y - s * 0.30),
                        pos2(c.x + s * 0.34, c.y),
                        pos2(c.x - s * 0.18, c.y + s * 0.30),
                    ],
                    tri_col,
                    Stroke::NONE,
                ));
            } else {
                p.add(egui::Shape::closed_line(pts, st));
                p.add(egui::Shape::convex_polygon(
                    vec![
                        pos2(c.x - s * 0.18, c.y - s * 0.28),
                        pos2(c.x + s * 0.32, c.y),
                        pos2(c.x - s * 0.18, c.y + s * 0.28),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        Icon::Subscriptions | Icon::SubscriptionsFilled => {
            p.line_segment([pos2(c.x - s * 0.52, c.y - s * 0.74), pos2(c.x + s * 0.52, c.y - s * 0.74)], st);
            p.line_segment([pos2(c.x - s * 0.68, c.y - s * 0.42), pos2(c.x + s * 0.68, c.y - s * 0.42)], st);
            let r = Rect::from_min_max(pos2(c.x - s * 0.78, c.y - s * 0.14), pos2(c.x + s * 0.78, c.y + s * 0.74));
            if icon == Icon::SubscriptionsFilled {
                p.rect_filled(r, CornerRadius::same(2), color);
                p.add(egui::Shape::convex_polygon(
                    vec![
                        pos2(c.x - s * 0.18, c.y + s * 0.08),
                        pos2(c.x + s * 0.32, c.y + s * 0.30),
                        pos2(c.x - s * 0.18, c.y + s * 0.52),
                    ],
                    Color32::from_rgb(24, 24, 24),
                    Stroke::NONE,
                ));
            } else {
                p.rect_stroke(r, CornerRadius::same(2), st, egui::StrokeKind::Middle);
                p.add(egui::Shape::convex_polygon(
                    vec![
                        pos2(c.x - s * 0.18, c.y + s * 0.08),
                        pos2(c.x + s * 0.32, c.y + s * 0.30),
                        pos2(c.x - s * 0.18, c.y + s * 0.52),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        Icon::History | Icon::WatchLater => {
            p.circle_stroke(c, s * 0.72, st);
            p.line_segment([c, pos2(c.x, c.y - s * 0.42)], st);
            p.line_segment([c, pos2(c.x + s * 0.34, c.y + s * 0.20)], st);
        }
        Icon::ThumbUp | Icon::ThumbUpFilled => {
            let cuff = Rect::from_min_max(pos2(c.x - s * 0.74, c.y - s * 0.10), pos2(c.x - s * 0.44, c.y + s * 0.68));
            let hand = vec![
                pos2(c.x - s * 0.34, c.y - s * 0.08),
                pos2(c.x + s * 0.04, c.y - s * 0.74),
                pos2(c.x + s * 0.24, c.y - s * 0.68),
                pos2(c.x + s * 0.18, c.y - s * 0.14),
                pos2(c.x + s * 0.74, c.y - s * 0.14),
                pos2(c.x + s * 0.60, c.y + s * 0.68),
                pos2(c.x - s * 0.34, c.y + s * 0.68),
            ];
            if icon == Icon::ThumbUpFilled {
                p.rect_filled(cuff, CornerRadius::same(1), color);
                p.add(egui::Shape::convex_polygon(hand, color, Stroke::NONE));
            } else {
                p.rect_stroke(cuff, CornerRadius::same(1), st, egui::StrokeKind::Middle);
                p.add(egui::Shape::closed_line(hand, st));
            }
        }
        Icon::ThumbDown | Icon::ThumbDownFilled => {
            let cuff = Rect::from_min_max(pos2(c.x + s * 0.44, c.y - s * 0.68), pos2(c.x + s * 0.74, c.y + s * 0.10));
            let hand = vec![
                pos2(c.x + s * 0.34, c.y + s * 0.08),
                pos2(c.x - s * 0.04, c.y + s * 0.74),
                pos2(c.x - s * 0.24, c.y + s * 0.68),
                pos2(c.x - s * 0.18, c.y + s * 0.14),
                pos2(c.x - s * 0.74, c.y + s * 0.14),
                pos2(c.x - s * 0.60, c.y - s * 0.68),
                pos2(c.x + s * 0.34, c.y - s * 0.68),
            ];
            if icon == Icon::ThumbDownFilled {
                p.rect_filled(cuff, CornerRadius::same(1), color);
                p.add(egui::Shape::convex_polygon(hand, color, Stroke::NONE));
            } else {
                p.rect_stroke(cuff, CornerRadius::same(1), st, egui::StrokeKind::Middle);
                p.add(egui::Shape::closed_line(hand, st));
            }
        }
        Icon::Downloads => {
            p.line_segment([pos2(c.x, c.y - s * 0.72), pos2(c.x, c.y + s * 0.28)], st);
            p.line_segment([pos2(c.x - s * 0.44, c.y - s * 0.10), pos2(c.x, c.y + s * 0.34)], st);
            p.line_segment([pos2(c.x + s * 0.44, c.y - s * 0.10), pos2(c.x, c.y + s * 0.34)], st);
            p.line_segment([pos2(c.x - s * 0.66, c.y + s * 0.68), pos2(c.x + s * 0.66, c.y + s * 0.68)], st);
        }
        Icon::Trending => {
            p.line_segment([pos2(c.x - s * 0.72, c.y + s * 0.44), pos2(c.x - s * 0.12, c.y - s * 0.16)], st);
            p.line_segment([pos2(c.x - s * 0.12, c.y - s * 0.16), pos2(c.x + s * 0.18, c.y + s * 0.14)], st);
            p.line_segment([pos2(c.x + s * 0.18, c.y + s * 0.14), pos2(c.x + s * 0.72, c.y - s * 0.44)], st);
            p.line_segment([pos2(c.x + s * 0.32, c.y - s * 0.44), pos2(c.x + s * 0.72, c.y - s * 0.44)], st);
            p.line_segment([pos2(c.x + s * 0.72, c.y - s * 0.44), pos2(c.x + s * 0.72, c.y - s * 0.04)], st);
        }
        Icon::Gaming => {
            let r = Rect::from_center_size(c, vec2(s * 1.54, s * 1.05));
            p.rect_stroke(r, CornerRadius::same(5), st, egui::StrokeKind::Middle);
            p.line_segment([pos2(c.x - s * 0.44, c.y), pos2(c.x - s * 0.12, c.y)], st);
            p.line_segment([pos2(c.x - s * 0.28, c.y - s * 0.16), pos2(c.x - s * 0.28, c.y + s * 0.16)], st);
            p.circle_filled(pos2(c.x + s * 0.34, c.y - s * 0.12), s * 0.10, color);
            p.circle_filled(pos2(c.x + s * 0.18, c.y + s * 0.12), s * 0.10, color);
        }
        Icon::Music => {
            p.circle_filled(pos2(c.x - s * 0.34, c.y + s * 0.48), s * 0.22, color);
            p.circle_filled(pos2(c.x + s * 0.38, c.y + s * 0.34), s * 0.22, color);
            p.line_segment([pos2(c.x - s * 0.14, c.y + s * 0.46), pos2(c.x - s * 0.14, c.y - s * 0.56)], st);
            p.line_segment([pos2(c.x + s * 0.58, c.y + s * 0.32), pos2(c.x + s * 0.58, c.y - s * 0.70)], st);
            p.line_segment([pos2(c.x - s * 0.14, c.y - s * 0.56), pos2(c.x + s * 0.58, c.y - s * 0.70)], st);
        }
        Icon::Settings => {
            p.circle_stroke(c, s * 0.34, st);
            p.circle_stroke(c, s * 0.68, Stroke::new(st.width * 0.8, color));
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                p.line_segment(
                    [
                        pos2(c.x + a.cos() * s * 0.64, c.y + a.sin() * s * 0.64),
                        pos2(c.x + a.cos() * s * 0.88, c.y + a.sin() * s * 0.88),
                    ],
                    st,
                );
            }
        }
        Icon::Search => {
            let center = pos2(c.x - s * 0.14, c.y - s * 0.14);
            p.circle_stroke(center, s * 0.52, st);
            p.line_segment(
                [pos2(center.x + s * 0.37, center.y + s * 0.37), pos2(c.x + s * 0.74, c.y + s * 0.74)],
                st,
            );
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x - s * 0.44, c.y - s * 0.66),
                    pos2(c.x + s * 0.66, c.y),
                    pos2(c.x - s * 0.44, c.y + s * 0.66),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let w = s * 0.28;
            p.rect_filled(Rect::from_min_max(pos2(c.x - s * 0.46, c.y - s * 0.64), pos2(c.x - s * 0.46 + w, c.y + s * 0.64)), CornerRadius::same(1), color);
            p.rect_filled(Rect::from_min_max(pos2(c.x + s * 0.46 - w, c.y - s * 0.64), pos2(c.x + s * 0.46, c.y + s * 0.64)), CornerRadius::same(1), color);
        }
        Icon::Next => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x - s * 0.62, c.y - s * 0.56),
                    pos2(c.x + s * 0.24, c.y),
                    pos2(c.x - s * 0.62, c.y + s * 0.56),
                ],
                color,
                Stroke::NONE,
            ));
            p.rect_filled(Rect::from_min_max(pos2(c.x + s * 0.36, c.y - s * 0.56), pos2(c.x + s * 0.62, c.y + s * 0.56)), CornerRadius::same(1), color);
        }
        Icon::Prev => {
            p.rect_filled(Rect::from_min_max(pos2(c.x - s * 0.62, c.y - s * 0.56), pos2(c.x - s * 0.36, c.y + s * 0.56)), CornerRadius::same(1), color);
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x + s * 0.62, c.y - s * 0.56),
                    pos2(c.x - s * 0.24, c.y),
                    pos2(c.x + s * 0.62, c.y + s * 0.56),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::VolumeHigh | Icon::VolumeLow | Icon::VolumeMute => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x - s * 0.72, c.y - s * 0.24),
                    pos2(c.x - s * 0.32, c.y - s * 0.24),
                    pos2(c.x + s * 0.08, c.y - s * 0.60),
                    pos2(c.x + s * 0.08, c.y + s * 0.60),
                    pos2(c.x - s * 0.32, c.y + s * 0.24),
                    pos2(c.x - s * 0.72, c.y + s * 0.24),
                ],
                color,
                Stroke::NONE,
            ));
            if icon == Icon::VolumeMute {
                p.line_segment([pos2(c.x + s * 0.26, c.y - s * 0.32), pos2(c.x + s * 0.76, c.y + s * 0.32)], st);
                p.line_segment([pos2(c.x + s * 0.76, c.y - s * 0.32), pos2(c.x + s * 0.26, c.y + s * 0.32)], st);
            } else {
                p.line_segment([pos2(c.x + s * 0.34, c.y - s * 0.28), pos2(c.x + s * 0.34, c.y + s * 0.28)], st);
                if icon == Icon::VolumeHigh {
                    p.line_segment([pos2(c.x + s * 0.64, c.y - s * 0.50), pos2(c.x + s * 0.64, c.y + s * 0.50)], st);
                }
            }
        }
        Icon::Pip => {
            let outer = Rect::from_center_size(c, vec2(s * 1.62, s * 1.24));
            p.rect_stroke(outer, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            let inner = Rect::from_min_max(
                pos2(c.x + s * 0.02, c.y + s * 0.02),
                pos2(outer.right() - s * 0.18, outer.bottom() - s * 0.18),
            );
            p.rect_filled(inner, CornerRadius::same(1), color);
        }
        Icon::Theater => {
            let outer = Rect::from_center_size(c, vec2(s * 1.66, s * 1.12));
            p.rect_stroke(outer, CornerRadius::same(2), st, egui::StrokeKind::Middle);
        }
        Icon::Fullscreen => {
            let a = s * 0.72;
            let b = s * 0.28;
            p.line_segment([pos2(c.x - a, c.y - b), pos2(c.x - a, c.y - a)], st);
            p.line_segment([pos2(c.x - a, c.y - a), pos2(c.x - b, c.y - a)], st);
            p.line_segment([pos2(c.x + b, c.y - a), pos2(c.x + a, c.y - a)], st);
            p.line_segment([pos2(c.x + a, c.y - a), pos2(c.x + a, c.y - b)], st);
            p.line_segment([pos2(c.x - a, c.y + b), pos2(c.x - a, c.y + a)], st);
            p.line_segment([pos2(c.x - a, c.y + a), pos2(c.x - b, c.y + a)], st);
            p.line_segment([pos2(c.x + b, c.y + a), pos2(c.x + a, c.y + a)], st);
            p.line_segment([pos2(c.x + a, c.y + a), pos2(c.x + a, c.y + b)], st);
        }
        Icon::FullscreenExit => {
            let a = s * 0.72;
            let b = s * 0.26;
            p.line_segment([pos2(c.x - a, c.y - b), pos2(c.x - b, c.y - b)], st);
            p.line_segment([pos2(c.x - b, c.y - b), pos2(c.x - b, c.y - a)], st);
            p.line_segment([pos2(c.x + b, c.y - a), pos2(c.x + b, c.y - b)], st);
            p.line_segment([pos2(c.x + b, c.y - b), pos2(c.x + a, c.y - b)], st);
            p.line_segment([pos2(c.x - a, c.y + b), pos2(c.x - b, c.y + b)], st);
            p.line_segment([pos2(c.x - b, c.y + b), pos2(c.x - b, c.y + a)], st);
            p.line_segment([pos2(c.x + b, c.y + a), pos2(c.x + b, c.y + b)], st);
            p.line_segment([pos2(c.x + b, c.y + b), pos2(c.x + a, c.y + b)], st);
        }
        Icon::Share => {
            p.line_segment([pos2(c.x - s * 0.56, c.y + s * 0.56), pos2(c.x - s * 0.10, c.y - s * 0.08)], st);
            p.line_segment([pos2(c.x - s * 0.10, c.y - s * 0.08), pos2(c.x + s * 0.62, c.y - s * 0.08)], st);
            p.line_segment([pos2(c.x + s * 0.26, c.y - s * 0.44), pos2(c.x + s * 0.66, c.y - s * 0.08)], st);
            p.line_segment([pos2(c.x + s * 0.26, c.y + s * 0.28), pos2(c.x + s * 0.66, c.y - s * 0.08)], st);
        }
        Icon::MoreVert => {
            let r = (size * 0.10).clamp(1.3, 2.1);
            p.circle_filled(pos2(c.x, c.y - s * 0.52), r, color);
            p.circle_filled(c, r, color);
            p.circle_filled(pos2(c.x, c.y + s * 0.52), r, color);
        }
        Icon::MoreHoriz => {
            let r = (size * 0.10).clamp(1.3, 2.1);
            p.circle_filled(pos2(c.x - s * 0.52, c.y), r, color);
            p.circle_filled(c, r, color);
            p.circle_filled(pos2(c.x + s * 0.52, c.y), r, color);
        }
        Icon::Close => {
            p.line_segment([pos2(c.x - s * 0.56, c.y - s * 0.56), pos2(c.x + s * 0.56, c.y + s * 0.56)], st);
            p.line_segment([pos2(c.x + s * 0.56, c.y - s * 0.56), pos2(c.x - s * 0.56, c.y + s * 0.56)], st);
        }
        Icon::Trash => {
            p.line_segment([pos2(c.x - s * 0.62, c.y - s * 0.48), pos2(c.x + s * 0.62, c.y - s * 0.48)], st);
            let body = Rect::from_min_max(pos2(c.x - s * 0.44, c.y - s * 0.44), pos2(c.x + s * 0.44, c.y + s * 0.68));
            p.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Middle);
        }
        Icon::Account => {
            p.circle_stroke(c, s * 0.76, st);
            p.circle_stroke(pos2(c.x, c.y - s * 0.16), s * 0.24, st);
            p.line_segment([pos2(c.x - s * 0.42, c.y + s * 0.52), pos2(c.x + s * 0.42, c.y + s * 0.52)], st);
        }
        Icon::Refresh => {
            p.circle_stroke(c, s * 0.64, st);
            p.line_segment([pos2(c.x + s * 0.40, c.y - s * 0.58), pos2(c.x + s * 0.70, c.y - s * 0.28)], st);
        }
        Icon::Sparkles => {
            p.line_segment([pos2(c.x, c.y - s * 0.78), pos2(c.x, c.y + s * 0.78)], st);
            p.line_segment([pos2(c.x - s * 0.78, c.y), pos2(c.x + s * 0.78, c.y)], st);
            p.circle_filled(c, s * 0.22, color);
        }
        Icon::Ghost => {
            p.circle_stroke(c, s * 0.62, st);
            p.circle_filled(pos2(c.x - s * 0.20, c.y - s * 0.08), s * 0.11, color);
            p.circle_filled(pos2(c.x + s * 0.20, c.y - s * 0.08), s * 0.11, color);
        }
        Icon::ChevronRight => {
            p.line_segment([pos2(c.x - s * 0.22, c.y - s * 0.50), pos2(c.x + s * 0.30, c.y)], st);
            p.line_segment([pos2(c.x + s * 0.30, c.y), pos2(c.x - s * 0.22, c.y + s * 0.50)], st);
        }
        Icon::ChevronLeft => {
            p.line_segment([pos2(c.x + s * 0.22, c.y - s * 0.50), pos2(c.x - s * 0.30, c.y)], st);
            p.line_segment([pos2(c.x - s * 0.30, c.y), pos2(c.x + s * 0.22, c.y + s * 0.50)], st);
        }
        Icon::ChevronDown => {
            p.line_segment([pos2(c.x - s * 0.48, c.y - s * 0.22), pos2(c.x, c.y + s * 0.28)], st);
            p.line_segment([pos2(c.x, c.y + s * 0.28), pos2(c.x + s * 0.48, c.y - s * 0.22)], st);
        }
        Icon::ChevronUp => {
            p.line_segment([pos2(c.x - s * 0.48, c.y + s * 0.22), pos2(c.x, c.y - s * 0.28)], st);
            p.line_segment([pos2(c.x, c.y - s * 0.28), pos2(c.x + s * 0.48, c.y + s * 0.22)], st);
        }
        Icon::ArrowUp => {
            p.line_segment([pos2(c.x, c.y + s * 0.62), pos2(c.x, c.y - s * 0.56)], st);
            p.line_segment([pos2(c.x - s * 0.48, c.y - s * 0.08), pos2(c.x, c.y - s * 0.58)], st);
            p.line_segment([pos2(c.x + s * 0.48, c.y - s * 0.08), pos2(c.x, c.y - s * 0.58)], st);
        }
        Icon::ArrowDown => {
            p.line_segment([pos2(c.x, c.y - s * 0.62), pos2(c.x, c.y + s * 0.56)], st);
            p.line_segment([pos2(c.x - s * 0.48, c.y + s * 0.08), pos2(c.x, c.y + s * 0.58)], st);
            p.line_segment([pos2(c.x + s * 0.48, c.y + s * 0.08), pos2(c.x, c.y + s * 0.58)], st);
        }
        Icon::Playlist => {
            p.line_segment([pos2(c.x - s * 0.72, c.y - s * 0.48), pos2(c.x + s * 0.52, c.y - s * 0.48)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y - s * 0.04), pos2(c.x + s * 0.52, c.y - s * 0.04)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y + s * 0.40), pos2(c.x + s * 0.02, c.y + s * 0.40)], st);
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x + s * 0.22, c.y + s * 0.14),
                    pos2(c.x + s * 0.78, c.y + s * 0.44),
                    pos2(c.x + s * 0.22, c.y + s * 0.74),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Comment => {
            let r = Rect::from_min_max(pos2(c.x - s * 0.70, c.y - s * 0.58), pos2(c.x + s * 0.70, c.y + s * 0.34));
            p.rect_stroke(r, CornerRadius::same(3), st, egui::StrokeKind::Middle);
            p.line_segment([pos2(c.x - s * 0.32, c.y + s * 0.34), pos2(c.x - s * 0.50, c.y + s * 0.70)], st);
            p.line_segment([pos2(c.x - s * 0.50, c.y + s * 0.70), pos2(c.x + s * 0.04, c.y + s * 0.34)], st);
        }
        Icon::SaveList => {
            p.line_segment([pos2(c.x - s * 0.72, c.y - s * 0.44), pos2(c.x + s * 0.44, c.y - s * 0.44)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y), pos2(c.x + s * 0.44, c.y)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y + s * 0.44), pos2(c.x, c.y + s * 0.44)], st);
            p.line_segment([pos2(c.x + s * 0.44, c.y + s * 0.14), pos2(c.x + s * 0.44, c.y + s * 0.74)], st);
            p.line_segment([pos2(c.x + s * 0.14, c.y + s * 0.44), pos2(c.x + s * 0.74, c.y + s * 0.44)], st);
        }
        Icon::Check => {
            p.line_segment([pos2(c.x - s * 0.54, c.y + s * 0.04), pos2(c.x - s * 0.14, c.y + s * 0.44)], st);
            p.line_segment([pos2(c.x - s * 0.14, c.y + s * 0.44), pos2(c.x + s * 0.62, c.y - s * 0.46)], st);
        }
        Icon::Offline => {
            p.circle_stroke(c, s * 0.68, st);
            p.line_segment([pos2(c.x - s * 0.50, c.y - s * 0.50), pos2(c.x + s * 0.50, c.y + s * 0.50)], st);
        }
        Icon::Bookmark => {
            p.add(egui::Shape::closed_line(
                vec![
                    pos2(c.x - s * 0.50, c.y - s * 0.74),
                    pos2(c.x + s * 0.50, c.y - s * 0.74),
                    pos2(c.x + s * 0.50, c.y + s * 0.74),
                    pos2(c.x, c.y + s * 0.32),
                    pos2(c.x - s * 0.50, c.y + s * 0.74),
                ],
                st,
            ));
        }
        Icon::Sliders => {
            p.line_segment([pos2(c.x - s * 0.74, c.y - s * 0.38), pos2(c.x + s * 0.74, c.y - s * 0.38)], st);
            p.circle_filled(pos2(c.x - s * 0.24, c.y - s * 0.38), s * 0.20, color);
            p.line_segment([pos2(c.x - s * 0.74, c.y + s * 0.38), pos2(c.x + s * 0.74, c.y + s * 0.38)], st);
            p.circle_filled(pos2(c.x + s * 0.28, c.y + s * 0.38), s * 0.20, color);
        }
        Icon::Speed => {
            p.circle_stroke(c, s * 0.70, st);
            p.line_segment([c, pos2(c.x + s * 0.42, c.y - s * 0.34)], st);
            p.circle_filled(c, s * 0.14, color);
        }
        Icon::Sort => {
            p.line_segment([pos2(c.x - s * 0.72, c.y - s * 0.46), pos2(c.x + s * 0.72, c.y - s * 0.46)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y), pos2(c.x + s * 0.30, c.y)], st);
            p.line_segment([pos2(c.x - s * 0.72, c.y + s * 0.46), pos2(c.x - s * 0.12, c.y + s * 0.46)], st);
        }
        Icon::Expand => {
            p.line_segment([pos2(c.x - s * 0.62, c.y + s * 0.62), pos2(c.x + s * 0.62, c.y - s * 0.62)], st);
            p.line_segment([pos2(c.x + s * 0.10, c.y - s * 0.62), pos2(c.x + s * 0.62, c.y - s * 0.62)], st);
            p.line_segment([pos2(c.x + s * 0.62, c.y - s * 0.62), pos2(c.x + s * 0.62, c.y - s * 0.10)], st);
        }
        Icon::SignOut => {
            p.line_segment([pos2(c.x - s * 0.68, c.y - s * 0.68), pos2(c.x - s * 0.68, c.y + s * 0.68)], st);
            p.line_segment([pos2(c.x - s * 0.68, c.y - s * 0.68), pos2(c.x, c.y - s * 0.68)], st);
            p.line_segment([pos2(c.x - s * 0.68, c.y + s * 0.68), pos2(c.x, c.y + s * 0.68)], st);
            p.line_segment([pos2(c.x - s * 0.18, c.y), pos2(c.x + s * 0.70, c.y)], st);
            p.line_segment([pos2(c.x + s * 0.34, c.y - s * 0.36), pos2(c.x + s * 0.70, c.y)], st);
            p.line_segment([pos2(c.x + s * 0.34, c.y + s * 0.36), pos2(c.x + s * 0.70, c.y)], st);
        }
    }
}
