//! Automatic project understanding, operating profiles, loss models and
//! LTspice-waveform-driven analysis.

use std::collections::BTreeMap;
use std::path::Path;

use circuitscope_analysis::{
    ComponentInventory, ComponentRecord, Confidence, LossEntry, LossModel, LossModelKind,
    LossSource, LtspiceWaveform, OperatingProfile, ProvenancedText, WaveformSignal,
    build_component_inventory, estimate_loss, import_ltspice_csv, profile_presets,
};
use circuitscope_core::{Board, LoadedProject};
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Ui, vec2};

use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim};

#[derive(Debug, Clone)]
pub struct PowerAnalysisState {
    pub inventory: ComponentInventory,
    pub profiles: Vec<OperatingProfile>,
    pub selected_profile: usize,
    pub losses: Vec<BTreeMap<String, LossEntry>>,
    pub selected_component: Option<String>,
    pub last_board_reference: Option<String>,
    pub show_all_components: bool,
    pub waveform: Option<LtspiceWaveform>,
    pub waveform_error: Option<String>,
    pub waveform_voltage: Option<usize>,
    pub waveform_current: Option<usize>,
    pub last_apply: Option<PowerApplyReport>,
    pub apply_error: Option<String>,
}

impl PowerAnalysisState {
    pub fn new(project: &LoadedProject) -> Self {
        let profiles = profile_presets();
        let losses = vec![BTreeMap::new(); profiles.len()];
        Self {
            inventory: build_component_inventory(project),
            profiles,
            selected_profile: 0,
            losses,
            selected_component: None,
            last_board_reference: None,
            show_all_components: false,
            waveform: None,
            waveform_error: None,
            waveform_voltage: None,
            waveform_current: None,
            last_apply: None,
            apply_error: None,
        }
    }

    pub fn active_profile(&self) -> &OperatingProfile {
        &self.profiles[self.selected_profile]
    }

    pub fn active_profile_mut(&mut self) -> &mut OperatingProfile {
        &mut self.profiles[self.selected_profile]
    }

    pub fn load_waveform(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        match import_ltspice_csv(path) {
            Ok(waveform) => {
                let (voltage, current) = auto_waveform_pair(&waveform.signals);
                self.waveform_voltage = voltage;
                self.waveform_current = current;
                self.waveform = Some(waveform);
                self.waveform_error = None;
                Ok(())
            }
            Err(error) => {
                self.waveform = None;
                self.waveform_voltage = None;
                self.waveform_current = None;
                self.waveform_error = Some(error.to_string());
                Err(error.to_string())
            }
        }
    }

    pub fn assign_waveform_loss(
        &mut self,
        reference: &str,
        voltage_index: usize,
        current_index: usize,
    ) -> Result<f64, String> {
        let (power_w, note) = {
            let waveform = self
                .waveform
                .as_ref()
                .ok_or_else(|| "no waveform is loaded".to_owned())?;
            let power_w = waveform
                .average_power(voltage_index, current_index)
                .map_err(|error| error.to_string())?;
            if power_w <= 0.0 {
                return Err(
                    "signed average V×I is not positive; check the voltage/current sign convention"
                        .to_owned(),
                );
            }
            let voltage_name = waveform
                .signals
                .get(voltage_index)
                .map(|signal| signal.name.as_str())
                .unwrap_or("?");
            let current_name = waveform
                .signals
                .get(current_index)
                .map(|signal| signal.name.as_str())
                .unwrap_or("?");
            let file_name = waveform
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("waveform");
            (
                power_w,
                format!(
                    "Average V×I from {file_name}: `{voltage_name}` × `{current_name}` over the imported time window"
                ),
            )
        };
        self.losses[self.selected_profile].insert(
            reference.to_owned(),
            LossEntry::from_waveform(power_w, note),
        );
        self.apply_error = None;
        Ok(power_w)
    }

    fn sync_board_selection(&mut self, board: &Board, selected_footprint: Option<usize>) {
        let reference = selected_footprint
            .and_then(|index| board.footprints.get(index))
            .map(|footprint| footprint.reference.clone());
        if reference == self.last_board_reference {
            return;
        }
        self.last_board_reference = reference.clone();
        if let Some(reference) = reference
            && self.inventory.component(&reference).is_some()
        {
            self.selected_component = Some(reference);
        }
    }

