//! Signal-integrity workspace UI and first-order transmission-line results.

use circuitscope_analysis::{
    SignalError, SignalLine, StepResponse, Termination, extract_microstrip, net_layer_lengths,
    simulate_step_response,
};
use circuitscope_core::{Board, ItemRef};
use eframe::egui::{
    self, Align, Color32, FontId, Layout, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::document::Document;
use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim, toggle_button};

#[derive(Debug, Clone)]
pub struct SignalIntegrityState {
    pub net: Option<String>,
    pub layer: Option<String>,
    pub termination: Termination,
    pub line: Option<SignalLine>,
    pub waveform: Option<StepResponse>,
    pub error: Option<String>,
    pub animation_time_ns: f64,
    pub playing: bool,
}

impl Default for SignalIntegrityState {
    fn default() -> Self {
        Self {
            net: None,
            layer: None,
            termination: Termination::default(),
            line: None,
            waveform: None,
            error: None,
            animation_time_ns: 0.0,
            playing: false,
        }
    }
}

impl Document {
    pub fn selected_net(&self) -> Option<&str> {
        let board = &self.project.board;
        match &self.selected {
            Some(ItemRef::Net(name)) => Some(name),
            Some(ItemRef::Track(index)) => board.tracks.get(*index)?.net.as_deref(),
            Some(ItemRef::Via(index)) => board.vias.get(*index)?.net.as_deref(),
            Some(ItemRef::Pad(footprint_index, pad_index)) => board
                .footprints
                .get(*footprint_index)?
                .pads
                .get(*pad_index)?
                .net
                .as_deref(),
            Some(ItemRef::Zone(index)) => board.zones.get(*index)?.net.as_deref(),
            _ => None,
        }
    }

    pub fn run_signal_analysis(&mut self) {
        self.analysis.si.playing = false;
        self.analysis.si.animation_time_ns = 0.0;
        let Some(net) = self.selected_net().map(str::to_owned) else {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some(SignalError::NoNetSelected.to_string());
            return;
        };
        let layers = net_layer_lengths(&self.project.board, &net);
        if layers.is_empty() {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some(format!("Net `{net}` has no routed copper tracks."));
            return;
        }
        let layer = self
            .analysis
            .si
            .layer
            .clone()
            .filter(|layer| layers.iter().any(|(candidate, _)| candidate == layer))
            .or_else(|| default_layer(&self.project.board, &net));
        let Some(layer) = layer else {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some("Select a signal layer before analyzing.".to_owned());
            return;
        };
        self.analysis.si.net = Some(net.clone());
        self.analysis.si.layer = Some(layer.clone());
        let line = match extract_microstrip(&self.project.board, &net, &layer) {
            Ok(line) => line,
            Err(error) => {
                self.analysis.si.line = None;
                self.analysis.si.waveform = None;
                self.analysis.si.error = Some(error.to_string());
                return;
            }
        };

        if self.highlight_net.as_deref() != Some(net.as_str()) {
            self.highlight_net = Some(net);
            self.scene_dirty = true;
        }
        let termination = self.analysis.si.termination;
        match simulate_step_response(&line, termination) {
            Ok(waveform) => {
                self.analysis.si.line = Some(line);
                self.analysis.si.waveform = Some(waveform);
                self.analysis.si.error = None;
                self.analysis.si.animation_time_ns = 0.0;
                self.analysis.si.playing = false;
            }
            Err(error) => {
                self.analysis.si.line = Some(line);
                self.analysis.si.waveform = None;
                self.analysis.si.error = Some(error.to_string());
            }
        }
    }
}

