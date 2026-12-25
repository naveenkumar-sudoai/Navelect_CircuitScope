//! Power-integrity workspace: DC current distribution through PCB copper.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use circuitscope_analysis::{
    CurrentPadOption, CurrentRequest, CurrentResult, CurrentSettings, CurrentTerminal,
    current_net_pads, solve_current,
};
use circuitscope_core::Board;
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Ui, vec2};

use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim};

#[derive(Debug)]
pub struct PowerIntegrityState {
    pub net: String,
    pub source: Option<CurrentPadOption>,
    pub sink: Option<CurrentPadOption>,
    pub current_a: f64,
    pub settings: CurrentSettings,
    pub result: Option<CurrentResult>,
    pub error: Option<String>,
    pub overlay: bool,
    pub overlay_layer: Option<String>,
    pub running: bool,
    rx: Option<Receiver<(CurrentRequest, Result<CurrentResult, String>)>>,
}

impl Default for PowerIntegrityState {
    fn default() -> Self {
        Self {
            net: String::new(),
            source: None,
            sink: None,
            current_a: 1.0,
            settings: CurrentSettings::default(),
            result: None,
            error: None,
            overlay: true,
            overlay_layer: None,
            running: false,
            rx: None,
        }
    }
}

impl PowerIntegrityState {
    pub fn set_net(&mut self, board: &Board, net: &str) {
        if self.net == net {
            return;
        }
        self.net = net.to_owned();
        self.source = None;
        self.sink = None;
        self.clear_result();
        let pads = current_net_pads(board, net);
        self.source = pads.first().cloned();
        self.sink = self.source.as_ref().and_then(|source| {
            pads.iter()
                .find(|pad| pad.footprint_index != source.footprint_index)
                .or_else(|| pads.get(1))
                .cloned()
        });
    }

    pub fn clear_result(&mut self) {
        self.result = None;
        self.error = None;
        self.overlay_layer = None;
    }

    pub fn apply_result(&mut self, result: CurrentResult) {
        self.overlay_layer = result
            .max_density_layer
            .clone()
            .or_else(|| result.layers.first().cloned());
        self.result = Some(result);
        self.error = None;
    }

    pub fn request(&self) -> Result<CurrentRequest, String> {
        if self.net.trim().is_empty() {
            return Err("Choose a net to analyze.".to_owned());
        }
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| "Choose a source pad.".to_owned())?;
        let sink = self
            .sink
            .as_ref()
            .ok_or_else(|| "Choose a sink pad.".to_owned())?;
        if source.footprint_index == sink.footprint_index && source.pad_index == sink.pad_index {
            return Err("Source and sink must be different pads.".to_owned());
        }
        if !self.current_a.is_finite() || self.current_a <= 0.0 {
            return Err("Current must be finite and greater than zero.".to_owned());
        }
        Ok(CurrentRequest {
            net: self.net.clone(),
            terminals: vec![
                CurrentTerminal {
                    reference: source.reference.clone(),
                    pad: Some(source.pad.clone()),
                    current_a: self.current_a,
                },
                CurrentTerminal {
                    reference: sink.reference.clone(),
                    pad: Some(sink.pad.clone()),
                    current_a: -self.current_a,
                },
            ],
            settings: self.settings.clone(),
        })
    }

    pub fn start(&mut self, board: &Board) -> bool {
        if self.running {
            return false;
        }
        let request = match self.request() {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return false;
            }
        };
        self.result = None;
        self.error = None;
        self.overlay_layer = None;
        self.running = true;
        let board = board.clone();
        let worker_request = request.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = solve_current(&board, &worker_request).map_err(|error| error.to_string());
            let _ = sender.send((worker_request, result));
        });
        self.rx = Some(receiver);
        true
    }

    pub fn poll(&mut self) -> bool {
        let Some(receiver) = self.rx.take() else {
            return false;
        };
        match receiver.try_recv() {
            Ok((request, result)) => {
                self.running = false;
                let current = self.request().ok();
                if current.as_ref() == Some(&request) {
                    match result {
                        Ok(result) => self.apply_result(result),
                        Err(error) => {
                            self.result = None;
                            self.error = Some(error);
                        }
                    }
                } else {
                    self.result = None;
                    self.error = Some(
                        "Current-distribution result was discarded because the inputs changed while it was running."
                            .to_owned(),
                    );
                }
                true
            }
            Err(TryRecvError::Empty) => {
                self.rx = Some(receiver);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.running = false;
                self.error = Some(
                    "Current-distribution worker stopped without returning a result.".to_owned(),
                );
                true
            }
        }
    }
}