    /// Apply the active profile's configured loss entries to the board-part
    /// thermal powers and thermal ambient. Existing thermal powers are
    /// replaced so that one profile maps to one coherent thermal case.
    pub fn apply_to_thermal(
        &self,
        board: &Board,
        powers: &mut [f64],
        settings: &mut circuitscope_analysis::ThermalSettings,
    ) -> Result<PowerApplyReport, String> {
        let profile = self
            .profiles
            .get(self.selected_profile)
            .ok_or_else(|| "selected operating profile does not exist".to_owned())?;
        profile.validate().map_err(|error| error.to_string())?;
        if powers.len() != board.footprints.len() {
            return Err("thermal power vector does not match the board".to_owned());
        }
        let mut board_index = BTreeMap::new();
        for (index, footprint) in board.footprints.iter().enumerate() {
            board_index
                .entry(footprint.reference.trim().to_ascii_uppercase())
                .or_insert(index);
        }
        let entries = self
            .losses
            .get(self.selected_profile)
            .ok_or_else(|| "loss entries for the selected profile do not exist".to_owned())?;
        let mut applications = Vec::new();
        let mut report = PowerApplyReport {
            profile: profile.name.clone(),
            ..PowerApplyReport::default()
        };
        for (reference, entry) in entries {
            if !entry.is_configured() {
                continue;
            }
            report.configured_components += 1;
            let estimate =
                estimate_loss(entry, profile).map_err(|error| format!("{reference}: {error}"))?;
            report.total_configured_w += estimate.total_w;
            if !estimate.complete {
                report.partial_components += 1;
            }
            for warning in &estimate.warnings {
                report.warnings.push(format!("{reference}: {warning}"));
            }
            match board_index.get(&reference.to_ascii_uppercase()) {
                Some(index) => applications.push((*index, reference.clone(), estimate.total_w)),
                None => {
                    report.skipped_unmapped += 1;
                    report.warnings.push(format!(
                        "{reference}: component is not present on the board; its loss was not applied"
                    ));
                }
            }
        }
        if applications.is_empty() {
            return Err(
                "No configured loss entry maps to a board footprint. Nothing was applied."
                    .to_owned(),
            );
        }
        powers.fill(0.0);
        for (index, reference, watts) in applications {
            powers[index] = watts;
            report.applied_components += 1;
            report.total_applied_w += watts;
            report.applied_references.push(reference);
        }
        settings.ambient_c = profile.ambient_c;
        report.board_components = board.footprints.len();
        Ok(report)
    }
}

#[derive(Debug, Clone, Default)]
pub struct PowerApplyReport {
    pub profile: String,
    pub configured_components: usize,
    pub applied_components: usize,
    pub partial_components: usize,
    pub skipped_unmapped: usize,
    pub board_components: usize,
    pub total_configured_w: f64,
    pub total_applied_w: f64,
    pub applied_references: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PowerPanelOutcome {
    pub apply_thermal: bool,
}

/// Draw the power-analysis workspace. Returns a request to apply the active
/// profile's loss entries to the thermal case.
pub fn show(
    ui: &mut Ui,
    board: &Board,
    power: &mut PowerAnalysisState,
    selected_footprint: Option<usize>,
) -> PowerPanelOutcome {
    power.sync_board_selection(board, selected_footprint);
    let mut outcome = PowerPanelOutcome::default();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Power analysis")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    badge(ui, "AUTO INVENTORY", theme::COPPER);
                });
            });
            ui.label(
                RichText::new(
                    "Project understanding, operating profiles and first-order component losses. \
                     External thermal/EM engines are not yet integrated.",
                )
                .font(FontId::new(10.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
            ui.add_space(6.0);

            inventory_summary(ui, &power.inventory);
            ui.add_space(6.0);
            profile_section(ui, power);

            if let Some(report) = &power.last_apply {
                apply_report(ui, report);
            }
            if let Some(error) = &power.apply_error {
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(10.2, egui::FontFamily::Proportional))
                        .color(theme::ERROR),
                );
            }

            ui.add_space(6.0);
            section_label(ui, "Component and loss");
            let mut next_component = None;
            {
                let PowerAnalysisState {
                    inventory,
                    selected_component,
                    show_all_components,
                    ..
                } = power;
                component_selector(
                    ui,
                    inventory,
                    selected_component.as_deref(),
                    show_all_components,
                    &mut next_component,
                );
            }
            if let Some(reference) = next_component {
                power.selected_component = Some(reference);
            }

            let selected_reference = power.selected_component.clone();
            let selected_component = selected_reference
                .as_deref()
                .and_then(|reference| power.inventory.component(reference))
                .cloned();
            if let Some(component) = &selected_component {
                component_details(ui, component);
                let profile_index = power.selected_profile;
                let default_entry = LossEntry::default_for_class(component.class);
                {
                    let entry = power.losses[profile_index]
                        .entry(component.reference.clone())
                        .or_insert(default_entry);
                    loss_editor(ui, entry);
                }
                let profile = power.profiles[profile_index].clone();
                if let Some(entry) = power.losses[profile_index].get(&component.reference) {
                    loss_estimate_view(ui, entry, &profile);
                }
            } else {
                ui.label(text_dim(
                    "Select a component on the board or from the list above to edit its loss model.",
                    10.5,
                ));
            }

            ui.add_space(8.0);
            section_label(ui, "LTspice waveform");
            waveform_section(ui, power, selected_reference.as_deref());

            ui.add_space(8.0);
            loss_table_and_apply(ui, power, board, &mut outcome);

            ui.add_space(8.0);
            cs_limitations(ui, &power.inventory);
        });
    outcome
}