/// Draw the signal-integrity panel. Returns true when the user asked to analyze.
pub fn show(
    ui: &mut Ui,
    board: &Board,
    signal: &mut SignalIntegrityState,
    selected_net: Option<&str>,
) -> bool {
    sync_signal_selection(board, signal, selected_net);
    let termination_before = signal.termination;
    let mut analyze_requested = false;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Signal integrity")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    badge(ui, "MICROSTRIP", theme::SIGNAL);
                });
            });
            ui.label(
                RichText::new(
                    "First-order microstrip geometry plus an ideal lossless step response. \
                     Not a full-wave EM, eye-diagram, crosstalk or dielectric-loss simulation.",
                )
                .font(FontId::new(10.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
            ui.add_space(6.0);

            section_label(ui, "Net and layer");
            let mut layer_changed = false;
            if let Some(net) = signal.net.clone() {
                ui.label(
                    RichText::new(&net)
                        .font(FontId::new(15.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                let layers = net_layer_lengths(board, &net);
                if layers.is_empty() {
                    ui.label(text_dim(
                        "This net has no routed copper tracks, so it cannot be extracted as a line.",
                        10.5,
                    ));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(text_dim("Signal layer", 10.5));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let current = signal.layer.clone();
                            let mut next = None;
                            egui::ComboBox::from_id_salt("signal_integrity_layer")
                                .selected_text(current.as_deref().unwrap_or("Select layer"))
                                .show_ui(ui, |ui| {
                                    for (layer, length) in &layers {
                                        let selected = current.as_deref() == Some(layer.as_str());
                                        if ui
                                            .selectable_label(
                                                selected,
                                                format!("{layer} · {length:.1} mm"),
                                            )
                                            .clicked()
                                        {
                                            next = Some(layer.clone());
                                        }
                                    }
                                });
                            if let Some(layer) = next
                                && signal.layer.as_deref() != Some(layer.as_str())
                            {
                                signal.layer = Some(layer);
                                layer_changed = true;
                            }
                        });
                    });
                    if let Some(layer) = signal.layer.as_deref()
                        && !is_outer_layer(board, layer)
                    {
                        ui.label(
                            RichText::new(
                                "Inner-layer stripline extraction is not implemented in this slice. \
                                 Choose an outer copper layer, or keep this result for later work.",
                            )
                            .font(FontId::new(10.2, egui::FontFamily::Proportional))
                            .color(theme::WARNING),
                        );
                    }
                }
            } else {
                ui.label(text_dim(
                    "Select a net in the Nets tab, or click a track/pad, to choose a signal net.",
                    10.5,
                ));
            }
            if layer_changed {
                clear_signal_outputs(signal);
            }
            ui.add_space(6.0);

            section_label(ui, "Termination and edge");
            si_drag_row(
                ui,
                "Drive",
                &mut signal.termination.source_voltage_v,
                0.1,
                -1_000.0,
                1_000.0,
                " V",
                2,
            );
            si_drag_row(
                ui,
                "Rise time",
                &mut signal.termination.rise_time_ns,
                0.01,
                0.001,
                1_000.0,
                " ns",
                3,
            );
            si_impedance_row(
                ui,
                "Source Z",
                &mut signal.termination.source_impedance_ohm,
            );
            si_impedance_row(
                ui,
                "Load Z",
                &mut signal.termination.load_impedance_ohm,
            );
            if signal.termination.validate().is_err() {
                ui.label(
                    RichText::new(
                        "Rise time must be positive; impedances must be non-negative and not both zero.",
                    )
                    .font(FontId::new(10.0, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
                );
            }

            ui.add_space(6.0);
            let outer_layer = signal
                .layer
                .as_deref()
                .is_some_and(|layer| is_outer_layer(board, layer));
            let can_analyze = signal.net.is_some()
                && outer_layer
                && signal.termination.validate().is_ok();
            ui.horizontal(|ui| {
                let response = ui.add_enabled(
                    can_analyze,
                    egui::Button::new(
                        RichText::new("Analyze signal")
                            .font(FontId::new(12.5, theme::family_semibold()))
                            .color(Color32::from_rgb(4, 24, 22)),
                    )
                    .fill(theme::ACCENT)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
                    .corner_radius(8)
                    .min_size(vec2(0.0, 32.0)),
                );
                if response.clicked() {
                    analyze_requested = true;
                }
                if signal.line.is_some()
                    && secondary_button(ui, "Clear").clicked()
                {
                    clear_signal_outputs(signal);
                }
            });
            if !can_analyze {
                let reason = if signal.net.is_none() {
                    "Select a routed net first."
                } else if signal.layer.is_none() {
                    "Select a signal layer first."
                } else if !outer_layer {
                    "Only outer copper layers use the implemented microstrip model."
                } else {
                    "Fix the termination values before analyzing."
                };
                ui.label(text_dim(reason, 10.0));
            }
            if let Some(error) = &signal.error {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(10.2, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
                );
            }
            if let Some(line) = &signal.line
                && line.reference_coverage < 0.995
            {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!(
                        "⚠ Reference plane covers {:.1}% of this route; the result is a \
                         first-order estimate. See the line warnings below.",
                        line.reference_coverage * 100.0
                    ))
                    .font(FontId::new(10.2, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
                );
            }

            if let Some(line) = &signal.line {
                ui.add_space(8.0);
                crate::widgets::hairline(ui);
                ui.add_space(6.0);
                section_label(ui, "Extracted line");
                line_result(ui, line);
            }
            waveform_section(ui, signal);

            if let Some(line) = &signal.line {
                ui.add_space(6.0);
                egui::CollapsingHeader::new("Model assumptions and limitations")
                    .default_open(false)
                    .show(ui, |ui| {
                        for assumption in &line.assumptions {
            ui.label(text_dim(format!("• {assumption}"), 10.0));
                            ui.add_space(2.0);
                        }
                    });
                ui.add_space(10.0);
            }
        });

    if signal.termination != termination_before {
        // The extracted Z0/delay still describes the board; the waveform does
        // not describe the new termination until Analyze is run again.
        signal.waveform = None;
        signal.error = None;
        signal.animation_time_ns = 0.0;
        signal.playing = false;
    }
    analyze_requested
}

fn sync_signal_selection(
    board: &Board,
    signal: &mut SignalIntegrityState,
    selected_net: Option<&str>,
) {
    let net_changed = signal.net.as_deref() != selected_net;
    if net_changed {
        signal.net = selected_net.map(str::to_owned);
        signal.layer = selected_net.and_then(|net| default_layer(board, net));
        clear_signal_outputs(signal);
        return;
    }
    let Some(net) = selected_net else {
        return;
    };
    let layers = net_layer_lengths(board, net);
    let valid_layer = signal
        .layer
        .as_ref()
        .is_some_and(|layer| layers.iter().any(|(name, _)| name == layer));
    if !valid_layer {
        let had_layer = signal.layer.is_some();
        signal.layer = default_layer(board, net);
        if had_layer {
            clear_signal_outputs(signal);
        }
    }
}

fn default_layer(board: &Board, net: &str) -> Option<String> {
    net_layer_lengths(board, net)
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(layer, _)| layer)
}