pub fn show(
    ui: &mut Ui,
    board: &Board,
    state: &mut PowerIntegrityState,
    selected_net: Option<&str>,
) {
    let changed = state.poll();
    if changed {
        ui.ctx().request_repaint();
    }
    if state.running {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    if state.net.is_empty()
        && let Some(net) = selected_net
        && board.nets.contains_key(net)
    {
        state.set_net(board, net);
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Power integrity")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    badge(ui, "DC CURRENT", theme::WARNING);
                });
            });
            ui.label(text_dim(
                "Steady-state sheet-current distribution from the selected net's copper, stackup, vias and pad barrels. Not a skin-effect, transient or full-wave solver.",
                10.2,
            ));
            ui.add_space(6.0);

            let inputs_before = (
                state.net.clone(),
                state.source.clone(),
                state.sink.clone(),
                state.current_a,
                state.settings.clone(),
            );

            net_and_terminal_controls(ui, board, state, selected_net);

            if inputs_changed(&inputs_before, state) {
                state.clear_result();
            }

            section_label(ui, "Boundary conditions");
            current_row(ui, &mut state.current_a);
            pi_grid_row(ui, &mut state.settings.grid_mm);
            pi_conductivity_row(ui, &mut state.settings.copper_conductivity_s_m);
            pi_plating_row(ui, &mut state.settings.via_plating_mm);

            if inputs_changed(&inputs_before, state) {
                state.clear_result();
            }

            ui.add_space(4.0);
            let can_solve = !state.running && state.request().is_ok();
            let solve_clicked = ui
                .add_enabled(
                    can_solve,
                    Button::new(
                        RichText::new("Solve current distribution")
                            .font(FontId::new(12.5, theme::family_semibold()))
                            .color(Color32::from_rgb(4, 24, 22)),
                    )
                    .fill(theme::ACCENT)
                    .stroke(egui::Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
                    .corner_radius(8)
                    .min_size(vec2(0.0, 32.0)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
            if solve_clicked && state.start(board) {
                ui.ctx().request_repaint_after(Duration::from_millis(150));
            }
            if !state.running
                && let Err(error) = state.request()
            {
                ui.label(text_dim(error, 9.4));
            }
            if state.running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text_dim("Solving the DC copper network…", 9.8));
                });
            }
            if let Some(error) = &state.error {
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(9.8, egui::FontFamily::Proportional))
                        .color(theme::ERROR),
                );
            }
            if (state.result.is_some() || state.error.is_some())
                && secondary_button(ui, "Clear result").clicked()
            {
                state.clear_result();
            }

            if state.result.is_some() {
                overlay_controls(ui, state);
                if let Some(result) = state.result.as_ref() {
                    result_view(ui, result);
                }
            }
            ui.add_space(6.0);
            egui::CollapsingHeader::new("What the DC current model assumes")
                .default_open(false)
                .show(ui, |ui| {
                    for assumption in state.settings.assumptions() {
                        ui.label(text_dim(format!("• {assumption}"), 9.2));
                    }
                });
            ui.add_space(8.0);
        });
}

fn inputs_changed(
    before: &(
        String,
        Option<CurrentPadOption>,
        Option<CurrentPadOption>,
        f64,
        CurrentSettings,
    ),
    state: &PowerIntegrityState,
) -> bool {
    before.0 != state.net
        || before.1 != state.source
        || before.2 != state.sink
        || before.3 != state.current_a
        || before.4 != state.settings
}

fn net_and_terminal_controls(
    ui: &mut Ui,
    board: &Board,
    state: &mut PowerIntegrityState,
    selected_net: Option<&str>,
) {
    section_label(ui, "Net and terminals");
    let mut next_net = None;
    egui::ComboBox::from_id_salt("pi_net")
        .selected_text(if state.net.is_empty() {
            "Select a net".to_owned()
        } else {
            state.net.clone()
        })
        .show_ui(ui, |ui| {
            let mut nets = board
                .nets
                .values()
                .filter(|summary| summary.pads >= 2)
                .map(|summary| summary.name.clone())
                .collect::<Vec<_>>();
            if !state.net.is_empty() && !nets.iter().any(|net| net == &state.net) {
                nets.push(state.net.clone());
                nets.sort();
            }
            for net in nets {
                if ui.selectable_label(state.net == net, &net).clicked() {
                    next_net = Some(net);
                }
            }
        });
    if let Some(net) = next_net
        && net != state.net
    {
        state.set_net(board, &net);
    }
    if let Some(net) = selected_net
        && net != state.net
        && board.nets.contains_key(net)
        && secondary_button(ui, "Use selected net").clicked()
    {
        state.set_net(board, net);
    }

    let pads = if state.net.is_empty() {
        Vec::new()
    } else {
        current_net_pads(board, &state.net)
    };
    if pads.len() < 2 {
        ui.label(text_dim(
            "The selected net needs at least two copper pads.",
            9.6,
        ));
        return;
    }
    ui.label(text_dim(
        format!(
            "{} copper pad{} on {}",
            pads.len(),
            if pads.len() == 1 { "" } else { "s" },
            state.net
        ),
        9.4,
    ));
    let mut source = state.source.clone();
    pad_combo(ui, "pi_source_pad", "Source pad", &pads, &mut source);
    let mut sink = state.sink.clone();
    pad_combo(ui, "pi_sink_pad", "Sink pad", &pads, &mut sink);
    if source != state.source {
        state.source = source;
    }
    if sink != state.sink {
        state.sink = sink;
    }
}

