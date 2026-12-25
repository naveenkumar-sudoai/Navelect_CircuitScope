use std::path::{Path, PathBuf};

use circuitscope_core::LoadedProject;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::document::Document;
use crate::scene::SceneMode;
use crate::theme;
use crate::view2d::BoardSide;
use crate::view3d::{View3D, ViewPreset};
use crate::widgets::{accent_button, badge, secondary_button, toggle_button};
use crate::workspace::ViewMode;

pub enum WelcomeStatus<'a> {
    Idle,
    Loading(&'a Path),
    Error { path: &'a Path, message: &'a str },
}

pub enum WelcomeAction {
    OpenFile,
    OpenFolder,
    Retry(PathBuf),
}

pub fn welcome(ui: &mut Ui, status: WelcomeStatus<'_>) -> Option<WelcomeAction> {
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    paint_welcome_backdrop(&painter, rect);

    let content_width = (rect.width() - 88.0).clamp(860.0, 1_240.0);
    let content_left = rect.left() + (rect.width() - content_width) * 0.5;
    let vertical_room = (rect.height() - 500.0).max(0.0);
    let content_top = rect.top() + 34.0 + vertical_room * 0.23;
    let left_width = content_width * 0.55;
    let gap = 44.0_f32;
    let right_width = content_width - left_width - gap;
    let content_height = (rect.height() - content_top + rect.top() - 24.0).max(480.0);

    let mut content = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                pos2(content_left, content_top),
                vec2(content_width, content_height),
            ))
            .layout(Layout::top_down(Align::Min)),
    );

    let mut action = None;
    content.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(
            vec2(left_width, content_height),
            Layout::top_down(Align::Min),
            |ui| {
                action = welcome_copy(ui, left_width, status);
            },
        );
        ui.add_space(gap);
        ui.allocate_ui_with_layout(
            vec2(right_width, content_height),
            Layout::top_down(Align::Min),
            |ui| {
                welcome_art(ui, right_width);
            },
        );
    });
    action
}