fn clear_signal_outputs(signal: &mut SignalIntegrityState) {
    signal.line = None;
    signal.waveform = None;
    signal.error = None;
    signal.animation_time_ns = 0.0;
    signal.playing = false;
}

fn is_outer_layer(board: &Board, layer: &str) -> bool {
    board.top_copper() == Some(layer) || board.bottom_copper() == Some(layer)
}

#[allow(clippy::too_many_arguments)]
fn si_drag_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    speed: f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(value)
                    .speed(speed)
                    .range(min..=max)
                    .fixed_decimals(decimals)
                    .suffix(suffix),
            );
        });
    });
}

fn si_impedance_row(ui: &mut Ui, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(value)
                    .speed(1.0)
                    .range(0.0..=1_000_000.0)
                    .custom_formatter(|value, _| format_impedance(value))
                    .custom_parser(parse_impedance),
            );
        });
    });
}

fn format_impedance(value: f64) -> String {
    if value.abs() >= 1.0e6 {
        format!("{:.2} MΩ", value / 1.0e6)
    } else if value.abs() >= 1.0e3 {
        format!("{:.2} kΩ", value / 1.0e3)
    } else {
        format!("{value:.1} Ω")
    }
}

fn parse_impedance(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_end_matches('Ω')
        .trim_end_matches("ohm")
        .trim();
    let lower = text.to_ascii_lowercase();
    let (number, scale) = if let Some(number) = lower.strip_suffix('k') {
        (number, 1.0e3)
    } else if let Some(number) = lower.strip_suffix('m') {
        (number, 1.0e6)
    } else {
        (lower.as_str(), 1.0)
    };
    number.trim().parse::<f64>().ok().map(|value| value * scale)
}

