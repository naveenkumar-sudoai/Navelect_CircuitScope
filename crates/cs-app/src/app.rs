use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use circuitscope_core::validation::item_label;
use circuitscope_core::{ItemRef, LoadedProject};
use circuitscope_kicad::import_project;
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, FontId, Frame, Key, Layout, Margin, Panel,
    RichText, Sense, Stroke, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use crate::analysis::AnalysisMode;
use crate::chrome::{self, WelcomeAction, WelcomeStatus};
use crate::document::Document;
use crate::inspector::{self, InspectorAction};
use crate::scene::SceneMode;
use crate::sidebar;
use crate::theme;
use crate::view2d::BoardSide;
use crate::view3d::ViewPreset;
use crate::widgets::{accent_button, ghost_button, toggle_button};
use crate::workspace::{LeftTab, ViewMode};
use circuitscope_analysis::{CurrentPadOption, current_net_pads, solve_current};

#[derive(Debug, Clone, Default)]
pub struct PowerStartupOptions {
    pub input_voltage_v: Option<f64>,
    pub output_voltage_v: Option<f64>,
    pub output_current_a: Option<f64>,
    pub output_power_w: Option<f64>,
    pub switching_frequency_hz: Option<f64>,
    pub duty_cycle: Option<f64>,
    pub component: Option<String>,
}

impl PowerStartupOptions {
    pub fn is_empty(&self) -> bool {
        self.input_voltage_v.is_none()
            && self.output_voltage_v.is_none()
            && self.output_current_a.is_none()
            && self.output_power_w.is_none()
            && self.switching_frequency_hz.is_none()
            && self.duty_cycle.is_none()
            && self.component.is_none()
    }
}

#[derive(Debug, Clone, Default)]
pub struct CurrentStartupOptions {
    pub net: Option<String>,
    pub source: Option<String>,
    pub sink: Option<String>,
    pub current_a: Option<f64>,
    pub grid_mm: Option<f64>,
    pub solve: bool,
}

impl CurrentStartupOptions {
    pub fn is_empty(&self) -> bool {
        self.net.is_none()
            && self.source.is_none()
            && self.sink.is_none()
            && self.current_a.is_none()
            && self.grid_mm.is_none()
            && !self.solve
    }
}

pub struct LaunchOptions {
    pub project: Option<PathBuf>,
    pub view: ViewMode,
    pub screenshot: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub side: Option<BoardSide>,
    pub scene: Option<SceneMode>,
    pub preset: Option<ViewPreset>,
    pub select: Option<String>,
    pub panel: Option<LeftTab>,
    pub powers: Vec<(String, f64)>,
    pub ambient_c: Option<f64>,
    pub convection_w_m2k: Option<f64>,
    pub grid_mm: Option<f64>,
    pub solve_thermal: bool,
    pub analysis_mode: Option<AnalysisMode>,
    pub analyze_signal: bool,
    pub waveform: Option<PathBuf>,
    pub power_startup: PowerStartupOptions,
    pub current_startup: CurrentStartupOptions,
    pub baseline: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub datasheet: Option<PathBuf>,
    pub coupling_aggressor: Option<String>,
}

enum LoadState {
    Idle,
    Loading { path: PathBuf },
    Error { path: PathBuf, message: String },
}

enum TopBarAction {
    OpenFile,
    OpenFolder,
}

struct Toast {
    message: String,
    color: Color32,
    created_at: f64,
}