fn welcome_copy(ui: &mut Ui, width: f32, status: WelcomeStatus<'_>) -> Option<WelcomeAction> {
    let mut action = None;
    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
    ui.label(
        RichText::new("N A V E L E C T   /   P C B   E N G I N E E R I N G   S T U D I O")
            .font(FontId::new(9.5, theme::family_semibold()))
            .color(theme::ACCENT),
    );

    let (heading, copy, is_idle) = match &status {
        WelcomeStatus::Idle => (
            "Design. Analyze.\nVisualize. Understand.",
            "Open a KiCad project and see the real board — its stackup, copper, pads, vias, nets and components — in one focused engineering workspace.",
            true,
        ),
        WelcomeStatus::Loading(_) => (
            "Reading your board.",
            "Resolving the KiCad project, parsing its board geometry and checking the imported structure.",
            false,
        ),
        WelcomeStatus::Error { .. } => (
            "That project\ncould not be opened.",
            "The board file needs attention before it can be inspected. The details are shown below.",
            false,
        ),
    };

    ui.label(
        RichText::new(heading)
            .font(FontId::new(
                (width * 0.075).clamp(36.0, 52.0),
                theme::family_semibold(),
            ))
            .color(theme::TEXT),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(copy)
            .font(FontId::new(14.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_DIM),
    );
    ui.add_space(10.0);

    match &status {
        WelcomeStatus::Idle => {
            ui.horizontal(|ui| {
                if accent_button(ui, "Open KiCad project")
                    .on_hover_text("Choose a .kicad_pcb or .kicad_pro file")
                    .clicked()
                {
                    action = Some(WelcomeAction::OpenFile);
                }
                if secondary_button(ui, "Open folder")
                    .on_hover_text("Choose a folder containing a KiCad project")
                    .clicked()
                {
                    action = Some(WelcomeAction::OpenFolder);
                }
            });
            ui.label(
                RichText::new(
                    "or drop a board, project file or project folder anywhere in this window",
                )
                .font(FontId::new(11.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
            );
            ui.add_space(14.0);
            let features = [
                (
                    "01",
                    "KiCad-native import",
                    "Reads normal .kicad_pcb geometry directly. KiCad does not need to be running.",
                ),
                (
                    "02",
                    "2D + 3D inspection",
                    "Real layers, pads, tracks, vias, zones and package envelopes share one coordinate system.",
                ),
                (
                    "03",
                    "Evidence first",
                    "Structural findings and provenance are separated from solver results. No invented numbers.",
                ),
            ];
            for (number, title, detail) in features {
                feature_row(ui, number, title, detail);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                badge(ui, "ANALYSIS PREVIEW", theme::ACCENT);
                ui.label(
                    RichText::new(
                        "Import + 2D/3D + thermal/SI + power losses. Full-physics solvers are next.",
                    )
                    .font(FontId::new(10.5, egui::FontFamily::Proportional))
                    .color(theme::TEXT_MUTED),
                );
            });
        }
        WelcomeStatus::Loading(path) => {
            ui.add_space(10.0);
            Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Importing KiCad project")
                                    .font(FontId::new(13.0, theme::family_semibold()))
                                    .color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(path.display().to_string())
                                    .font(FontId::new(10.5, theme::family_mono()))
                                    .color(theme::TEXT_DIM),
                            );
                        });
                    });
                });
        }
        WelcomeStatus::Error { path, message } => {
            ui.add_space(6.0);
            Frame::new()
                .fill(theme::ERROR.gamma_multiply(0.08))
                .stroke(Stroke::new(1.0, theme::ERROR.gamma_multiply(0.4)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(path.display().to_string())
                            .font(FontId::new(10.5, theme::family_mono()))
                            .color(theme::TEXT_DIM),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(*message)
                            .font(FontId::new(12.5, egui::FontFamily::Proportional))
                            .color(theme::TEXT),
                    );
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if accent_button(ui, "Try again").clicked() {
                    action = Some(WelcomeAction::Retry(path.to_path_buf()));
                }
                if secondary_button(ui, "Open another").clicked() {
                    action = Some(WelcomeAction::OpenFile);
                }
                if secondary_button(ui, "Open folder").clicked() {
                    action = Some(WelcomeAction::OpenFolder);
                }
            });
        }
    }
    if is_idle {
        ui.add_space(3.0);
        ui.label(
            RichText::new("Local-first. No account, API key or AI provider is required.")
                .font(FontId::new(10.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    action
}

fn feature_row(ui: &mut Ui, number: &str, title: &str, detail: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.label(
            RichText::new(number)
                .font(FontId::new(10.5, theme::family_mono()))
                .color(theme::ACCENT),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(title)
                    .font(FontId::new(12.5, theme::family_semibold()))
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new(detail)
                    .font(FontId::new(11.2, egui::FontFamily::Proportional))
                    .color(theme::TEXT_MUTED),
            );
        });
    });
}

fn paint_welcome_backdrop(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, theme::APP_BG);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), Color32::from_rgb(5, 9, 14));
    mesh.colored_vertex(rect.right_top(), Color32::from_rgb(7, 13, 20));
    mesh.colored_vertex(rect.right_bottom(), Color32::from_rgb(9, 17, 24));
    mesh.colored_vertex(rect.left_bottom(), Color32::from_rgb(6, 11, 17));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));

    // Sparse instrument grid.
    let step = 32.0;
    let mut x = rect.left() + step * 0.5;
    while x < rect.right() {
        let mut y = rect.top() + step * 0.5;
        while y < rect.bottom() {
            painter.circle_filled(pos2(x, y), 0.75, Color32::from_rgb(19, 32, 45));
            y += step;
        }
        x += step;
    }

    let glow_center = pos2(
        rect.right() - rect.width() * 0.17,
        rect.top() + rect.height() * 0.3,
    );
    for (radius, alpha) in [(360.0, 5.0), (270.0, 8.0), (190.0, 12.0)] {
        painter.circle_filled(
            glow_center,
            radius,
            Color32::from_rgba_unmultiplied(43, 156, 139, alpha as u8),
        );
    }
    painter.line_segment(
        [
            pos2(rect.left() + 44.0, rect.bottom() - 34.0),
            pos2(rect.right() - 44.0, rect.bottom() - 34.0),
        ],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(26, 45, 60, 160)),
    );
}