fn metric_row(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .font(FontId::new(10.4, theme::family_mono()))
                        .color(theme::TEXT),
                )
                .truncate(),
            );
        });
    });
}

fn line_result(ui: &mut Ui, line: &SignalLine) {
    metric_row(ui, "Z0", format!("{:.1} Ω", line.z0_ohm));
    metric_row(
        ui,
        "Reference cover",
        format!("{:.1}%", line.reference_coverage * 100.0),
    );
    metric_row(ui, "Effective εr", format!("{:.3}", line.eps_eff));
    metric_row(ui, "Delay", format!("{:.4} ns/mm", line.delay_ns_per_mm));
    metric_row(ui, "Length", format!("{:.2} mm", line.length_mm));
    metric_row(
        ui,
        "One-way delay",
        format!("{:.3} ns", line.one_way_delay_ns),
    );
    metric_row(ui, "Width", format!("{:.3} mm", line.width_mm));
    if line.width_options_mm.len() > 1 {
        metric_row(
            ui,
            "Widths found",
            line.width_options_mm
                .iter()
                .map(|width| format!("{width:.3}"))
                .collect::<Vec<_>>()
                .join(" / "),
        );
    }
    metric_row(ui, "Reference", line.reference_layers.join(" / "));
    metric_row(
        ui,
        "Dielectric",
        format!(
            "{:.3} mm · εr {:.2}",
            line.dielectric_height_mm, line.dielectric_er
        ),
    );
    for warning in &line.warnings {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn waveform_section(ui: &mut Ui, signal: &mut SignalIntegrityState) {
    let Some(duration_ns) = signal
        .waveform
        .as_ref()
        .map(|waveform| waveform.duration_ns)
    else {
        return;
    };
    if duration_is_bad(duration_ns) {
        return;
    }
    if signal.playing {
        let dt = (ui.input(|input| input.stable_dt) as f64).clamp(0.0, 0.1);
        if dt > 0.0 {
            signal.animation_time_ns += dt * (duration_ns / 2.5);
            if signal.animation_time_ns > duration_ns {
                signal.animation_time_ns %= duration_ns;
            }
            ui.ctx().request_repaint();
        }
    }

    let Some((steady, gamma_source, gamma_load, peak)) = signal.waveform.as_ref().map(|waveform| {
        (
            waveform.steady_state_v,
            waveform.gamma_source,
            waveform.gamma_load,
            waveform.max_v,
        )
    }) else {
        return;
    };

    ui.add_space(8.0);
    crate::widgets::hairline(ui);
    ui.add_space(6.0);
    section_label(ui, "Step response");
    metric_row(ui, "Γ source", format!("{gamma_source:.3}"));
    metric_row(ui, "Γ load", format!("{gamma_load:.3}"));
    metric_row(ui, "Steady state", format!("{steady:.2} V"));
    metric_row(ui, "Peak", format!("{peak:.2} V"));
    ui.add_space(4.0);

    let mut playing = signal.playing;
    let mut time_ns = signal.animation_time_ns;
    ui.horizontal(|ui| {
        if toggle_button(ui, if playing { "Pause" } else { "Play" }, playing).clicked() {
            playing = !playing;
        }
        ui.label(
            RichText::new(format!("t = {time_ns:.3} ns"))
                .font(FontId::new(10.0, theme::family_mono()))
                .color(theme::TEXT_DIM),
        );
    });
    let slider = ui.add(
        egui::Slider::new(&mut time_ns, 0.0..=duration_ns)
            .show_value(false)
            .trailing_fill(true),
    );
    if slider.changed() {
        playing = false;
    }
    signal.playing = playing;
    signal.animation_time_ns = time_ns;

    let Some(waveform) = &signal.waveform else {
        return;
    };
    ui.label(
        RichText::new(format!(
            "source {:.2} V · load {:.2} V at the playhead",
            waveform.source_at(time_ns),
            waveform.load_at(time_ns)
        ))
        .font(FontId::new(9.8, egui::FontFamily::Proportional))
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(3.0);
    draw_signal_strip(ui, waveform, time_ns);
    ui.add_space(4.0);
    draw_signal_plot(ui, waveform, time_ns);
    for warning in &waveform.warnings {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn duration_is_bad(duration_ns: f64) -> bool {
    !duration_ns.is_finite() || duration_ns <= 0.0
}

fn draw_signal_strip(ui: &mut Ui, waveform: &StepResponse, time_ns: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let segments = 64;
    let range = (waveform.max_v - waveform.min_v).max(1.0e-9);
    for segment in 0..segments {
        let start = segment as f64 / segments as f64;
        let end = (segment + 1) as f64 / segments as f64;
        let voltage = waveform.voltage_at_position((start + end) * 0.5, time_ns);
        let normalized = ((voltage - waveform.min_v) / range) as f32;
        let rect = egui::Rect::from_min_size(
            pos2(rect.left() + rect.width() * start as f32, rect.top()),
            vec2(rect.width() / segments as f32 + 0.5, rect.height()),
        );
        painter.rect_filled(rect, 0.0, theme::thermal_color(normalized, 255));
    }
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, theme::BORDER_STRONG),
        StrokeKind::Inside,
    );
}

fn draw_signal_plot(ui: &mut Ui, waveform: &StepResponse, time_ns: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::APP_BG);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 30.0, rect.top() + 20.0),
        pos2(rect.right() - 6.0, rect.bottom() - 20.0),
    );
    let low = waveform.min_v.min(0.0);
    let high = waveform.max_v.max(0.0);
    let span = (high - low).max(0.1);
    let lo = low - span * 0.08;
    let hi = high + span * 0.08;
    let map = |time: f64, voltage: f64| {
        let x = plot.left()
            + (time.clamp(0.0, waveform.duration_ns) / waveform.duration_ns) as f32 * plot.width();
        let y = plot.bottom() - ((voltage - lo) / (hi - lo)) as f32 * plot.height();
        pos2(x, y)
    };
    painter.line_segment(
        [
            pos2(plot.left(), plot.top()),
            pos2(plot.left(), plot.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_STRONG),
    );
    painter.line_segment(
        [
            pos2(plot.left(), plot.bottom()),
            pos2(plot.right(), plot.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_STRONG),
    );
    for index in 1..4 {
        let x = plot.left() + plot.width() * index as f32 / 4.0;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(30, 46, 62, 110)),
        );
    }
    painter.text(
        pos2(plot.left() - 4.0, plot.top()),
        egui::Align2::RIGHT_TOP,
        format!("{hi:.1}"),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.left() - 4.0, plot.bottom()),
        egui::Align2::RIGHT_BOTTOM,
        format!("{lo:.1}"),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.left(), rect.bottom() - 4.0),
        egui::Align2::LEFT_BOTTOM,
        "0",
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.right(), rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{:.2} ns", waveform.duration_ns),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    let source_points: Vec<_> = waveform
        .times_ns
        .iter()
        .zip(&waveform.source_v)
        .map(|(time, voltage)| map(*time, *voltage))
        .collect();
    let load_points: Vec<_> = waveform
        .times_ns
        .iter()
        .zip(&waveform.load_v)
        .map(|(time, voltage)| map(*time, *voltage))
        .collect();
    painter.add(Shape::line(
        source_points,
        Stroke::new(1.2, theme::SIGNAL.gamma_multiply(0.75)),
    ));
    painter.add(Shape::line(load_points, Stroke::new(1.8, theme::ACCENT)));
    let steady_y = map(0.0, waveform.steady_state_v).y;
    painter.line_segment(
        [pos2(plot.left(), steady_y), pos2(plot.right(), steady_y)],
        Stroke::new(0.8, theme::TEXT_MUTED.gamma_multiply(0.55)),
    );
    let playhead_x = map(time_ns, 0.0).x;
    painter.line_segment(
        [
            pos2(playhead_x, plot.top()),
            pos2(playhead_x, plot.bottom()),
        ],
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 5.0),
        egui::Align2::LEFT_TOP,
        "source",
        FontId::new(8.8, egui::FontFamily::Proportional),
        theme::SIGNAL.gamma_multiply(0.75),
    );
    painter.text(
        pos2(rect.left() + 52.0, rect.top() + 5.0),
        egui::Align2::LEFT_TOP,
        "load",
        FontId::new(8.8, egui::FontFamily::Proportional),
        theme::ACCENT,
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use circuitscope_core::{FilledPolygon, Point, Zone};

    use super::*;

    fn project_with_bottom_plane() -> circuitscope_core::LoadedProject {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        let mut project = circuitscope_kicad::import_project(path).unwrap();
        project.board.zones.push(Zone {
            net: Some("GND".to_owned()),
            name: Some("test reference plane".to_owned()),
            layers: vec!["B.Cu".to_owned()],
            priority: 0,
            fill_enabled: true,
            outline: vec![vec![
                Point::new(0.0, 0.0),
                Point::new(40.0, 0.0),
                Point::new(40.0, 30.0),
                Point::new(0.0, 30.0),
            ]],
            filled: vec![FilledPolygon {
                layer: "B.Cu".to_owned(),
                points: vec![
                    Point::new(0.0, 0.0),
                    Point::new(40.0, 0.0),
                    Point::new(40.0, 30.0),
                    Point::new(0.0, 30.0),
                ],
                island: false,
            }],
        });
        project
    }

    #[test]
    fn selected_net_is_derived_from_tracks_and_nets() {
        let project = project_with_bottom_plane();
        let board = &project.board;
        let track = board
            .tracks
            .iter()
            .position(|track| track.net.as_deref() == Some("VCC"))
            .expect("VCC track");
        let mut document = Document::new(project);
        document.select(Some(ItemRef::Track(track)));
        assert_eq!(document.selected_net(), Some("VCC"));
        document.select(Some(ItemRef::Net("VCC".to_owned())));
        assert_eq!(document.selected_net(), Some("VCC"));
    }

    #[test]
    fn signal_analysis_runs_from_a_selected_net() {
        let project = project_with_bottom_plane();
        let mut document = Document::new(project);
        document.select(Some(ItemRef::Net("VCC".to_owned())));
        document.run_signal_analysis();
        let signal = &document.analysis.si;
        assert_eq!(signal.net.as_deref(), Some("VCC"));
        assert_eq!(signal.layer.as_deref(), Some("F.Cu"));
        let line = signal.line.as_ref().expect("microstrip extraction");
        assert!(signal.error.is_none());
        assert!(signal.waveform.is_some());
        assert!(!signal.playing);
        assert!(line.reference_coverage > 0.999);
    }

    #[test]
    fn impedance_units_round_trip_through_the_drag_value_parser() {
        assert_eq!(format_impedance(1_000_000.0), "1.00 MΩ");
        assert_eq!(format_impedance(1_500.0), "1.50 kΩ");
        assert_eq!(format_impedance(50.0), "50.0 Ω");
        assert_eq!(parse_impedance("1.0 MΩ"), Some(1_000_000.0));
        assert_eq!(parse_impedance("1.5k"), Some(1_500.0));
        assert_eq!(parse_impedance("50"), Some(50.0));
        assert_eq!(parse_impedance("not a number"), None);
    }
}