struct ScreenshotState {
    path: PathBuf,
    requested: bool,
    ready_frame: Option<u64>,
    wait_frames: u64,
    saved: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

pub struct CircuitScopeApp {
    document: Option<Document>,
    view_mode: ViewMode,
    left_tab: LeftTab,
    left_query: String,
    load_state: LoadState,
    load_rx: Option<Receiver<(PathBuf, Result<LoadedProject, String>)>>,
    dialog_rx: Option<Receiver<Option<PathBuf>>>,
    gpu_3d: bool,
    toast: Option<Toast>,
    screenshot: Option<ScreenshotState>,
    initial_side: Option<BoardSide>,
    initial_scene: Option<SceneMode>,
    initial_preset: Option<ViewPreset>,
    initial_selection: Option<String>,
    initial_tab: Option<LeftTab>,
    initial_powers: Vec<(String, f64)>,
    initial_ambient_c: Option<f64>,
    initial_convection_w_m2k: Option<f64>,
    initial_grid_mm: Option<f64>,
    initial_solve_thermal: bool,
    initial_analysis_mode: Option<AnalysisMode>,
    initial_analyze_signal: bool,
    initial_waveform: Option<PathBuf>,
    initial_power_startup: PowerStartupOptions,
    initial_current_startup: CurrentStartupOptions,
    initial_baseline: Option<PathBuf>,
    initial_report: Option<PathBuf>,
    initial_datasheet: Option<PathBuf>,
    initial_coupling_aggressor: Option<String>,
    initial_display_pending: bool,
    frame_index: u64,
}

impl CircuitScopeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: LaunchOptions) -> Self {
        theme::install(&cc.egui_ctx);
        let gpu_3d = crate::renderer3d::install(cc);
        let screenshot = options.screenshot.map(|path| ScreenshotState {
            path,
            requested: false,
            ready_frame: if options.project.is_none() {
                Some(0)
            } else {
                None
            },
            wait_frames: 40,
            saved: Arc::new(AtomicBool::new(false)),
            error: Arc::new(Mutex::new(None)),
        });
        let initial_display_pending = options.side.is_some()
            || options.scene.is_some()
            || options.preset.is_some()
            || options.select.is_some()
            || options.panel.is_some()
            || !options.powers.is_empty()
            || options.ambient_c.is_some()
            || options.convection_w_m2k.is_some()
            || options.grid_mm.is_some()
            || options.solve_thermal
            || options.analysis_mode.is_some()
            || options.analyze_signal
            || options.waveform.is_some()
            || !options.power_startup.is_empty()
            || !options.current_startup.is_empty()
            || options.baseline.is_some()
            || options.report.is_some()
            || options.datasheet.is_some()
            || options.coupling_aggressor.is_some();
        let mut app = Self {
            document: None,
            view_mode: options.view,
            left_tab: LeftTab::Layers,
            left_query: String::new(),
            load_state: LoadState::Idle,
            load_rx: None,
            dialog_rx: None,
            gpu_3d,
            toast: None,
            screenshot,
            initial_side: options.side,
            initial_scene: options.scene,
            initial_preset: options.preset,
            initial_selection: options.select,
            initial_tab: options.panel,
            initial_powers: options.powers,
            initial_ambient_c: options.ambient_c,
            initial_convection_w_m2k: options.convection_w_m2k,
            initial_grid_mm: options.grid_mm,
            initial_solve_thermal: options.solve_thermal,
            initial_analysis_mode: options.analysis_mode,
            initial_analyze_signal: options.analyze_signal,
            initial_waveform: options.waveform,
            initial_power_startup: options.power_startup,
            initial_current_startup: options.current_startup,
            initial_baseline: options.baseline,
            initial_report: options.report,
            initial_datasheet: options.datasheet,
            initial_coupling_aggressor: options.coupling_aggressor,
            initial_display_pending,
            frame_index: 0,
        };
        if let Some(project) = options.project {
            app.start_load(project, &cc.egui_ctx);
        }
        app
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = self.dialog_rx.take() {
            match receiver.try_recv() {
                Ok(Some(path)) => self.start_load(path, ctx),
                Ok(None) => {}
                Err(TryRecvError::Empty) => {
                    self.dialog_rx = Some(receiver);
                }
                Err(TryRecvError::Disconnected) => {
                    self.set_toast(ctx, "The file dialog did not return a path.", theme::ERROR);
                }
            }
        }
        if let Some(receiver) = self.load_rx.take() {
            match receiver.try_recv() {
                Ok((path, result)) => self.finish_load(path, result, ctx),
                Err(TryRecvError::Empty) => {
                    self.load_rx = Some(receiver);
                }
                Err(TryRecvError::Disconnected) => {
                    let path = match &self.load_state {
                        LoadState::Loading { path } => path.clone(),
                        _ => PathBuf::from("project"),
                    };
                    let message = "The import worker stopped unexpectedly.".to_owned();
                    if self.document.is_some() {
                        self.load_state = LoadState::Idle;
                        self.set_toast(ctx, &message, theme::ERROR);
                    } else {
                        self.load_state = LoadState::Error { path, message };
                    }
                }
            }
        }
    }

    fn open_dialog(&mut self, ctx: &egui::Context, folder: bool) {
        if self.dialog_rx.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.dialog_rx = Some(receiver);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let path = if folder {
                dialog
                    .set_title("Open a KiCad project folder")
                    .pick_folder()
            } else {
                dialog
                    .set_title("Open a KiCad project")
                    .add_filter("KiCad project or board", &["kicad_pro", "kicad_pcb"])
                    .pick_file()
            };
            let _ = sender.send(path);
            ctx.request_repaint();
        });
    }

    fn start_load(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        self.load_rx = Some(receiver);
        self.load_state = LoadState::Loading { path: path.clone() };
        self.toast = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = import_project(&path).map_err(|error| error.to_string());
            let _ = sender.send((path, result));
            ctx.request_repaint();
        });
    }

    fn finish_load(
        &mut self,
        path: PathBuf,
        result: Result<LoadedProject, String>,
        ctx: &egui::Context,
    ) {
        match result {
            Ok(project) => {
                let title = format!("{} — Navelect CircuitScope", project.name);
                let mut document = Document::new(project);
                let mut launch_errors = Vec::new();
                let apply_initial = self.initial_display_pending;
                if apply_initial {
                    if let Some(side) = self.initial_side {
                        document.set_side(side);
                    }
                    if let Some(scene) = self.initial_scene {
                        document.set_scene_mode(scene);
                    }
                    if let Some(preset) = self.initial_preset {
                        document.view3d.set_preset(preset);
                    }
                    if let Some(specification) = self.initial_selection.as_deref() {
                        match resolve_selection(&document.project, specification) {
                            Ok(item) => document.select(Some(item)),
                            Err(message) => launch_errors.push(message),
                        }
                    }
                    if let Some(ambient) = self.initial_ambient_c {
                        document.analysis.thermal_settings.ambient_c = ambient;
                    }
                    if let Some(convection) = self.initial_convection_w_m2k {
                        document.analysis.thermal_settings.convection_w_m2k = convection;
                    }
                    if let Some(grid) = self.initial_grid_mm {
                        document.analysis.thermal_settings.grid_mm = grid;
                    }
                    for (reference, watts) in &self.initial_powers {
                        if let Some(index) = document
                            .project
                            .board
                            .footprints
                            .iter()
                            .position(|footprint| &footprint.reference == reference)
                            && let Some(power) = document.analysis.thermal_powers_w.get_mut(index)
                        {
                            *power = *watts;
                        } else {
                            launch_errors
                                .push(format!("Power source `{reference}` was not found."));
                        }
                    }
                    if self.initial_solve_thermal {
                        document.solve_thermal_analysis();
                    }
                    if let Some(mode) = self.initial_analysis_mode {
                        document.analysis.mode = mode;
                    }
                    if self.initial_analyze_signal {
                        document.analysis.mode = AnalysisMode::SignalIntegrity;
                        document.run_signal_analysis();
                    }
                    if let Some(path) = self.initial_waveform.clone() {
                        document.analysis.mode = AnalysisMode::Power;
                        if let Err(error) = document.analysis.power.load_waveform(&path) {
                            launch_errors.push(format!(
                                "Waveform `{}` could not be loaded: {error}",
                                path.display()
                            ));
                        }
                    }
                    if !self.initial_power_startup.is_empty() {
                        launch_errors.extend(apply_power_startup(
                            &mut document,
                            &self.initial_power_startup,
                        ));
                    }
                    if !self.initial_current_startup.is_empty() {
                        launch_errors.extend(apply_current_startup(
                            &mut document,
                            &self.initial_current_startup,
                        ));
                    }
                    if let Some(path) = self.initial_baseline.clone() {
                        if let Err(error) = document
                            .analysis
                            .revision
                            .load_baseline_blocking(&document.project.board, path)
                        {
                            launch_errors.push(error);
                        }
                        if self.initial_analysis_mode.is_none() {
                            document.analysis.mode = AnalysisMode::RevisionLab;
                        }
                    }
                    if let Some(path) = self.initial_datasheet.clone() {
                        let reference = match &document.selected {
                            Some(ItemRef::Footprint(index) | ItemRef::Pad(index, _)) => document
                                .project
                                .board
                                .footprints
                                .get(*index)
                                .map(|footprint| footprint.reference.clone()),
                            _ => document.analysis.power.selected_component.clone(),
                        }
                        .unwrap_or_else(|| "board".to_owned());
                        document.analysis.power.selected_component = Some(reference.clone());
                        if let Err(error) =
                            document.analysis.datasheet.load_blocking(&reference, path)
                        {
                            launch_errors.push(error);
                        }
                        if self.initial_analysis_mode.is_none() {
                            document.analysis.mode = AnalysisMode::Power;
                        }
                    }
                    if let Some(aggressor) = self.initial_coupling_aggressor.clone() {
                        document.analysis.si.coupling_aggressor = Some(aggressor);
                        if let Err(error) = document.run_signal_coupling_analysis() {
                            launch_errors.push(error);
                        }
                        if self.initial_analysis_mode.is_none() {
                            document.analysis.mode = AnalysisMode::SignalIntegrity;
                        }
                    }
                    if let Some(path) = self.initial_report.clone() {
                        let report = crate::report::render_markdown(
                            &document.project.board,
                            &document.analysis,
                        );
                        if let Err(error) = crate::report::write_markdown(&path, &report) {
                            launch_errors.push(error);
                        }
                    }
                    self.initial_display_pending = false;
                }
                if apply_initial {
                    let analysis_flags = !self.initial_powers.is_empty()
                        || self.initial_ambient_c.is_some()
                        || self.initial_convection_w_m2k.is_some()
                        || self.initial_grid_mm.is_some()
                        || self.initial_solve_thermal
                        || self.initial_analysis_mode.is_some()
                        || self.initial_analyze_signal
                        || self.initial_waveform.is_some()
                        || !self.initial_power_startup.is_empty()
                        || self.initial_coupling_aggressor.is_some();
                    self.left_tab = self.initial_tab.unwrap_or(if analysis_flags {
                        LeftTab::Analysis
                    } else {
                        LeftTab::Layers
                    });
                } else {
                    self.left_tab = LeftTab::Layers;
                }
                self.document = Some(document);
                self.left_query.clear();
                self.load_state = LoadState::Idle;
                self.toast = None;
                if let Some(screenshot) = &mut self.screenshot {
                    screenshot.ready_frame = Some(self.frame_index);
                    screenshot.requested = false;
                }
                ctx.send_viewport_cmd(ViewportCommand::Title(title));
                if !launch_errors.is_empty() {
                    self.set_toast(ctx, &launch_errors.join(" "), theme::ERROR);
                }
            }
            Err(message) => {
                if self.document.is_some() {
                    self.load_state = LoadState::Idle;
                    self.set_toast(ctx, &message, theme::ERROR);
                } else {
                    self.load_state = LoadState::Error {
                        path,
                        message: message.clone(),
                    };
                    if let Some(screenshot) = &mut self.screenshot {
                        screenshot.ready_frame = Some(self.frame_index);
                        screenshot.requested = false;
                    }
                }
            }
        }
    }

    fn set_toast(&mut self, ctx: &egui::Context, message: &str, color: Color32) {
        self.toast = Some(Toast {
            message: message.to_owned(),
            color,
            created_at: ctx.input(|input| input.time),
        });
        ctx.request_repaint();
    }

    fn set_view_mode(&mut self, mode: ViewMode) {
        if self.view_mode != mode {
            self.view_mode = mode;
            if mode == ViewMode::ThreeD
                && let Some(document) = &mut self.document
            {
                document.set_measure_mode(false);
            }
        }
    }

    fn top_bar_ui(&mut self, ui: &mut Ui) -> Option<TopBarAction> {
        let mut action = None;
        let project_info = self.document.as_ref().map(|document| {
            (
                truncate(&document.project.name, 34),
                chrome::dataset_summary(&document.project),
                document.project.board.source.format_version.clone(),
            )
        });
        let loading = matches!(self.load_state, LoadState::Loading { .. });
        ui.horizontal_centered(|ui| {
            crate::widgets::brand(ui);
            if let Some((name, summary, format)) = &project_info {
                ui.add_space(16.0);
                let (divider, _) = ui.allocate_exact_size(vec2(1.0, 26.0), Sense::hover());
                ui.painter().rect_filled(divider, 0.0, theme::BORDER);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = -1.0;
                    ui.label(
                        RichText::new(name)
                            .font(FontId::new(13.0, theme::family_semibold()))
                            .color(theme::TEXT),
                    );
                    let format = format
                        .as_deref()
                        .map(|version| format!("KiCad {version}  ·  "))
                        .unwrap_or_else(|| "KiCad  ·  ".to_owned());
                    ui.label(
                        RichText::new(format!("{format}{summary}"))
                            .font(FontId::new(10.0, egui::FontFamily::Proportional))
                            .color(theme::TEXT_MUTED),
                    );
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(ui, "Open project").clicked() {
                    action = Some(TopBarAction::OpenFile);
                }
                if ghost_button(ui, "Folder").clicked() {
                    action = Some(TopBarAction::OpenFolder);
                }
                ui.add_space(4.0);
                if self.document.is_some() {
                    if toggle_button(ui, "3D", self.view_mode == ViewMode::ThreeD).clicked() {
                        self.set_view_mode(ViewMode::ThreeD);
                    }
                    if toggle_button(ui, "2D", self.view_mode == ViewMode::TwoD).clicked() {
                        self.set_view_mode(ViewMode::TwoD);
                    }
                }
                if loading {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("IMPORTING")
                            .font(FontId::new(9.0, theme::family_semibold()))
                            .color(theme::ACCENT),
                    );
                    ui.spinner();
                }
            });
        });
        action
    }

    fn central_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) -> Option<WelcomeAction> {
        if self.document.is_none() {
            let status = match &self.load_state {
                LoadState::Idle => WelcomeStatus::Idle,
                LoadState::Loading { path } => WelcomeStatus::Loading(path),
                LoadState::Error { path, message } => WelcomeStatus::Error { path, message },
            };
            return chrome::welcome(ui, status);
        }

        let view_mode = self.view_mode;
        let gpu_3d = self.gpu_3d;
        let mut welcome_action = None;
        if let Some(document) = self.document.as_mut() {
            let full = ui.available_rect_before_wrap();
            let toolbar_rect = egui::Rect::from_min_size(full.min, vec2(full.width(), 46.0));
            let canvas_rect = egui::Rect::from_min_max(
                pos2(full.left(), toolbar_rect.bottom()),
                full.right_bottom(),
            );
            let painter = ui.painter_at(full);
            painter.rect_filled(toolbar_rect, 0.0, theme::PANEL);
            painter.line_segment(
                [toolbar_rect.left_bottom(), toolbar_rect.right_bottom()],
                Stroke::new(1.0, theme::BORDER),
            );
            let toolbar_inner = toolbar_rect.shrink2(vec2(14.0, 0.0));
            let mut toolbar_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(toolbar_inner)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            chrome::viewer_toolbar(&mut toolbar_ui, document, view_mode);

            match view_mode {
                ViewMode::TwoD => {
                    crate::view2d::show(ui, canvas_rect, document);
                }
                ViewMode::ThreeD => {
                    crate::view3d::show(ui, canvas_rect, document, gpu_3d);
                }
            }
        }
        let _ = ctx;
        welcome_action.take()
    }

    fn apply_inspector_action(&mut self, action: InspectorAction) {
        let Some(document) = &mut self.document else {
            return;
        };
        match action {
            InspectorAction::Select(item) => document.select(Some(item)),
            InspectorAction::ClearSelection => document.clear_selection(),
            InspectorAction::Fit => document.request_fit(),
        }
    }

    fn draw_status(&self, ctx: &egui::Context, rect: egui::Rect) {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("circuitscope.status.paint"),
        ));
        painter.line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, theme::BORDER),
        );
        let center_y = rect.center().y;
        let left_x = rect.left() + 14.0;
        let right_x = rect.right() - 14.0;

        let (indicator, left_label) = match &self.load_state {
            LoadState::Loading { path } => {
                (theme::WARNING, format!("Importing {}…", display_name(path)))
            }
            LoadState::Error { path, .. } => (
                theme::ERROR,
                format!("Import failed — {}", display_name(path)),
            ),
            _ => {
                if let Some(document) = &self.document {
                    let label = document
                        .selected
                        .as_ref()
                        .map(|item| item_label(&document.project.board, item))
                        .unwrap_or_else(|| "Board overview".to_owned());
                    (theme::ACCENT, label)
                } else {
                    (
                        theme::SUCCESS,
                        "Ready — open a KiCad project to begin".to_owned(),
                    )
                }
            }
        };

        painter.circle_filled(pos2(left_x + 3.0, center_y), 3.0, indicator);
        painter.text(
            pos2(left_x + 14.0, center_y),
            Align2::LEFT_CENTER,
            truncate(&left_label, 72),
            FontId::new(10.2, theme::regular(10.2).family),
            theme::TEXT_DIM,
        );

        let mut right_label = String::new();
        if let Some(document) = &self.document {
            let point = match self.view_mode {
                ViewMode::TwoD => document.view2d.cursor_world,
                ViewMode::ThreeD => document.view3d.cursor_world,
            };
            right_label = if let Some(point) = point {
                format!("X {:.3}   Y {:.3} mm", point.x, point.y)
            } else {
                "Cursor off board".to_owned()
            };
            match self.view_mode {
                ViewMode::TwoD => {
                    right_label.push_str(&format!("   ·   {:.1} px/mm", document.view2d.zoom));
                }
                ViewMode::ThreeD => {
                    right_label.push_str("   ·   3D");
                }
            }
            if let Some(result) = document.analysis.visible_thermal()
                && let Some(point) = point
                && let Some(temperature) = result.temperature_at(point)
            {
                right_label.push_str(&format!("   ·   T {temperature:.1} °C"));
            }
            if document.measure_mode
                && let Some(length) = document.measurement.length_mm()
            {
                right_label.push_str(&format!("   ·   Δ {length:.2} mm"));
            }
        }
        painter.text(
            pos2(right_x, center_y),
            Align2::RIGHT_CENTER,
            right_label,
            FontId::new(10.2, theme::family_mono()),
            theme::TEXT_DIM,
        );
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        if let Some(toast) = &self.toast {
            if now - toast.created_at > 7.0 {
                self.toast = None;
            } else {
                egui::Area::new(egui::Id::unique("circuitscope.toast"))
                    .order(egui::Order::Foreground)
                    .anchor(Align2::RIGHT_TOP, vec2(-18.0, 68.0))
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(17, 23, 31, 246))
                            .stroke(Stroke::new(1.0, toast.color.gamma_multiply(0.5)))
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_max_width(460.0);
                                ui.horizontal(|ui| {
                                    crate::widgets::dot(ui, toast.color, 10.0);
                                    ui.label(
                                        RichText::new(&toast.message)
                                            .font(FontId::new(11.2, egui::FontFamily::Proportional))
                                            .color(theme::TEXT),
                                    );
                                });
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn finish_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.screenshot else {
            return;
        };
        if shot.saved.load(Ordering::SeqCst) {
            if let Some(error) = shot.error.lock().ok().and_then(|error| error.clone()) {
                log::error!("screenshot failed: {error}");
                eprintln!("screenshot failed: {error}");
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
        if let Some(ready_frame) = shot.ready_frame
            && self.frame_index >= ready_frame + shot.wait_frames
            && !shot.requested
        {
            shot.requested = true;
            let path = shot.path.clone();
            let saved = Arc::clone(&shot.saved);
            let error = Arc::clone(&shot.error);
            let callback_ctx = ctx.clone();
            ctx.request_screenshot(move |image| {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                let size = image.resolution();
                let mut bytes = Vec::with_capacity(size[0] * size[1] * 4);
                for pixel in image.pixels() {
                    bytes.extend_from_slice(&pixel.to_array());
                }
                let result = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, bytes)
                    .ok_or_else(|| "screenshot buffer size mismatch".to_owned())
                    .and_then(|image| image.save(&path).map_err(|error| error.to_string()));
                if let Err(message) = result
                    && let Ok(mut slot) = error.lock()
                {
                    *slot = Some(message);
                }
                saved.store(true, Ordering::SeqCst);
                callback_ctx.request_repaint();
            });
        }
    }
}