fn welcome_art(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 390.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let card = rect.shrink2(vec2(3.0, 10.0));

    painter.rect_filled(
        card.translate(vec2(0.0, 10.0)),
        CornerRadius::same(22),
        Color32::from_black_alpha(90),
    );
    painter.rect_filled(card, CornerRadius::same(22), Color32::from_rgb(9, 16, 25));
    painter.rect_stroke(
        card,
        CornerRadius::same(22),
        Stroke::new(1.0, theme::BORDER_STRONG),
        StrokeKind::Inside,
    );

    painter.text(
        card.min + vec2(22.0, 18.0),
        Align2::LEFT_TOP,
        "ILLUSTRATIVE WORKSPACE",
        FontId::new(9.5, theme::family_semibold()),
        theme::TEXT_MUTED,
    );
    painter.text(
        card.min + vec2(22.0, 36.0),
        Align2::LEFT_TOP,
        "A board, in context.",
        FontId::new(19.0, theme::family_semibold()),
        theme::TEXT,
    );

    let board = Rect::from_min_max(card.min + vec2(24.0, 88.0), card.max - vec2(24.0, 48.0));
    painter.rect_filled(
        board.translate(vec2(0.0, 7.0)),
        CornerRadius::same(14),
        Color32::from_black_alpha(120),
    );
    painter.rect_filled(board, CornerRadius::same(14), Color32::from_rgb(11, 44, 39));
    painter.rect_stroke(
        board,
        CornerRadius::same(14),
        Stroke::new(1.0, Color32::from_rgb(36, 89, 76)),
        StrokeKind::Inside,
    );

    // A faint solder-mask grid.
    let grid = 21.0;
    let mut gx = board.left() + 12.0;
    while gx < board.right() - 6.0 {
        let mut gy = board.top() + 12.0;
        while gy < board.bottom() - 6.0 {
            painter.circle_filled(pos2(gx, gy), 0.7, Color32::from_rgb(17, 61, 51));
            gy += grid;
        }
        gx += grid;
    }

    let map = |x: f32, y: f32| -> Pos2 {
        pos2(
            board.left() + board.width() * x,
            board.top() + board.height() * y,
        )
    };
    let trace = |points: Vec<Pos2>, color: Color32, width: f32| {
        painter.add(Shape::line(
            points.clone(),
            Stroke::new(width + 5.0, color.gamma_multiply(0.16)),
        ));
        painter.add(Shape::line(points, Stroke::new(width, color)));
    };

    let copper_soft = Color32::from_rgb(117, 75, 40);
    let copper = Color32::from_rgb(221, 146, 75);
    let accent = Color32::from_rgb(82, 220, 196);
    let passive_glow = Color32::from_rgba_unmultiplied(82, 220, 196, 55);

    trace(
        vec![
            map(0.08, 0.22),
            map(0.26, 0.22),
            map(0.34, 0.30),
            map(0.58, 0.30),
        ],
        copper_soft,
        3.0,
    );
    trace(
        vec![
            map(0.08, 0.42),
            map(0.18, 0.42),
            map(0.30, 0.54),
            map(0.45, 0.54),
        ],
        copper,
        2.5,
    );
    trace(
        vec![
            map(0.63, 0.24),
            map(0.78, 0.24),
            map(0.86, 0.32),
            map(0.86, 0.48),
        ],
        copper,
        2.5,
    );
    trace(
        vec![
            map(0.16, 0.78),
            map(0.34, 0.78),
            map(0.44, 0.68),
            map(0.68, 0.68),
        ],
        copper_soft,
        3.2,
    );
    trace(
        vec![map(0.44, 0.68), map(0.58, 0.80), map(0.80, 0.80)],
        copper,
        2.2,
    );
    trace(
        vec![
            map(0.1, 0.91),
            map(0.24, 0.91),
            map(0.30, 0.86),
            map(0.56, 0.86),
        ],
        accent,
        2.0,
    );
    painter.circle_filled(map(0.28, 0.29), 20.0, passive_glow);
    painter.circle_filled(
        map(0.66, 0.61),
        26.0,
        Color32::from_rgba_unmultiplied(240, 170, 92, 42),
    );

    // Package silhouettes.
    let chip = |center: Pos2, size: Vec2| {
        let rect = Rect::from_center_size(center, size);
        painter.rect_filled(rect, CornerRadius::same(5), Color32::from_rgb(23, 28, 34));
        painter.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0, Color32::from_rgb(62, 71, 80)),
            StrokeKind::Inside,
        );
        let pin_color = Color32::from_rgb(174, 160, 126);
        let pins = ((size.x / 14.0) as usize).clamp(4, 14);
        for index in 0..pins {
            let t = (index as f32 + 0.5) / pins as f32;
            let x = rect.left() + rect.width() * t;
            painter.line_segment(
                [pos2(x, rect.top() - 5.0), pos2(x, rect.top() + 1.0)],
                Stroke::new(1.8, pin_color),
            );
            painter.line_segment(
                [pos2(x, rect.bottom() - 1.0), pos2(x, rect.bottom() + 5.0)],
                Stroke::new(1.8, pin_color),
            );
        }
    };
    chip(map(0.43, 0.42), vec2(100.0, 72.0));
    chip(map(0.73, 0.57), vec2(48.0, 42.0));
    chip(map(0.22, 0.70), vec2(42.0, 30.0));

    // Passive pads and gold-finished vias.
    for (x, y) in [
        (0.08, 0.22),
        (0.08, 0.42),
        (0.63, 0.24),
        (0.86, 0.48),
        (0.16, 0.78),
        (0.80, 0.80),
        (0.1, 0.91),
        (0.56, 0.86),
    ] {
        let center = map(x, y);
        painter.circle_filled(center, 5.6, Color32::from_rgb(232, 187, 107));
        painter.circle_filled(center, 2.2, Color32::from_rgb(13, 22, 27));
    }
    for (x, y) in [(0.51, 0.68), (0.36, 0.78), (0.76, 0.42)] {
        let center = map(x, y);
        painter.circle_filled(center, 5.0, Color32::from_rgb(190, 198, 190));
        painter.circle_filled(center, 2.0, Color32::from_rgb(11, 37, 34));
    }

    // A soft inspection sweep over the board.
    let sweep = vec![
        map(0.56, 0.0),
        map(0.75, 0.0),
        map(0.42, 1.0),
        map(0.23, 1.0),
    ];
    painter.add(Shape::convex_polygon(
        sweep,
        Color32::from_rgba_unmultiplied(82, 220, 196, 10),
        Stroke::NONE,
    ));

    painter.text(
        card.min + vec2(24.0, card.height() - 28.0),
        Align2::LEFT_TOP,
        "Illustrative preview — imported board geometry appears here.",
        FontId::new(10.0, egui::FontFamily::Proportional),
        theme::TEXT_MUTED,
    );
    painter.text(
        card.max - vec2(22.0, 22.0),
        Align2::RIGHT_BOTTOM,
        "2D  ·  3D",
        FontId::new(10.0, theme::family_semibold()),
        theme::ACCENT,
    );
}