fn pad_combo(
    ui: &mut Ui,
    id: &str,
    label: &str,
    pads: &[CurrentPadOption],
    selected: &mut Option<CurrentPadOption>,
) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt(id)
                .selected_text(selected.as_ref().map_or_else(
                    || "Select pad".to_owned(),
                    |pad| format!("{} · pad {}", pad.reference, pad.pad),
                ))
                .show_ui(ui, |ui| {
                    for pad in pads {
                        let text = format!("{} · pad {}", pad.reference, pad.pad);
                        let is_selected = selected.as_ref().is_some_and(|current| {
                            current.footprint_index == pad.footprint_index
                                && current.pad_index == pad.pad_index
                        });
                        if ui.selectable_label(is_selected, text).clicked() {
                            *selected = Some(pad.clone());
                        }
                    }
                });
        });
    });
}

fn current_row(ui: &mut Ui, current_a: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim("Source current", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(current_a)
                    .speed(0.05)
                    .range(0.001..=10_000.0)
                    .fixed_decimals(3)
                    .suffix(" A"),
            );
        });
    });
}

fn pi_grid_row(ui: &mut Ui, grid_mm: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim("Grid", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("pi_grid")
                .selected_text(format!("{grid_mm:.2} mm"))
                .show_ui(ui, |ui| {
                    for choice in [0.25_f64, 0.5, 1.0] {
                        ui.selectable_value(grid_mm, choice, format!("{choice:.2} mm"));
                    }
                });
        });
    });
}

fn pi_conductivity_row(ui: &mut Ui, conductivity_s_m: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim("Copper conductivity", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut ms_per_m = *conductivity_s_m / 1.0e6;
            if ui
                .add(
                    egui::DragValue::new(&mut ms_per_m)
                        .speed(0.5)
                        .range(10.0..=65.0)
                        .fixed_decimals(1)
                        .suffix(" MS/m"),
                )
                .changed()
            {
                *conductivity_s_m = ms_per_m * 1.0e6;
            }
        });
    });
}

fn pi_plating_row(ui: &mut Ui, plating_mm: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim("Via plating", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut microns = *plating_mm * 1000.0;
            if ui
                .add(
                    egui::DragValue::new(&mut microns)
                        .speed(1.0)
                        .range(5.0..=100.0)
                        .fixed_decimals(1)
                        .suffix(" µm"),
                )
                .changed()
            {
                *plating_mm = microns / 1000.0;
            }
        });
    });
}

fn overlay_controls(ui: &mut Ui, state: &mut PowerIntegrityState) {
    let Some(result) = state.result.as_ref() else {
        return;
    };
    let layers = result.layers.clone();
    let selected = state
        .overlay_layer
        .clone()
        .or_else(|| result.max_density_layer.clone())
        .or_else(|| layers.first().cloned());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.overlay, "Show overlay");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("pi_overlay_layer")
                .selected_text(selected.clone().unwrap_or_else(|| "Layer".to_owned()))
                .show_ui(ui, |ui| {
                    for layer in &layers {
                        if ui
                            .selectable_label(selected.as_deref() == Some(layer), layer)
                            .clicked()
                        {
                            state.overlay_layer = Some(layer.clone());
                        }
                    }
                });
        });
    });
    if state.overlay_layer.is_none() {
        state.overlay_layer = selected;
    }
}