impl eframe::App for CircuitScopeApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        self.poll_background(ctx);

        let hovered_drop = ctx.input(|input| {
            input
                .raw
                .hovered_files
                .first()
                .and_then(|file| file.path.clone())
        });
        let dropped_paths: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if let Some(path) = choose_drop_path(&dropped_paths) {
            self.start_load(path, ctx);
        }

        if ctx.egui_wants_keyboard_input() {
            let open = ctx.input(|input| input.modifiers.command && input.key_pressed(Key::O));
            if open {
                self.open_dialog(ctx, false);
            }
        } else {
            let (open, open_folder, escape, fit, two_d, three_d, measure) = ctx.input(|input| {
                (
                    input.modifiers.command && input.key_pressed(Key::O),
                    input.modifiers.command && input.modifiers.shift && input.key_pressed(Key::O),
                    input.key_pressed(Key::Escape),
                    input.key_pressed(Key::F),
                    input.key_pressed(Key::Num1),
                    input.key_pressed(Key::Num2),
                    input.key_pressed(Key::M),
                )
            });
            if open {
                self.open_dialog(ctx, false);
            }
            if open_folder {
                self.open_dialog(ctx, true);
            }
            if two_d {
                self.set_view_mode(ViewMode::TwoD);
            }
            if three_d {
                self.set_view_mode(ViewMode::ThreeD);
            }
            if fit && let Some(document) = &mut self.document {
                document.request_fit();
            }
            if measure
                && self.view_mode == ViewMode::TwoD
                && let Some(document) = &mut self.document
            {
                document.set_measure_mode(!document.measure_mode);
            }
            if escape && let Some(document) = &mut self.document {
                if document.measure_mode {
                    document.set_measure_mode(false);
                } else {
                    document.clear_selection();
                }
            }
        }

        let mut top_action = None;
        let top_frame = Frame::new().fill(theme::PANEL).inner_margin(Margin {
            left: 18,
            right: 18,
            top: 8,
            bottom: 0,
        });
        Panel::top("circuitscope.top")
            .exact_size(64.0)
            .frame(top_frame)
            .show(ui, |ui| {
                top_action = self.top_bar_ui(ui);
            });
        if let Some(action) = top_action {
            match action {
                TopBarAction::OpenFile => self.open_dialog(ctx, false),
                TopBarAction::OpenFolder => self.open_dialog(ctx, true),
            }
        }

        let status_frame = Frame::new().fill(theme::PANEL);
        let status_rect = Panel::bottom("circuitscope.status")
            .exact_size(28.0)
            .resizable(false)
            .frame(status_frame)
            .show(ui, |_| {})
            .response
            .rect;

        let mut welcome_action = None;
        if self.document.is_some() {
            let mut inspector_action = None;

            let left_frame = Frame::new()
                .fill(theme::PANEL)
                .inner_margin(Margin::symmetric(14, 0));
            Panel::left("circuitscope.navigator")
                .resizable(true)
                .default_size(292.0)
                .size_range(260.0..=430.0)
                .frame(left_frame)
                .show(ui, |ui| {
                    if let Some(document) = self.document.as_mut() {
                        let view_mode = self.view_mode;
                        sidebar::show(
                            ui,
                            document,
                            view_mode,
                            &mut self.left_tab,
                            &mut self.left_query,
                        );
                    }
                });

            let right_frame = Frame::new()
                .fill(theme::PANEL)
                .inner_margin(Margin::symmetric(14, 0));
            Panel::right("circuitscope.inspector")
                .resizable(true)
                .default_size(338.0)
                .size_range(300.0..=480.0)
                .frame(right_frame)
                .show(ui, |ui| {
                    if let Some(document) = self.document.as_ref() {
                        inspector_action = inspector::show(ui, document);
                    }
                });
            if let Some(action) = inspector_action {
                self.apply_inspector_action(action);
            }

            CentralPanel::default()
                .frame(Frame::new().fill(theme::APP_BG))
                .show(ui, |ui| {
                    welcome_action = self.central_ui(ui, ctx);
                });
        } else {
            CentralPanel::default()
                .frame(Frame::new().fill(theme::APP_BG))
                .show(ui, |ui| {
                    welcome_action = self.central_ui(ui, ctx);
                });
        }

        if let Some(action) = welcome_action {
            match action {
                WelcomeAction::OpenFile => self.open_dialog(ctx, false),
                WelcomeAction::OpenFolder => self.open_dialog(ctx, true),
                WelcomeAction::Retry(path) => self.start_load(path, ctx),
            }
        }

        self.draw_status(ctx, status_rect);
        if let Some(path) = &hovered_drop {
            chrome::drop_overlay(ctx, Some(path));
        }
        self.draw_toast(ctx);
        self.finish_screenshot(ctx);
        self.frame_index += 1;
    }
}