pub fn viewer_toolbar(ui: &mut Ui, document: &mut Document, view_mode: ViewMode) {
    ui.spacing_mut().item_spacing.x = 6.0;
    match view_mode {
        ViewMode::TwoD => {
            toolbar_caption(ui, "VIEW");
            if toggle_button(ui, "Top", document.view2d.side == BoardSide::Top)
                .on_hover_text("Top side of the PCB")
                .clicked()
            {
                document.set_side(BoardSide::Top);
            }
            if toggle_button(ui, "Bottom", document.view2d.side == BoardSide::Bottom)
                .on_hover_text("Bottom side, mirrored around the board's X axis")
                .clicked()
            {
                document.set_side(BoardSide::Bottom);
            }
            ui.separator();
            if secondary_button(ui, "Fit").clicked() {
                document.view2d.request_fit();
            }
            if toggle_button(ui, "Measure", document.measure_mode)
                .on_hover_text("Click two points on the board to measure a distance")
                .clicked()
            {
                document.set_measure_mode(!document.measure_mode);
            }
        }
        ViewMode::ThreeD => {
            toolbar_caption(ui, "STRUCTURE");
            if toggle_button(ui, "Board", document.scene_mode == SceneMode::Board)
                .on_hover_text("Assembled board with components and copper")
                .clicked()
            {
                document.set_scene_mode(SceneMode::Board);
            }
            if toggle_button(ui, "Layer stack", document.scene_mode == SceneMode::Stack)
                .on_hover_text("Visible copper layers separated for inspection")
                .clicked()
            {
                document.set_scene_mode(SceneMode::Stack);
            }
            ui.separator();
            toolbar_caption(ui, "CAMERA");
            if toggle_button(ui, "Iso", document.view3d.preset() == Some(ViewPreset::Iso))
                .on_hover_text("Oblique view")
                .clicked()
            {
                document.view3d.set_preset(ViewPreset::Iso);
            }
            if toggle_button(ui, "Top", document.view3d.preset() == Some(ViewPreset::Top))
                .on_hover_text("Look at the top of the board")
                .clicked()
            {
                document.view3d.set_preset(ViewPreset::Top);
            }
            if toggle_button(
                ui,
                "Bottom",
                document.view3d.preset() == Some(ViewPreset::Bottom),
            )
            .on_hover_text("Look at the underside")
            .clicked()
            {
                document.view3d.set_preset(ViewPreset::Bottom);
            }
            if secondary_button(ui, "Fit").clicked() {
                document.view3d.request_fit();
            }
        }
    }

    if let Some(net) = document.highlight_net.clone() {
        ui.separator();
        let chip = ui.add(
            egui::Button::new(
                RichText::new(format!("Net · {net}  ×"))
                    .font(FontId::new(11.0, theme::family_semibold()))
                    .color(theme::ACCENT_BRIGHT),
            )
            .fill(theme::ACCENT_BG)
            .stroke(Stroke::new(1.0, theme::ACCENT_DEEP))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(0.0, 28.0)),
        );
        if chip.on_hover_text("Clear net highlight").clicked() {
            document.clear_selection();
        }
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(
            RichText::new(match view_mode {
                ViewMode::TwoD => "Click to inspect  ·  Scroll to zoom",
                ViewMode::ThreeD => "Click to inspect  ·  Drag to orbit",
            })
            .font(FontId::new(10.5, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
        );
    });
}