fn inventory_summary(ui: &mut Ui, inventory: &ComponentInventory) {
    section_label(ui, "Project understanding");
    if inventory.stats.total == 0 {
        ui.label(text_dim(
            "No board, schematic or BOM components were found.",
            10.5,
        ));
        return;
    }
    ui.label(
        RichText::new(format!(
            "{} components · {} power candidates",
            inventory.stats.total, inventory.stats.power_candidates
        ))
        .font(FontId::new(11.5, theme::family_semibold()))
        .color(theme::TEXT),
    );
    ui.label(text_dim(
        format!(
            "On board {} · schematic {} · BOM {}",
            inventory.stats.board_footprints,
            inventory.stats.schematic_symbols,
            inventory.stats.bom_components
        ),
        10.0,
    ));
    ui.label(text_dim(
        format!(
            "MPN known for {} · manufacturer for {} · datasheet for {}",
            inventory.stats.with_mpn,
            inventory.stats.with_manufacturer,
            inventory.stats.with_datasheet
        ),
        10.0,
    ));
    if inventory.topology_hints.is_empty() {
        ui.label(text_dim(
            "No power-stage topology hint from the component mix.",
            10.0,
        ));
    } else {
        for hint in inventory.topology_hints.iter().take(2) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&hint.topology)
                        .font(FontId::new(10.5, theme::family_semibold()))
                        .color(theme::WARNING),
                );
            });
            ui.label(text_dim(
                format!(
                    "{} confidence · needs confirmation",
                    hint.confidence.label()
                ),
                9.8,
            ));
            for evidence in &hint.evidence {
                ui.label(text_dim(format!("• {evidence}"), 9.8));
            }
        }
    }
    ui.label(text_dim(
        "Topology hints use component classes/metadata only; schematic net connectivity is not reconstructed yet.",
        9.8,
    ));
}

fn profile_section(ui: &mut Ui, power: &mut PowerAnalysisState) {
    section_label(ui, "operating profile");
    let mut selected = power.selected_profile;
    ui.horizontal(|ui| {
        ui.label(text_dim("Profile", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("power_profile")
                .selected_text(
                    power
                        .profiles
                        .get(selected)
                        .map(|profile| profile.name.as_str())
                        .unwrap_or("Profile"),
                )
                .show_ui(ui, |ui| {
                    for (index, profile) in power.profiles.iter().enumerate() {
                        if ui
                            .selectable_label(selected == index, &profile.name)
                            .clicked()
                        {
                            selected = index;
                        }
                    }
                });
        });
    });
    power.selected_profile = selected;
    ui.label(text_dim(
        "Each profile stores its own conditions and loss entries. Empty values are unknown. \
         Switching frequency feeds switching-loss terms and ambient feeds the thermal apply; \
         the other fields are recorded context in this slice.",
        9.8,
    ));
    {
        let profile = &mut power.profiles[selected];
        optional_value_row(
            ui,
            "Input V",
            &mut profile.input_voltage_v,
            spec("Input V", 0.1, 0.0, 2000.0, " V", 2),
            1.0,
        );
        optional_value_row(
            ui,
            "Output V",
            &mut profile.output_voltage_v,
            spec("Output V", 0.1, 0.0, 2000.0, " V", 2),
            1.0,
        );
        optional_value_row(
            ui,
            "Output I",
            &mut profile.output_current_a,
            spec("Output I", 0.1, 0.0, 10000.0, " A", 3),
            1.0,
        );
        optional_value_row(
            ui,
            "Output P",
            &mut profile.output_power_w,
            spec("Output P", 0.1, 0.0, 100000.0, " W", 2),
            1.0,
        );
        optional_value_row(
            ui,
            "Switching freq",
            &mut profile.switching_frequency_hz,
            spec("Switching freq", 0.1, 0.0, 10000.0, " kHz", 2),
            1000.0,
        );
        optional_value_row(
            ui,
            "Duty cycle",
            &mut profile.duty_cycle,
            spec("Duty cycle", 0.01, 0.0, 1.0, "", 3),
            1.0,
        );
        value_row(
            ui,
            "Ambient",
            &mut profile.ambient_c,
            spec("Ambient", 0.5, -100.0, 200.0, " °C", 1),
        );
        optional_text_row(ui, "Cooling", &mut profile.cooling);
        optional_text_row(ui, "Operating mode", &mut profile.operating_mode);
    }
    if let Some(profile) = power.profiles.get(selected)
        && let Err(error) = profile.validate()
    {
        ui.label(
            RichText::new(error.to_string())
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
}

fn apply_report(ui: &mut Ui, report: &PowerApplyReport) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        badge(ui, "THERMAL UPDATED", theme::SUCCESS);
        ui.label(text_dim(format!("profile {}", report.profile), 9.8));
    });
    ui.label(text_dim(
        format!(
            "{} applied · {} partial · {} unmatched · {:.3} W total",
            report.applied_components,
            report.partial_components,
            report.skipped_unmapped,
            report.total_applied_w
        ),
        10.0,
    ));
    for warning in report.warnings.iter().take(4) {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn component_selector(
    ui: &mut Ui,
    inventory: &ComponentInventory,
    selected: Option<&str>,
    show_all: &mut bool,
    next: &mut Option<String>,
) {
    let mut candidates: Vec<&ComponentRecord> = inventory
        .components
        .iter()
        .filter(|component| {
            *show_all
                || component.class.is_power_candidate()
                || selected.is_some_and(|reference| component.reference == reference)
        })
        .collect();
    candidates.sort_by(|a, b| a.reference.cmp(&b.reference));
    ui.horizontal(|ui| {
        ui.label(text_dim("Component", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("power_component")
                .selected_text(selected.unwrap_or("Select component"))
                .show_ui(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for component in &candidates {
                                let label = format!(
                                    "{} — {}",
                                    component.reference,
                                    component.class.label()
                                );
                                if ui
                                    .selectable_label(
                                        selected == Some(component.reference.as_str()),
                                        label,
                                    )
                                    .clicked()
                                {
                                    *next = Some(component.reference.clone());
                                }
                            }
                        });
                });
        });
    });
    ui.checkbox(show_all, "Show all components");
}