fn apply_power_startup(document: &mut Document, startup: &PowerStartupOptions) -> Vec<String> {
    let mut errors = Vec::new();
    if startup.is_empty() {
        return errors;
    }
    document.analysis.mode = AnalysisMode::Power;
    let profile = &mut document.analysis.power.profiles[0];
    profile.input_voltage_v = startup.input_voltage_v;
    profile.output_voltage_v = startup.output_voltage_v;
    profile.output_current_a = startup.output_current_a;
    profile.output_power_w = startup.output_power_w;
    profile.switching_frequency_hz = startup.switching_frequency_hz;
    profile.duty_cycle = startup.duty_cycle;
    if let Some(component) = startup.component.as_deref() {
        let reference = component.trim().to_ascii_uppercase();
        if document
            .analysis
            .power
            .inventory
            .component(&reference)
            .is_some()
        {
            document.analysis.power.selected_component = Some(reference);
        } else {
            errors.push(format!(
                "Power component `{component}` was not found in the project inventory."
            ));
        }
    }
    errors
}

fn apply_current_startup(document: &mut Document, startup: &CurrentStartupOptions) -> Vec<String> {
    let mut errors = Vec::new();
    if startup.is_empty() {
        return errors;
    }
    document.analysis.mode = AnalysisMode::PowerIntegrity;
    let board = &document.project.board;
    let pi = &mut document.analysis.pi;
    let Some(net) = startup.net.as_deref() else {
        errors.push("Current-distribution options require --current-net <NET>.".to_owned());
        return errors;
    };
    if !board.nets.contains_key(net) {
        errors.push(format!(
            "Current-analysis net `{net}` was not found in the board."
        ));
        return errors;
    }
    pi.set_net(board, net);
    let mut input_error = false;
    if let Some(current_a) = startup.current_a {
        if current_a.is_finite() && current_a > 0.0 {
            pi.current_a = current_a;
        } else {
            errors.push("Current must be finite and greater than zero.".to_owned());
            input_error = true;
        }
    }
    if let Some(grid_mm) = startup.grid_mm {
        if grid_mm.is_finite() && grid_mm > 0.0 {
            pi.settings.grid_mm = grid_mm;
        } else {
            errors.push("Current-distribution grid must be greater than zero.".to_owned());
            input_error = true;
        }
    }
    let pads = current_net_pads(board, net);
    let mut set_source = startup.source.is_some();
    let mut set_sink = startup.sink.is_some();
    if let Some(spec) = startup.source.as_deref() {
        match startup_pad_option(&pads, spec) {
            Ok(pad) => pi.source = Some(pad),
            Err(error) => {
                errors.push(error);
                set_source = false;
                input_error = true;
            }
        }
    }
    if let Some(spec) = startup.sink.as_deref() {
        match startup_pad_option(&pads, spec) {
            Ok(pad) => pi.sink = Some(pad),
            Err(error) => {
                errors.push(error);
                set_sink = false;
                input_error = true;
            }
        }
    }
    if set_source && !set_sink && pi.sink.as_ref() == pi.source.as_ref() {
        pi.sink = pi
            .source
            .as_ref()
            .and_then(|source| alternative_pad(&pads, source));
    }
    if set_sink && !set_source && pi.source.as_ref() == pi.sink.as_ref() {
        pi.source = pi
            .sink
            .as_ref()
            .and_then(|sink| alternative_pad(&pads, sink));
    }
    if startup.solve && !input_error {
        match pi.request() {
            Ok(request) => match solve_current(board, &request) {
                Ok(result) => pi.apply_result(result),
                Err(error) => {
                    let error = error.to_string();
                    pi.error = Some(error.clone());
                    errors.push(error);
                }
            },
            Err(error) => {
                pi.error = Some(error.clone());
                errors.push(error);
            }
        }
    }
    errors
}