fn toolbar_caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(9.0, theme::family_semibold()))
            .color(theme::TEXT_MUTED),
    );
}

pub fn drop_overlay(ctx: &egui::Context, path: Option<&Path>) {
    egui::Area::new(egui::Id::unique("circuitscope.drop.overlay"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgba_unmultiplied(7, 14, 21, 242))
                .stroke(Stroke::new(1.0, theme::ACCENT_DEEP))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(26))
                .show(ui, |ui| {
                    ui.set_min_width(380.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Drop to import")
                                .font(FontId::new(20.0, theme::family_semibold()))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("A .kicad_pcb, .kicad_pro or project folder")
                                .font(FontId::new(12.0, egui::FontFamily::Proportional))
                                .color(theme::TEXT_DIM),
                        );
                        if let Some(path) = path {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(path.display().to_string())
                                    .font(FontId::new(10.5, theme::family_mono()))
                                    .color(theme::ACCENT),
                            );
                        }
                    });
                });
        });
}

pub fn h_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::BORDER);
}

pub fn window_drag_hint_visible(_: &View3D) -> bool {
    false
}

pub fn dataset_summary(project: &LoadedProject) -> String {
    let board = &project.board;
    format!(
        "{} layers · {} parts · {} pads · {} nets",
        board.stats.copper_layers, board.stats.footprints, board.stats.pads, board.stats.nets
    )
}