fn component_details(ui: &mut Ui, component: &ComponentRecord) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&component.reference)
                .font(FontId::new(14.0, theme::family_semibold()))
                .color(theme::TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color = if component.classification_confidence == Confidence::High {
                theme::ACCENT
            } else {
                theme::WARNING
            };
            badge(ui, component.class.label(), color);
        });
    });
    ui.label(
        RichText::new(format!(
            "{} confidence{}",
            component.classification_confidence.label(),
            if component.needs_classification_confirmation() {
                " · needs confirmation"
            } else {
                ""
            }
        ))
        .font(FontId::new(10.0, egui::FontFamily::Proportional))
        .color(if component.needs_classification_confirmation() {
            theme::WARNING
        } else {
            theme::TEXT_DIM
        }),
    );
    ui.label(
        RichText::new(&component.classification_basis)
            .font(FontId::new(9.7, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
    ui.label(
        RichText::new(format!(
            "Evidence: board {} · schematic {} · BOM {}",
            yes_no(component.has_board_footprint),
            yes_no(component.has_schematic_symbol),
            yes_no(component.has_bom_row)
        ))
        .font(FontId::new(9.8, egui::FontFamily::Proportional))
        .color(theme::TEXT_DIM),
    );
    if !component.has_board_footprint {
        ui.label(
            RichText::new("Schematic/BOM only: its loss can be estimated, but it cannot be applied to the thermal board geometry.")
                .font(FontId::new(9.7, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    if component.dnp {
        ui.label(
            RichText::new("Marked DNP (do not populate).")
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    provenance_row(ui, "Value", component.value.as_ref());
    provenance_row(ui, "Footprint", component.footprint.as_ref());
    provenance_row(ui, "MPN", component.mpn.as_ref());
    provenance_row(ui, "Manufacturer", component.manufacturer.as_ref());
    provenance_row(ui, "Datasheet", component.datasheet.as_ref());
    provenance_row(ui, "LCSC part", component.lcsc.as_ref());
    if !component.missing.is_empty() {
        ui.label(
            RichText::new(format!("Missing: {}", component.missing.join(", ")))
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    for warning in &component.warnings {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(9.7, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    if !component.properties.is_empty() {
        egui::CollapsingHeader::new(format!(
            "Additional properties ({})",
            component.properties.len()
        ))
        .default_open(false)
        .show(ui, |ui| {
            for (key, value) in &component.properties {
                ui.label(
                    RichText::new(format!(
                        "{}: {} ({})",
                        key,
                        value.value,
                        value.source.label()
                    ))
                    .font(FontId::new(9.5, egui::FontFamily::Proportional))
                    .color(theme::TEXT_DIM),
                );
            }
        });
    }
}

fn provenance_row(ui: &mut Ui, label: &str, field: Option<&ProvenancedText>) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(field) = field {
                let text = format!("{} · {}", field.value, field.source.label());
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .font(FontId::new(10.1, theme::family_mono()))
                            .color(theme::TEXT),
                    )
                    .truncate(),
                )
                .on_hover_text(format!(
                    "{}\nSource: {}\n{}",
                    field.value,
                    field.source.label(),
                    field.detail
                ));
            } else {
                ui.label(text_dim("—", 10.0));
            }
        });
    });
}

fn loss_editor(ui: &mut Ui, entry: &mut LossEntry) {
    ui.add_space(2.0);
    ui.label(text_dim(
        "Loss model. Enter data at the operating temperature; no rating currents are inferred.",
        9.8,
    ));
    let current_kind = entry.model.kind();
    let mut kind = current_kind;
    ui.horizontal(|ui| {
        ui.label(text_dim("Model", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("power_loss_model")
                .selected_text(current_kind.label())
                .show_ui(ui, |ui| {
                    for option in LossModelKind::all() {
                        if ui
                            .selectable_label(kind == *option, option.label())
                            .clicked()
                        {
                            kind = *option;
                        }
                    }
                });
        });
    });
    if kind != current_kind {
        entry.model = LossModel::default_for(kind);
        entry.source = match kind {
            LossModelKind::Manual => LossSource::Manual,
            _ => LossSource::ModelEstimate,
        };
        entry.note = None;
    }
    let changed = model_fields(ui, &mut entry.model);
    if changed {
        entry.source = match entry.model.kind() {
            LossModelKind::Manual => LossSource::Manual,
            _ => LossSource::ModelEstimate,
        };
        entry.note = None;
    }
    ui.label(
        RichText::new(format!("Entry source: {}", entry.source.label()))
            .font(FontId::new(9.7, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
    if let Some(note) = &entry.note {
        ui.label(
            RichText::new(note)
                .font(FontId::new(9.6, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
        );
    }
}

fn model_fields(ui: &mut Ui, model: &mut LossModel) -> bool {
    let mut changed = false;
    match model {
        LossModel::Manual { watts } => {
            changed |= value_row(
                ui,
                "Total loss",
                watts,
                spec("Total loss", 0.01, 0.0, 100_000.0, " W", 4),
            );
        }
        LossModel::Mosfet {
            rds_on_ohm,
            rms_current_a,
            eon_j,
            eoff_j,
            gate_charge_c,
            gate_drive_voltage_v,
        } => {
            changed |= value_row(
                ui,
                "RDS(on) @ temp",
                rds_on_ohm,
                spec("RDS(on) @ temp", 0.001, 0.0, 1000.0, " Ω", 4),
            );
            changed |= value_row(
                ui,
                "RMS current",
                rms_current_a,
                spec("RMS current", 0.01, 0.0, 10_000.0, " A", 3),
            );
            changed |= optional_value_row(
                ui,
                "Eon",
                eon_j,
                spec("Eon", 0.1, 0.0, 100_000.0, " µJ", 2),
                1.0e6,
            );
            changed |= optional_value_row(
                ui,
                "Eoff",
                eoff_j,
                spec("Eoff", 0.1, 0.0, 100_000.0, " µJ", 2),
                1.0e6,
            );
            changed |= optional_value_row(
                ui,
                "Gate charge",
                gate_charge_c,
                spec("Gate charge", 0.1, 0.0, 100_000.0, " nC", 2),
                1.0e9,
            );
            changed |= optional_value_row(
                ui,
                "Gate drive",
                gate_drive_voltage_v,
                spec("Gate drive", 0.1, 0.0, 100.0, " V", 2),
                1.0,
            );
        }
        LossModel::Diode {
            forward_voltage_v,
            average_current_a,
            reverse_recovery_energy_j,
        } => {
            changed |= value_row(
                ui,
                "Forward Vf",
                forward_voltage_v,
                spec("Forward Vf", 0.01, 0.0, 100.0, " V", 3),
            );
            changed |= value_row(
                ui,
                "Average current",
                average_current_a,
                spec("Average current", 0.01, 0.0, 10_000.0, " A", 3),
            );
            changed |= optional_value_row(
                ui,
                "Reverse recovery",
                reverse_recovery_energy_j,
                spec("Reverse recovery", 0.1, 0.0, 100_000.0, " µJ", 2),
                1.0e6,
            );
        }
        LossModel::Inductor {
            dcr_ohm,
            rms_current_a,
        } => {
            changed |= value_row(ui, "DCR", dcr_ohm, spec("DCR", 0.001, 0.0, 1000.0, " Ω", 4));
            changed |= value_row(
                ui,
                "RMS current",
                rms_current_a,
                spec("RMS current", 0.01, 0.0, 10_000.0, " A", 3),
            );
        }
        LossModel::Capacitor {
            esr_ohm,
            rms_current_a,
        } => {
            changed |= value_row(ui, "ESR", esr_ohm, spec("ESR", 0.001, 0.0, 1000.0, " Ω", 4));
            changed |= value_row(
                ui,
                "Ripple RMS",
                rms_current_a,
                spec("Ripple RMS", 0.01, 0.0, 10_000.0, " A", 3),
            );
        }
        LossModel::Resistor {
            resistance_ohm,
            rms_current_a,
        } => {
            changed |= value_row(
                ui,
                "Resistance",
                resistance_ohm,
                spec("Resistance", 0.001, 0.0, 1_000_000.0, " Ω", 4),
            );
            changed |= value_row(
                ui,
                "RMS current",
                rms_current_a,
                spec("RMS current", 0.01, 0.0, 10_000.0, " A", 3),
            );
        }
    }
    changed
}

fn loss_estimate_view(ui: &mut Ui, entry: &LossEntry, profile: &OperatingProfile) {
    ui.add_space(3.0);
    if !entry.is_configured() {
        ui.label(text_dim(
            "No configured loss values yet. Fill the model fields to calculate.",
            9.8,
        ));
        return;
    }
    match estimate_loss(entry, profile) {
        Ok(estimate) => {
            ui.horizontal(|ui| {
                let color = if estimate.complete {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                };
                badge(
                    ui,
                    if estimate.complete {
                        "COMPLETE"
                    } else {
                        "PARTIAL"
                    },
                    color,
                );
                ui.label(
                    RichText::new(format!("{:.4} W", estimate.total_w))
                        .font(FontId::new(12.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
            });
            for part in &estimate.parts {
                power_metric_row(ui, &part.label, format!("{:.4} W", part.watts));
            }
            for warning in &estimate.warnings {
                ui.label(
                    RichText::new(format!("• {warning}"))
                        .font(FontId::new(9.7, egui::FontFamily::Proportional))
                        .color(theme::WARNING),
                );
            }
        }
        Err(error) => {
            ui.label(
                RichText::new(error.to_string())
                    .font(FontId::new(10.0, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
            );
        }
    }
}

fn loss_table_and_apply(
    ui: &mut Ui,
    power: &mut PowerAnalysisState,
    board: &Board,
    outcome: &mut PowerPanelOutcome,
) {
    section_label(ui, "Active profile losses");
    let profile_index = power.selected_profile;
    let Some(profile) = power.profiles.get(profile_index).cloned() else {
        return;
    };
    let board_refs: std::collections::BTreeSet<String> = board
        .footprints
        .iter()
        .map(|footprint| footprint.reference.trim().to_ascii_uppercase())
        .collect();
    let entries: Vec<(String, LossEntry)> = power
        .losses
        .get(profile_index)
        .map(|entries| {
            entries
                .iter()
                .filter(|(_, entry)| entry.is_configured())
                .map(|(reference, entry)| (reference.clone(), entry.clone()))
                .collect()
        })
        .unwrap_or_default();
    if entries.is_empty() {
        ui.label(text_dim(
            "No configured loss entries for this profile. Select a component and fill its model.",
            10.0,
        ));
    } else {
        let mut total = 0.0;
        let mut partial = 0usize;
        let mut mapped = 0usize;
        let mut clicked = None;
        for (reference, entry) in &entries {
            match estimate_loss(entry, &profile) {
                Ok(estimate) => {
                    total += estimate.total_w;
                    if !estimate.complete {
                        partial += 1;
                    }
                    let on_board = board_refs.contains(&reference.to_ascii_uppercase());
                    if on_board {
                        mapped += 1;
                    }
                    ui.horizontal(|ui| {
                        let selected =
                            power.selected_component.as_deref() == Some(reference.as_str());
                        if ui.selectable_label(selected, reference.as_str()).clicked() {
                            clicked = Some(reference.clone());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{:.3} W", estimate.total_w))
                                        .font(FontId::new(10.0, theme::family_mono()))
                                        .color(if estimate.complete {
                                            theme::TEXT
                                        } else {
                                            theme::WARNING
                                        }),
                                )
                                .truncate(),
                            );
                        });
                    });
                    ui.label(text_dim(
                        format!(
                            "{} · {}{}",
                            entry.source.label(),
                            if estimate.complete {
                                "complete"
                            } else {
                                "partial"
                            },
                            if on_board { "" } else { " · not on board" }
                        ),
                        9.5,
                    ));
                }
                Err(error) => {
                    ui.label(
                        RichText::new(format!("{reference}: {error}"))
                            .font(FontId::new(9.7, egui::FontFamily::Proportional))
                            .color(theme::ERROR),
                    );
                }
            }
        }
        if let Some(reference) = clicked {
            power.selected_component = Some(reference);
        }
        ui.label(text_dim(
            format!(
                "Total configured: {total:.4} W · {partial} partial · {mapped} mapped to board parts"
            ),
            10.0,
        ));
        ui.add_space(4.0);
        let can_apply = mapped > 0 && profile.validate().is_ok();
        let clicked = ui
            .add_enabled(
                can_apply,
                Button::new(
                    RichText::new("Apply losses & solve thermal")
                        .font(FontId::new(12.0, theme::family_semibold()))
                        .color(Color32::from_rgb(4, 24, 22)),
                )
                .fill(theme::ACCENT)
                .stroke(egui::Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
                .corner_radius(8)
                .min_size(vec2(0.0, 32.0)),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        if clicked {
            outcome.apply_thermal = true;
        }
        ui.label(text_dim(
            "Replaces all board-part powers in Thermal with this profile's losses, sets ambient, switches to Thermal and solves.",
            9.6,
        ));
    }
    if let Some(error) = &power.apply_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
}

fn waveform_section(ui: &mut Ui, power: &mut PowerAnalysisState, selected_component: Option<&str>) {
    let mut import_path = None;
    if secondary_button(ui, "Import LTspice CSV...").clicked() {
        import_path = rfd::FileDialog::new()
            .set_title("Import LTspice waveform text/CSV")
            .add_filter("Waveform text", &["csv", "txt", "tsv"])
            .pick_file();
    }
    if let Some(path) = import_path {
        let _ = power.load_waveform(&path);
    }
    if let Some(error) = &power.waveform_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    if power.waveform.is_none() {
        ui.label(text_dim(
            "Export from LTspice: right-click the plot → Export data as text, then load the CSV/TXT here.",
            9.8,
        ));
        return;
    }
    let (file_name, sample_count, time_range, names, waveform_warnings) = {
        let waveform = power.waveform.as_ref().expect("waveform checked above");
        (
            waveform
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("waveform")
                .to_owned(),
            waveform.time_s.len(),
            waveform.time_range(),
            waveform
                .signals
                .iter()
                .map(|signal| signal.name.clone())
                .collect::<Vec<_>>(),
            waveform.warnings.clone(),
        )
    };
    ui.label(
        RichText::new(&file_name)
            .font(FontId::new(10.5, theme::family_mono()))
            .color(theme::TEXT),
    );
    if let Some((start, end)) = time_range {
        ui.label(text_dim(
            format!(
                "{} samples · time {:.6} to {:.6} s",
                sample_count, start, end
            ),
            9.8,
        ));
    }
    if names.len() < 2 {
        ui.label(text_dim(
            "Two signal columns (for example Vds and Id) are needed for average V×I.",
            9.8,
        ));
    }
    let mut voltage_index = power.waveform_voltage;
    let mut current_index = power.waveform_current;
    signal_selector(
        ui,
        "Voltage signal",
        "power_voltage",
        &names,
        &mut voltage_index,
    );
    signal_selector(
        ui,
        "Current signal",
        "power_current",
        &names,
        &mut current_index,
    );
    power.waveform_voltage = voltage_index;
    power.waveform_current = current_index;
    let selected_pair = match (voltage_index, current_index) {
        (Some(voltage), Some(current)) if voltage != current => Some((voltage, current)),
        _ => None,
    };
    let (signed_power, current_rms) = match selected_pair {
        Some((voltage, current)) => {
            let waveform = power.waveform.as_ref().expect("waveform checked above");
            (
                Some(
                    waveform
                        .average_power(voltage, current)
                        .map_err(|error| error.to_string()),
                ),
                waveform.signal_metrics(current).map(|metrics| metrics.rms),
            )
        }
        None => (None, None),
    };
    if let Some(rms) = current_rms {
        ui.label(text_dim(format!("Selected current RMS: {rms:.4} A"), 9.8));
    }
    if let Some(result) = &signed_power {
        match result {
            Ok(power_w) => {
                let color = if *power_w > 0.0 {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                };
                ui.label(
                    RichText::new(format!("Signed average V×I: {power_w:.4} W"))
                        .font(FontId::new(10.5, theme::family_mono()))
                        .color(color),
                );
                if *power_w <= 0.0 {
                    ui.label(
                        RichText::new("Check the voltage/current terminal sign convention; a dissipating device should give a positive average.")
                            .font(FontId::new(9.6, egui::FontFamily::Proportional))
                            .color(theme::WARNING),
                    );
                }
            }
            Err(error) => {
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(9.8, egui::FontFamily::Proportional))
                        .color(theme::ERROR),
                );
            }
        }
    }
    let can_assign = selected_component.is_some()
        && selected_pair.is_some()
        && signed_power
            .as_ref()
            .is_some_and(|result| matches!(result, Ok(value) if *value > 0.0));
    if ui
        .add_enabled(
            can_assign,
            Button::new(
                RichText::new("Use V×I for selected component")
                    .font(FontId::new(11.5, theme::family_semibold()))
                    .color(theme::TEXT),
            )
            .fill(theme::CARD_HOVER)
            .stroke(egui::Stroke::new(1.0, theme::BORDER_STRONG))
            .corner_radius(7)
            .min_size(vec2(0.0, 28.0)),
        )
        .clicked()
        && let (Some(reference), Some((voltage, current))) = (selected_component, selected_pair)
    {
        let _ = power.assign_waveform_loss(reference, voltage, current);
    }
    ui.label(text_dim(
        "Average V×I is signed and uses trapezoidal integration over the whole imported window; it is a device dissipation estimate, not a switching-loss separation.",
        9.6,
    ));
    for warning in waveform_warnings.iter().take(3) {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(9.6, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn signal_selector(
    ui: &mut Ui,
    label: &str,
    id: &str,
    names: &[String],
    selected: &mut Option<usize>,
) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt(id)
                .selected_text(
                    selected
                        .and_then(|index| names.get(index))
                        .map(String::as_str)
                        .unwrap_or("Select"),
                )
                .show_ui(ui, |ui| {
                    for (index, name) in names.iter().enumerate() {
                        if ui
                            .selectable_label(*selected == Some(index), name)
                            .clicked()
                        {
                            *selected = Some(index);
                        }
                    }
                });
        });
    });
}

fn auto_waveform_pair(signals: &[WaveformSignal]) -> (Option<usize>, Option<usize>) {
    let lower = |index: usize| signals[index].name.to_ascii_lowercase();
    let mut voltage = (0..signals.len()).find(|index| lower(*index).starts_with("v("));
    let mut current = (0..signals.len()).find(|index| lower(*index).starts_with("i("));
    if voltage.is_none() && current.is_none() && signals.len() >= 2 {
        voltage = Some(0);
        current = Some(1);
    }
    if voltage == current {
        current = (0..signals.len()).find(|index| Some(*index) != voltage);
    }
    (voltage, current)
}

fn cs_limitations(ui: &mut Ui, inventory: &ComponentInventory) {
    egui::CollapsingHeader::new("Component-intelligence limitations")
        .default_open(false)
        .show(ui, |ui| {
            for limitation in &inventory.limitations {
                ui.label(text_dim(format!("• {limitation}"), 9.6));
            }
            for warning in inventory.warnings.iter().take(8) {
                ui.label(
                    RichText::new(format!("• {warning}"))
                        .font(FontId::new(9.6, egui::FontFamily::Proportional))
                        .color(theme::WARNING),
                );
            }
        });
}

#[derive(Clone, Copy)]
struct ValueSpec<'a> {
    label: &'a str,
    speed: f64,
    min: f64,
    max: f64,
    suffix: &'a str,
    decimals: usize,
}

fn spec<'a>(
    label: &'a str,
    speed: f64,
    min: f64,
    max: f64,
    suffix: &'a str,
    decimals: usize,
) -> ValueSpec<'a> {
    ValueSpec {
        label,
        speed,
        min,
        max,
        suffix,
        decimals,
    }
}

fn value_row(ui: &mut Ui, label: &str, value: &mut f64, spec: ValueSpec<'_>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = ui
                .add(
                    egui::DragValue::new(value)
                        .speed(spec.speed)
                        .range(spec.min..=spec.max)
                        .fixed_decimals(spec.decimals)
                        .suffix(spec.suffix),
                )
                .on_hover_text(spec.label)
                .changed();
        });
    });
    changed
}

fn optional_value_row(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<f64>,
    spec: ValueSpec<'_>,
    scale: f64,
) -> bool {
    let mut enabled = value.is_some();
    let mut display = value.unwrap_or(0.0) / scale;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let drag = ui
                .add_enabled(
                    enabled,
                    egui::DragValue::new(&mut display)
                        .speed(spec.speed)
                        .range(spec.min..=spec.max)
                        .fixed_decimals(spec.decimals)
                        .suffix(spec.suffix),
                )
                .on_hover_text(spec.label);
            let checkbox = ui.checkbox(&mut enabled, "");
            if checkbox.changed() {
                *value = enabled.then_some(display * scale);
                changed = true;
            } else if drag.changed() && enabled {
                *value = Some(display * scale);
                changed = true;
            }
        });
    });
    changed
}