fn startup_pad_option(
    pads: &[CurrentPadOption],
    specification: &str,
) -> Result<CurrentPadOption, String> {
    let specification = specification.trim();
    let (reference, pad) = match specification.split_once(':') {
        Some((reference, pad)) => (reference.trim(), Some(pad.trim())),
        None => (specification, None),
    };
    if reference.is_empty() {
        return Err("Current terminal must be REF:PAD or REF.".to_owned());
    }
    let matches = pads
        .iter()
        .filter(|candidate| {
            candidate.reference.eq_ignore_ascii_case(reference)
                && pad.is_none_or(|pad| candidate.pad == pad)
        })
        .cloned()
        .collect::<Vec<_>>();
    match matches.len() {
        0 => Err(format!(
            "Current terminal `{specification}` was not found on the selected net."
        )),
        1 => Ok(matches.into_iter().next().unwrap()),
        _ => Err(format!(
            "Current terminal `{specification}` matches multiple pads; use REF:PAD."
        )),
    }
}

fn alternative_pad(
    pads: &[CurrentPadOption],
    selected: &CurrentPadOption,
) -> Option<CurrentPadOption> {
    pads.iter()
        .find(|pad| {
            pad.footprint_index != selected.footprint_index || pad.pad_index != selected.pad_index
        })
        .cloned()
}