fn result_view(ui: &mut Ui, result: &CurrentResult) {
    ui.add_space(4.0);
    let voltage_drop = result
        .two_terminal_voltage_drop_v
        .unwrap_or(result.voltage_span_v);
    let resistance = result
        .two_terminal_resistance_ohm
        .unwrap_or(result.equivalent_resistance_ohm);
    ui.horizontal(|ui| {
        badge(ui, "SOLVED", theme::SUCCESS);
        ui.label(
            RichText::new(format!(
                "{:.3} A · drop {:.6} V · R {:.5} Ω",
                result.total_current_a, voltage_drop, resistance
            ))
            .font(FontId::new(11.5, theme::family_semibold()))
            .color(theme::TEXT),
        );
    });
    ui.label(text_dim(
        format!(
            "Copper loss {:.6} W ({:.6} W in-plane, {:.6} W vertical) · power-balance error {:.3e} W",
            result.copper_loss_w,
            result.layer_losses_w.iter().sum::<f64>(),
            result.vertical_loss_w,
            result.power_balance_error_w
        ),
        9.8,
    ));
    ui.label(text_dim(
        format!(
            "Max in-plane {:.2} A/mm²{} · max barrel/via {:.2} A/mm² · {} nodes, {} iterations",
            result.max_density_a_mm2,
            result
                .max_density_layer
                .as_ref()
                .map(|layer| format!(" on {layer}"))
                .unwrap_or_default(),
            result.max_vertical_density_a_mm2,
            result.active_nodes,
            result.iterations
        ),
        9.6,
    ));
    if let Some(point) = result.max_density_point_mm {
        ui.label(text_dim(
            format!(
                "Peak current density at ({:.2}, {:.2}) mm · layer {}",
                point.x,
                point.y,
                result.max_density_layer.as_deref().unwrap_or("?")
            ),
            9.4,
        ));
    }
    ui.label(text_dim(
        "The 2D board view shows the selected layer's current-density overlay. The 3D scene does not render a current-density overlay in this version.",
        9.2,
    ));
    ui.add_space(3.0);
    egui::CollapsingHeader::new(format!("Terminal voltages ({})", result.terminals.len()))
        .default_open(false)
        .show(ui, |ui| {
            for terminal in &result.terminals {
                ui.label(text_dim(
                    format!(
                        "{} pad {} on {} · {:+.3} A · {:.6} V",
                        terminal.reference,
                        terminal.pad,
                        terminal.layer,
                        terminal.current_a,
                        terminal.voltage_v
                    ),
                    9.2,
                ));
            }
        });
    egui::CollapsingHeader::new(format!("Layer copper and loss ({})", result.layers.len()))
        .default_open(false)
        .show(ui, |ui| {
            for (index, layer) in result.layers.iter().enumerate() {
                ui.label(text_dim(
                    format!(
                        "{} · {:.1} µm · in-plane loss {:.6} W · max {:.2} A/mm²",
                        layer,
                        result.copper_thickness_mm[index] * 1000.0,
                        result.layer_losses_w[index],
                        result.layer_max_density_a_mm2[index]
                    ),
                    9.2,
                ));
            }
        });
    egui::CollapsingHeader::new(format!(
        "Current model warnings ({})",
        result.warnings.len()
    ))
    .default_open(false)
    .show(ui, |ui| {
        if result.warnings.is_empty() {
            ui.label(text_dim("No solver warnings.", 9.2));
        }
        for warning in &result.warnings {
            ui.label(
                RichText::new(format!("• {warning}"))
                    .font(FontId::new(9.2, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_board() -> Board {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        circuitscope_kicad::import_project(path).unwrap().board
    }

    #[test]
    fn default_selection_builds_a_balanced_two_terminal_request() {
        let board = fixture_board();
        let mut state = PowerIntegrityState::default();
        state.set_net(&board, "VCC");
        assert_eq!(state.net, "VCC");
        assert_ne!(state.source, state.sink);
        let request = state.request().unwrap();
        assert_eq!(request.terminals.len(), 2);
        assert_eq!(
            request.terminals[0].current_a + request.terminals[1].current_a,
            0.0
        );
        assert!(request.terminals[0].current_a > 0.0);
        assert!(request.terminals[1].current_a < 0.0);
    }

    #[test]
    fn background_current_solve_returns_a_result() {
        let board = fixture_board();
        let mut state = PowerIntegrityState::default();
        state.set_net(&board, "VCC");
        assert!(state.start(&board));
        for _ in 0..1000 {
            if state.poll() && !state.running {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!state.running);
        assert!(state.error.is_none(), "{:?}", state.error);
        let result = state.result.as_ref().expect("current result");
        assert!(result.power_balance_error_w.abs() < 1.0e-9);
        assert!(result.two_terminal_voltage_drop_v.unwrap() > 0.0);
    }
}