fn optional_text_row(ui: &mut Ui, label: &str, value: &mut Option<String>) -> bool {
    let mut changed = false;
    let mut text = value.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(110.0)
                    .hint_text("optional"),
            );
            if response.changed() {
                *value = (!text.trim().is_empty()).then_some(text.clone());
                changed = true;
            }
        });
    });
    changed
}

fn power_metric_row(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 9.8));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .font(FontId::new(10.0, theme::family_mono()))
                        .color(theme::TEXT),
                )
                .truncate(),
            );
        });
    });
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "—" }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use circuitscope_analysis::{ComponentClass, LossModel, ThermalSettings};

    use super::*;

    fn fixture_project() -> LoadedProject {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        circuitscope_kicad::import_project(path).unwrap()
    }

    #[test]
    fn inventory_is_built_from_the_board_on_open() {
        let project = fixture_project();
        let power = PowerAnalysisState::new(&project);
        assert_eq!(power.inventory.stats.total, 2);
        assert_eq!(power.inventory.stats.board_footprints, 2);
        assert!(power.inventory.component("R1").is_some());
        assert!(power.inventory.component("C1").is_some());
        assert_eq!(power.profiles.len(), 5);
        assert_eq!(power.losses.len(), power.profiles.len());
    }

    #[test]
    fn profile_losses_replace_thermal_powers_and_ambient() {
        let project = fixture_project();
        let mut power = PowerAnalysisState::new(&project);
        let r1 = project
            .board
            .footprints
            .iter()
            .position(|footprint| footprint.reference == "R1")
            .unwrap();
        power.losses[0].insert("R1".to_owned(), LossEntry::manual(0.5));
        power.profiles[0].ambient_c = 30.0;
        let mut powers = vec![9.0; project.board.footprints.len()];
        let mut settings = ThermalSettings::default();
        let report = power
            .apply_to_thermal(&project.board, &mut powers, &mut settings)
            .unwrap();
        assert_eq!(report.applied_components, 1);
        assert_eq!(report.partial_components, 0);
        assert!((powers[r1] - 0.5).abs() < 1.0e-12);
        assert!(
            powers
                .iter()
                .enumerate()
                .all(|(index, value)| index == r1 || *value == 0.0)
        );
        assert_eq!(settings.ambient_c, 30.0);
    }

    #[test]
    fn partial_and_unmapped_losses_are_reported_without_silent_substitution() {
        let project = fixture_project();
        let mut power = PowerAnalysisState::new(&project);
        power.profiles[0].switching_frequency_hz = Some(100_000.0);
        power.losses[0].insert(
            "R1".to_owned(),
            LossEntry {
                model: LossModel::Mosfet {
                    rds_on_ohm: 0.01,
                    rms_current_a: 10.0,
                    eon_j: None,
                    eoff_j: None,
                    gate_charge_c: None,
                    gate_drive_voltage_v: None,
                },
                source: LossSource::ModelEstimate,
                note: None,
            },
        );
        power.losses[0].insert("Q9".to_owned(), LossEntry::manual(0.25));
        let mut powers = vec![0.0; project.board.footprints.len()];
        let mut settings = ThermalSettings::default();
        let report = power
            .apply_to_thermal(&project.board, &mut powers, &mut settings)
            .unwrap();
        assert_eq!(report.applied_components, 1);
        assert_eq!(report.partial_components, 1);
        assert_eq!(report.skipped_unmapped, 1);
        assert!(report.warnings.iter().any(|warning| warning.contains("Q9")));
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("Switching loss"))
        );
    }

    #[test]
    fn applying_with_no_configured_loss_leaves_powers_untouched() {
        let project = fixture_project();
        let power = PowerAnalysisState::new(&project);
        let mut powers = vec![2.0; project.board.footprints.len()];
        let mut settings = ThermalSettings::default();
        assert!(
            power
                .apply_to_thermal(&project.board, &mut powers, &mut settings)
                .is_err()
        );
        assert!(powers.iter().all(|value| *value == 2.0));
        assert_eq!(
            power.inventory.component("R1").unwrap().class,
            ComponentClass::Resistor
        );
    }

    #[test]
    fn ltspice_fixture_loads_and_auto_selects_voltage_and_current() {
        let project = fixture_project();
        let mut power = PowerAnalysisState::new(&project);
        let waveform_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ltspice_demo.csv");
        power.load_waveform(waveform_path).unwrap();
        assert_eq!(power.waveform_voltage, Some(0));
        assert_eq!(power.waveform_current, Some(1));
        let waveform = power.waveform.as_ref().unwrap();
        assert!(waveform.average_power(0, 1).unwrap() > 0.0);
        assert!(power.waveform_error.is_none());
        let assigned = power.assign_waveform_loss("C1", 0, 1).unwrap();
        assert!(assigned > 0.0);
        let entry = power.losses[0].get("C1").unwrap();
        assert_eq!(entry.source, LossSource::LtspiceWaveform);
        assert!(entry.is_configured());
    }
}