fn choose_drop_path(paths: &[PathBuf]) -> Option<PathBuf> {
    if paths.is_empty() {
        return None;
    }
    for extension in ["kicad_pro", "kicad_pcb"] {
        if let Some(path) = paths.iter().find(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(extension))
        }) {
            return Some(path.clone());
        }
    }
    Some(paths[0].clone())
}

fn resolve_selection(project: &LoadedProject, specification: &str) -> Result<ItemRef, String> {
    let board = &project.board;
    let specification = specification.trim();
    if specification.is_empty() {
        return Err("A selection specification was empty.".to_owned());
    }
    if let Some(name) = specification.strip_prefix("net:") {
        return if board.nets.contains_key(name) {
            Ok(ItemRef::Net(name.to_owned()))
        } else {
            Err(format!("Net `{name}` was not found in the imported board."))
        };
    }
    if let Some(name) = specification.strip_prefix("layer:") {
        return if board.layer(name).is_some() {
            Ok(ItemRef::Layer(name.to_owned()))
        } else {
            Err(format!(
                "Layer `{name}` was not found in the imported board."
            ))
        };
    }
    if let Some(rest) = specification.strip_prefix("ref:") {
        return find_reference(board, rest);
    }
    if let Some(rest) = specification.strip_prefix("component:") {
        return find_reference(board, rest);
    }
    if let Some(rest) = specification.strip_prefix("pad:") {
        let Some((reference, number)) = rest.rsplit_once(':') else {
            return Err("Pad selection uses `pad:<reference>:<pad number>`.".to_owned());
        };
        for (footprint_index, footprint) in board.footprints.iter().enumerate() {
            if footprint.reference == reference
                && let Some(pad_index) = footprint.pads.iter().position(|pad| pad.number == number)
            {
                return Ok(ItemRef::Pad(footprint_index, pad_index));
            }
        }
        return Err(format!(
            "Pad `{number}` of component `{reference}` was not found."
        ));
    }
    if let Some(rest) = specification.strip_prefix("track:") {
        let Some(index) = parse_one_based(rest) else {
            return Err("Track selection uses `track:<1-based index>`.".to_owned());
        };
        return if index < board.tracks.len() {
            Ok(ItemRef::Track(index))
        } else {
            Err(format!(
                "Track {} was not found; the board has {} tracks.",
                index + 1,
                board.tracks.len()
            ))
        };
    }
    if let Some(rest) = specification.strip_prefix("via:") {
        let Some(index) = parse_one_based(rest) else {
            return Err("Via selection uses `via:<1-based index>`.".to_owned());
        };
        return if index < board.vias.len() {
            Ok(ItemRef::Via(index))
        } else {
            Err(format!(
                "Via {} was not found; the board has {} vias.",
                index + 1,
                board.vias.len()
            ))
        };
    }
    if let Some(rest) = specification.strip_prefix("zone:") {
        let Some(index) = parse_one_based(rest) else {
            return Err("Zone selection uses `zone:<1-based index>`.".to_owned());
        };
        return if index < board.zones.len() {
            Ok(ItemRef::Zone(index))
        } else {
            Err(format!(
                "Zone {} was not found; the board has {} zones.",
                index + 1,
                board.zones.len()
            ))
        };
    }
    if let Some(rest) = specification.strip_prefix("footprint:") {
        let Some(index) = parse_one_based(rest) else {
            return Err("Footprint selection uses `footprint:<1-based index>`.".to_owned());
        };
        return if index < board.footprints.len() {
            Ok(ItemRef::Footprint(index))
        } else {
            Err(format!(
                "Footprint {} was not found; the board has {} footprints.",
                index + 1,
                board.footprints.len()
            ))
        };
    }

    // A bare component reference is the common case. For convenience a bare
    // net name works too, after the reference lookup.
    if let Ok(item) = find_reference(board, specification) {
        return Ok(item);
    }
    if board.nets.contains_key(specification) {
        return Ok(ItemRef::Net(specification.to_owned()));
    }
    Err(format!(
        "Selection `{specification}` was not found. Use a reference designator, or ref:, net:, layer:, pad:, track:, via:, zone: or footprint:."
    ))
}

fn find_reference(board: &circuitscope_core::Board, reference: &str) -> Result<ItemRef, String> {
    board
        .footprints
        .iter()
        .position(|footprint| footprint.reference == reference)
        .map(ItemRef::Footprint)
        .ok_or_else(|| format!("Component `{reference}` was not found."))
}

fn parse_one_based(value: &str) -> Option<usize> {
    value
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .map(|value| value - 1)
}

fn truncate(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut result: String = value.chars().take(limit.saturating_sub(1)).collect();
    result.push('…');
    result
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_project() -> LoadedProject {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        import_project(path).unwrap()
    }

    #[test]
    fn resolves_automation_selection_specs() {
        let project = fixture_project();
        assert_eq!(
            resolve_selection(&project, "R1").unwrap(),
            ItemRef::Footprint(0)
        );
        assert_eq!(
            resolve_selection(&project, "ref:R1").unwrap(),
            ItemRef::Footprint(0)
        );
        assert_eq!(
            resolve_selection(&project, "pad:R1:2").unwrap(),
            ItemRef::Pad(0, 1)
        );
        assert_eq!(
            resolve_selection(&project, "net:VCC").unwrap(),
            ItemRef::Net("VCC".to_owned())
        );
        assert_eq!(
            resolve_selection(&project, "layer:F.Cu").unwrap(),
            ItemRef::Layer("F.Cu".to_owned())
        );
        assert_eq!(
            resolve_selection(&project, "track:1").unwrap(),
            ItemRef::Track(0)
        );
        assert_eq!(
            resolve_selection(&project, "via:1").unwrap(),
            ItemRef::Via(0)
        );
        assert!(resolve_selection(&project, "net:DOES_NOT_EXIST").is_err());
        assert!(resolve_selection(&project, "pad:R1:99").is_err());
    }

    #[test]
    fn drop_path_prefers_a_kicad_entry_point() {
        let paths = vec![
            PathBuf::from("/tmp/notes.txt"),
            PathBuf::from("/tmp/board.kicad_pcb"),
            PathBuf::from("/tmp/project.kicad_pro"),
        ];
        assert_eq!(
            choose_drop_path(&paths).unwrap(),
            PathBuf::from("/tmp/project.kicad_pro")
        );
    }

    #[test]
    fn power_startup_populates_nominal_profile_and_selects_inventory_part() {
        let mut document = Document::new(fixture_project());
        let startup = PowerStartupOptions {
            input_voltage_v: Some(24.0),
            output_voltage_v: Some(12.0),
            output_current_a: Some(5.0),
            output_power_w: None,
            switching_frequency_hz: Some(100_000.0),
            duty_cycle: Some(0.5),
            component: Some("C1".to_owned()),
        };
        let errors = apply_power_startup(&mut document, &startup);
        assert!(errors.is_empty());
        assert_eq!(document.analysis.mode, AnalysisMode::Power);
        let profile = &document.analysis.power.profiles[0];
        assert_eq!(profile.input_voltage_v, Some(24.0));
        assert_eq!(profile.output_voltage_v, Some(12.0));
        assert_eq!(profile.output_current_a, Some(5.0));
        assert_eq!(profile.duty_cycle, Some(0.5));
        assert_eq!(
            document.analysis.power.selected_component.as_deref(),
            Some("C1")
        );

        let missing = PowerStartupOptions {
            component: Some("DOES_NOT_EXIST".to_owned()),
            ..PowerStartupOptions::default()
        };
        let errors = apply_power_startup(&mut document, &missing);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("DOES_NOT_EXIST"));
    }

    #[test]
    fn current_startup_maps_terminals_and_solves_the_fixture_net() {
        let mut document = Document::new(fixture_project());
        let startup = CurrentStartupOptions {
            net: Some("VCC".to_owned()),
            source: Some("R1:1".to_owned()),
            sink: Some("C1:2".to_owned()),
            current_a: Some(0.1),
            grid_mm: Some(0.5),
            solve: true,
        };
        let errors = apply_current_startup(&mut document, &startup);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(document.analysis.mode, AnalysisMode::PowerIntegrity);
        let result = document
            .analysis
            .pi
            .result
            .as_ref()
            .expect("fixture VCC should solve");
        assert!(result.two_terminal_voltage_drop_v.unwrap() > 0.0);
        assert!(result.power_balance_error_w.abs() < 1.0e-9);
        assert!(document.analysis.visible_current().is_some());
        document.analysis.mode = AnalysisMode::SignalIntegrity;
        assert!(document.analysis.visible_current().is_none());
        document.analysis.mode = AnalysisMode::PowerIntegrity;
        document.analysis.pi.overlay = false;
        assert!(document.analysis.visible_current().is_none());
    }
}
