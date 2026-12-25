use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use circuitscope::analysis::AnalysisMode;
use circuitscope::scene::SceneMode;
use circuitscope::view2d::BoardSide;
use circuitscope::view3d::ViewPreset;
use circuitscope::{
    CircuitScopeApp, CurrentStartupOptions, LaunchOptions, LeftTab, PowerStartupOptions, ViewMode,
};
use eframe::egui;

const USAGE: &str = "\
Navelect CircuitScope — KiCad PCB inspection, visualization and analysis workspace

USAGE:
    circuitscope [PROJECT] [OPTIONS]

ARGUMENTS:
    PROJECT                 A .kicad_pro, .kicad_pcb file or KiCad project folder

OPTIONS:
    -p, --project <PATH>    Load a KiCad project
        --view <2d|3d>      Initial view (default: 2d)
        --side <top|bottom> Initial 2D side (default: top)
        --scene <board|stack>
                            Initial 3D structure (default: board)
        --preset <iso|top|bottom>
                            Initial 3D camera preset (default: iso)
        --select <ITEM>     Select an item at startup. ITEM is a reference
                            designator, or ref:, net:, layer:, pad:<ref>:<pin>,
                            track:, via:, zone: or footprint:
        --screenshot <PATH> Save a screenshot, then exit (development/QA)
        --width <PX>        Initial window width (default: 1440)
        --height <PX>       Initial window height (default: 900)
        --panel <layers|parts|nets|issues|analysis>
                            Initial workspace tab
        --power <REF=W>     Component power for the thermal model. May be
                            repeated; comma-separated entries are accepted.
        --ambient <C>       Thermal ambient temperature (default 25 °C)
        --convection <W/M2K>
                            Per-surface convection coefficient (default 10)
        --grid <MM>         Thermal grid cell size (default 0.5 mm)
        --solve-thermal     Run the board-level steady-state thermal solver
        --analysis <thermal|signal|power|pi|switching|revision>
                            Initial simulation mode
        --vin <V>           Power-stage input voltage
        --vout <V>          Power-stage output voltage
        --iout <A>          Power-stage output current
        --pout <W>          Power-stage output power (used if --iout is absent)
        --fsw <HZ>          Switching frequency
        --duty <0..1>       Operating-point duty-cycle override
        --power-component <REF>
                            Select an inventory component in Power Analysis
        --analyze-signal    Run the first-order microstrip signal analysis
        --waveform <PATH>   Load an LTspice CSV/TXT waveform into Power analysis
        --current-net <NET> Select a net for Power Integrity DC current analysis
        --current-source <REF:PAD>
                            Current-injection terminal for Power Integrity
        --current-sink <REF:PAD>
                            Current-withdrawal terminal for Power Integrity
        --current-a <A>     Terminal current for Power Integrity (default 1 A)
        --current-grid <MM>
                            Current-distribution grid (default 0.5 mm)
        --solve-current     Run the DC current-distribution solver
        --baseline <PATH>   Load a baseline .kicad_pcb for Revision Lab
        --report <PATH>     Write a Markdown engineering report after startup analyses
        --datasheet <PATH>  Load a local PDF datasheet for the selected component
        --coupling-aggressor <NET>
                            Analyze coupled microstrip with the selected net as victim
    -h, --help              Print this help
    -V, --version           Print the application version

Import, structural validation, 2D/3D visualisation, board-plane thermal,
first-order signal integrity, power-component/loss and DC current-distribution
workflows work offline.
Thermal results are board-plane temperatures, not component junction or case
temperatures. DC current density is a sheet-current estimate, not sign-off.
Full-physics engines and AI features are not included.";

struct CliOptions {
    project: Option<PathBuf>,
    view: ViewMode,
    screenshot: Option<PathBuf>,
    width: u32,
    height: u32,
    side: Option<BoardSide>,
    scene: Option<SceneMode>,
    preset: Option<ViewPreset>,
    select: Option<String>,
    panel: Option<LeftTab>,
    powers: Vec<(String, f64)>,
    ambient_c: Option<f64>,
    convection_w_m2k: Option<f64>,
    grid_mm: Option<f64>,
    solve_thermal: bool,
    analysis_mode: Option<AnalysisMode>,
    analyze_signal: bool,
    waveform: Option<PathBuf>,
    power_startup: PowerStartupOptions,
    current_startup: CurrentStartupOptions,
    baseline: Option<PathBuf>,
    report: Option<PathBuf>,
    datasheet: Option<PathBuf>,
    coupling_aggressor: Option<String>,
    help: bool,
    version: bool,
}

impl Default for CliOptions {
    fn default() -> Self {
        Self {
            project: None,
            view: ViewMode::TwoD,
            screenshot: None,
            width: 1440,
            height: 900,
            side: None,
            scene: None,
            preset: None,
            select: None,
            panel: None,
            powers: Vec::new(),
            ambient_c: None,
            convection_w_m2k: None,
            grid_mm: None,
            solve_thermal: false,
            analysis_mode: None,
            analyze_signal: false,
            waveform: None,
            power_startup: PowerStartupOptions::default(),
            current_startup: CurrentStartupOptions::default(),
            baseline: None,
            report: None,
            datasheet: None,
            coupling_aggressor: None,
            help: false,
            version: false,
        }
    }
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .format_timestamp(None)
        .init();

    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if options.version {
        println!("Navelect CircuitScope {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([options.width as f32, options.height as f32])
        .with_min_inner_size([1100.0, 700.0])
        .with_title("Navelect CircuitScope")
        .with_app_id("navelect-circuitscope")
        .with_icon(window_icon());

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let launch = LaunchOptions {
        project: options.project,
        view: options.view,
        screenshot: options.screenshot,
        width: options.width,
        height: options.height,
        side: options.side,
        scene: options.scene,
        preset: options.preset,
        select: options.select,
        panel: options.panel,
        powers: options.powers,
        ambient_c: options.ambient_c,
        convection_w_m2k: options.convection_w_m2k,
        grid_mm: options.grid_mm,
        solve_thermal: options.solve_thermal,
        analysis_mode: options.analysis_mode,
        analyze_signal: options.analyze_signal,
        waveform: options.waveform,
        power_startup: options.power_startup,
        current_startup: options.current_startup,
        baseline: options.baseline,
        report: options.report,
        datasheet: options.datasheet,
        coupling_aggressor: options.coupling_aggressor,
    };
    let result = eframe::run_native(
        "Navelect CircuitScope",
        native_options,
        Box::new(move |cc| Ok(Box::new(CircuitScopeApp::new(cc, launch)))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("failed to start Navelect CircuitScope: {error}");
            ExitCode::from(1)
        }
    }
}

fn parse_args(arguments: impl Iterator<Item = String>) -> Result<CliOptions, String> {
    let mut options = CliOptions::default();
    let mut arguments = arguments.peekable();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => options.help = true,
            "-V" | "--version" => options.version = true,
            "-p" | "--project" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| format!("{argument} requires a path"))?;
                options.project = Some(PathBuf::from(value));
            }
            "--view" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--view requires '2d' or '3d'".to_owned())?;
                options.view = match value.to_ascii_lowercase().as_str() {
                    "2d" => ViewMode::TwoD,
                    "3d" => ViewMode::ThreeD,
                    other => {
                        return Err(format!("unknown view '{other}'; expected '2d' or '3d'"));
                    }
                };
            }
            "--screenshot" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--screenshot requires a path".to_owned())?;
                options.screenshot = Some(PathBuf::from(value));
            }
            "--side" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--side requires 'top' or 'bottom'".to_owned())?;
                options.side = Some(match value.to_ascii_lowercase().as_str() {
                    "top" => BoardSide::Top,
                    "bottom" => BoardSide::Bottom,
                    other => {
                        return Err(format!(
                            "unknown side '{other}'; expected 'top' or 'bottom'"
                        ));
                    }
                });
            }
            "--scene" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--scene requires 'board' or 'stack'".to_owned())?;
                options.scene = Some(match value.to_ascii_lowercase().as_str() {
                    "board" => SceneMode::Board,
                    "stack" => SceneMode::Stack,
                    other => {
                        return Err(format!(
                            "unknown scene '{other}'; expected 'board' or 'stack'"
                        ));
                    }
                });
            }
            "--preset" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--preset requires 'iso', 'top' or 'bottom'".to_owned())?;
                options.preset = Some(match value.to_ascii_lowercase().as_str() {
                    "iso" => ViewPreset::Iso,
                    "top" => ViewPreset::Top,
                    "bottom" => ViewPreset::Bottom,
                    other => {
                        return Err(format!(
                            "unknown preset '{other}'; expected 'iso', 'top' or 'bottom'"
                        ));
                    }
                });
            }
            "--select" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--select requires an item specification".to_owned())?;
                options.select = Some(value);
            }
            "--panel" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--panel requires a workspace tab".to_owned())?;
                options.panel = Some(match value.to_ascii_lowercase().as_str() {
                    "layers" => LeftTab::Layers,
                    "parts" => LeftTab::Components,
                    "nets" => LeftTab::Nets,
                    "issues" => LeftTab::Issues,
                    "analysis" => LeftTab::Analysis,
                    other => {
                        return Err(format!(
                            "unknown panel '{other}'; expected layers, parts, nets, issues or analysis"
                        ));
                    }
                });
            }
            "--power" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--power requires entries like U1=0.5".to_owned())?;
                parse_power_entries(&value, &mut options.powers)?;
            }
            "--ambient" => {
                options.ambient_c = Some(parse_finite_f64(&mut arguments, "--ambient")?);
            }
            "--convection" => {
                let value = parse_finite_f64(&mut arguments, "--convection")?;
                if value <= 0.0 {
                    return Err("convection must be greater than zero".to_owned());
                }
                options.convection_w_m2k = Some(value);
            }
            "--grid" => {
                let value = parse_finite_f64(&mut arguments, "--grid")?;
                if !(0.05..=10.0).contains(&value) {
                    return Err("grid must be between 0.05 and 10 mm".to_owned());
                }
                options.grid_mm = Some(value);
            }
            "--solve-thermal" => options.solve_thermal = true,
            "--analysis" => {
                let value = arguments.next().ok_or_else(|| {
                    "--analysis requires 'thermal', 'signal', 'power' or 'pi'".to_owned()
                })?;
                options.analysis_mode = Some(match value.to_ascii_lowercase().as_str() {
                    "thermal" => AnalysisMode::Thermal,
                    "signal" | "si" => AnalysisMode::SignalIntegrity,
                    "power" => AnalysisMode::Power,
                    "pi" | "current" | "power-integrity" => AnalysisMode::PowerIntegrity,
                    "switch" | "switching" | "em" | "switching-em" => AnalysisMode::Switching,
                    "revision" | "revision-lab" | "compare" => AnalysisMode::RevisionLab,
                    other => {
                        return Err(format!(
                            "unknown analysis '{other}'; expected 'thermal', 'signal', 'power', 'pi', 'switching' or 'revision'"
                        ));
                    }
                });
            }
            "--vin" => {
                let value = parse_finite_f64(&mut arguments, "--vin")?;
                if value <= 0.0 {
                    return Err("--vin must be greater than zero".to_owned());
                }
                options.power_startup.input_voltage_v = Some(value);
            }
            "--vout" => {
                let value = parse_finite_f64(&mut arguments, "--vout")?;
                if value <= 0.0 {
                    return Err("--vout must be greater than zero".to_owned());
                }
                options.power_startup.output_voltage_v = Some(value);
            }
            "--iout" => {
                let value = parse_finite_f64(&mut arguments, "--iout")?;
                if value < 0.0 {
                    return Err("--iout cannot be negative".to_owned());
                }
                options.power_startup.output_current_a = Some(value);
            }
            "--pout" => {
                let value = parse_finite_f64(&mut arguments, "--pout")?;
                if value < 0.0 {
                    return Err("--pout cannot be negative".to_owned());
                }
                options.power_startup.output_power_w = Some(value);
            }
            "--fsw" => {
                let value = parse_finite_f64(&mut arguments, "--fsw")?;
                if value <= 0.0 {
                    return Err("--fsw must be greater than zero".to_owned());
                }
                options.power_startup.switching_frequency_hz = Some(value);
            }
            "--duty" => {
                let value = parse_finite_f64(&mut arguments, "--duty")?;
                if !(value > 0.0 && value < 1.0) {
                    return Err("--duty must be strictly between 0 and 1".to_owned());
                }
                options.power_startup.duty_cycle = Some(value);
            }
            "--power-component" => {
                let value = arguments.next().ok_or_else(|| {
                    "--power-component requires a reference designator".to_owned()
                })?;
                options.power_startup.component = Some(value);
            }
            "--analyze-signal" => options.analyze_signal = true,
            "--waveform" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--waveform requires a path".to_owned())?;
                options.waveform = Some(PathBuf::from(value));
            }
            "--current-net" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--current-net requires a net name".to_owned())?;
                options.current_startup.net = Some(value);
            }
            "--current-source" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--current-source requires REF:PAD or REF".to_owned())?;
                options.current_startup.source = Some(value);
            }
            "--current-sink" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--current-sink requires REF:PAD or REF".to_owned())?;
                options.current_startup.sink = Some(value);
            }
            "--current-a" => {
                let value = parse_finite_f64(&mut arguments, "--current-a")?;
                if value <= 0.0 {
                    return Err("--current-a must be greater than zero".to_owned());
                }
                options.current_startup.current_a = Some(value);
            }
            "--current-grid" => {
                let value = parse_finite_f64(&mut arguments, "--current-grid")?;
                if value <= 0.0 {
                    return Err("--current-grid must be greater than zero".to_owned());
                }
                options.current_startup.grid_mm = Some(value);
            }
            "--solve-current" => options.current_startup.solve = true,
            "--baseline" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--baseline requires a .kicad_pcb path".to_owned())?;
                options.baseline = Some(PathBuf::from(value));
            }
            "--report" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--report requires an output path".to_owned())?;
                options.report = Some(PathBuf::from(value));
            }
            "--datasheet" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--datasheet requires a PDF path".to_owned())?;
                options.datasheet = Some(PathBuf::from(value));
            }
            "--coupling-aggressor" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--coupling-aggressor requires a net name".to_owned())?;
                options.coupling_aggressor = Some(value);
            }
            "--width" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--width requires a value".to_owned())?;
                options.width = value
                    .parse()
                    .ok()
                    .filter(|width| *width >= 800)
                    .ok_or_else(|| "width must be an integer of at least 800".to_owned())?;
            }
            "--height" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| "--height requires a value".to_owned())?;
                options.height = value
                    .parse()
                    .ok()
                    .filter(|height| *height >= 600)
                    .ok_or_else(|| "height must be an integer of at least 600".to_owned())?;
            }
            value if value.starts_with('-') => {
                return Err(format!("unknown option '{value}'"));
            }
            value => {
                if options.project.is_some() {
                    return Err(format!(
                        "multiple positional paths supplied; unexpected '{value}'"
                    ));
                }
                options.project = Some(PathBuf::from(value));
            }
        }
    }
    Ok(options)
}

fn parse_power_entries(value: &str, output: &mut Vec<(String, f64)>) -> Result<(), String> {
    for entry in value.split(',') {
        let entry = entry.trim();
        let (reference, watts) = entry
            .split_once('=')
            .ok_or_else(|| format!("power entry '{entry}' must look like REF=WATTS"))?;
        let reference = reference.trim();
        if reference.is_empty() {
            return Err("power entry is missing a reference designator".to_owned());
        }
        let watts = watts
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|watts| watts.is_finite() && *watts >= 0.0)
            .ok_or_else(|| format!("power for {reference} must be finite and non-negative"))?;
        output.push((reference.to_owned(), watts));
    }
    Ok(())
}

fn parse_finite_f64(
    arguments: &mut impl Iterator<Item = String>,
    flag: &str,
) -> Result<f64, String> {
    let value = arguments
        .next()
        .ok_or_else(|| format!("{flag} requires a numeric value"))?;
    value
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("{flag} requires a finite numeric value"))
}

fn window_icon() -> Arc<egui::IconData> {
    match image::load_from_memory_with_format(
        include_bytes!("../assets/icon.png"),
        image::ImageFormat::Png,
    ) {
        Ok(image) => {
            let image = image.to_rgba8();
            let (width, height) = image.dimensions();
            Arc::new(egui::IconData {
                rgba: image.into_raw(),
                width,
                height,
            })
        }
        Err(error) => {
            log::warn!("could not decode application icon: {error}");
            Arc::new(egui::IconData {
                rgba: vec![0; 4],
                width: 1,
                height: 1,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<CliOptions, String> {
        parse_args(arguments.iter().map(|value| (*value).to_owned()))
    }

    #[test]
    fn parses_project_and_display_options() {
        let options = parse(&[
            "project.kicad_pro",
            "--view",
            "3d",
            "--side",
            "bottom",
            "--scene",
            "stack",
            "--preset",
            "top",
            "--select",
            "ref:U1",
            "--screenshot",
            "out.png",
        ])
        .unwrap();
        assert_eq!(options.project, Some(PathBuf::from("project.kicad_pro")));
        assert_eq!(options.view, ViewMode::ThreeD);
        assert_eq!(options.side, Some(BoardSide::Bottom));
        assert_eq!(options.scene, Some(SceneMode::Stack));
        assert_eq!(options.preset, Some(ViewPreset::Top));
        assert_eq!(options.select.as_deref(), Some("ref:U1"));
        assert_eq!(options.screenshot, Some(PathBuf::from("out.png")));
    }

    #[test]
    fn rejects_unknown_values() {
        assert!(parse(&["--view", "sideways"]).is_err());
        assert!(parse(&["--width", "100"]).is_err());
        assert!(parse(&["--select"]).is_err());
        assert!(parse(&["--unknown"]).is_err());
    }

    #[test]
    fn parses_thermal_analysis_options() {
        let options = parse(&[
            "board.kicad_pcb",
            "--panel",
            "analysis",
            "--power",
            "U1=0.5,R1=0.1",
            "--ambient",
            "40",
            "--convection",
            "12.5",
            "--grid",
            "0.5",
            "--solve-thermal",
        ])
        .unwrap();
        assert_eq!(options.panel, Some(LeftTab::Analysis));
        assert_eq!(
            options.powers,
            vec![("U1".to_owned(), 0.5), ("R1".to_owned(), 0.1)]
        );
        assert_eq!(options.ambient_c, Some(40.0));
        assert_eq!(options.convection_w_m2k, Some(12.5));
        assert_eq!(options.grid_mm, Some(0.5));
        assert!(options.solve_thermal);
    }

    #[test]
    fn rejects_invalid_thermal_options() {
        assert!(parse(&["--power", "U1"]).is_err());
        assert!(parse(&["--power", "U1=-1"]).is_err());
        assert!(parse(&["--power", "=1"]).is_err());
        assert!(parse(&["--ambient", "NaN"]).is_err());
        assert!(parse(&["--convection", "0"]).is_err());
        assert!(parse(&["--grid", "50"]).is_err());
        assert!(parse(&["--panel", "bogus"]).is_err());
    }

    #[test]
    fn parses_signal_integrity_options() {
        let options = parse(&[
            "board.kicad_pcb",
            "--select",
            "net:/VCC",
            "--analysis",
            "signal",
            "--analyze-signal",
        ])
        .unwrap();
        assert_eq!(options.select.as_deref(), Some("net:/VCC"));
        assert_eq!(options.analysis_mode, Some(AnalysisMode::SignalIntegrity));
        assert!(options.analyze_signal);
        assert!(parse(&["--analysis", "bogus"]).is_err());
    }

    #[test]
    fn parses_power_analysis_mode() {
        let options = parse(&["board.kicad_pcb", "--analysis", "power"]).unwrap();
        assert_eq!(options.analysis_mode, Some(AnalysisMode::Power));
    }

    #[test]
    fn parses_power_integrity_options() {
        let options = parse(&[
            "board.kicad_pcb",
            "--analysis",
            "pi",
            "--current-net",
            "GND",
            "--current-source",
            "J2:1",
            "--current-sink",
            "C1:2",
            "--current-a",
            "0.25",
            "--current-grid",
            "0.25",
            "--solve-current",
        ])
        .unwrap();
        assert_eq!(options.analysis_mode, Some(AnalysisMode::PowerIntegrity));
        assert_eq!(options.current_startup.net.as_deref(), Some("GND"));
        assert_eq!(options.current_startup.source.as_deref(), Some("J2:1"));
        assert_eq!(options.current_startup.sink.as_deref(), Some("C1:2"));
        assert_eq!(options.current_startup.current_a, Some(0.25));
        assert_eq!(options.current_startup.grid_mm, Some(0.25));
        assert!(options.current_startup.solve);
        assert!(parse(&["board.kicad_pcb", "--current-a", "0"]).is_err());
        assert!(parse(&["board.kicad_pcb", "--current-grid", "0"]).is_err());
    }

    #[test]
    fn parses_switching_analysis_mode() {
        let options = parse(&["board.kicad_pcb", "--analysis", "switching"]).unwrap();
        assert_eq!(options.analysis_mode, Some(AnalysisMode::Switching));
        assert_eq!(
            parse(&["board.kicad_pcb", "--analysis", "em"])
                .unwrap()
                .analysis_mode,
            Some(AnalysisMode::Switching)
        );
    }

    #[test]
    fn parses_revision_analysis_mode() {
        let options = parse(&["board.kicad_pcb", "--analysis", "revision"]).unwrap();
        assert_eq!(options.analysis_mode, Some(AnalysisMode::RevisionLab));
        assert_eq!(
            parse(&["board.kicad_pcb", "--analysis", "revision-lab"])
                .unwrap()
                .analysis_mode,
            Some(AnalysisMode::RevisionLab)
        );
        let options = parse(&["board.kicad_pcb", "--baseline", "prev.kicad_pcb"]).unwrap();
        assert_eq!(options.baseline, Some(PathBuf::from("prev.kicad_pcb")));
        let options = parse(&["board.kicad_pcb", "--report", "report.md"]).unwrap();
        assert_eq!(options.report, Some(PathBuf::from("report.md")));
        let options = parse(&["board.kicad_pcb", "--datasheet", "part.pdf"]).unwrap();
        assert_eq!(options.datasheet, Some(PathBuf::from("part.pdf")));
        let options = parse(&["board.kicad_pcb", "--coupling-aggressor", "AGGR"]).unwrap();
        assert_eq!(options.coupling_aggressor.as_deref(), Some("AGGR"));
    }

    #[test]
    fn parses_power_waveform_option() {
        let options = parse(&["board.kicad_pcb", "--waveform", "ltspice.csv"]).unwrap();
        assert_eq!(options.waveform, Some(PathBuf::from("ltspice.csv")));
    }

    #[test]
    fn parses_power_startup_conditions() {
        let options = parse(&[
            "board.kicad_pcb",
            "--vin",
            "24",
            "--vout",
            "12",
            "--iout",
            "5",
            "--fsw",
            "100000",
            "--duty",
            "0.5",
            "--power-component",
            "Q1",
        ])
        .unwrap();
        assert_eq!(options.power_startup.input_voltage_v, Some(24.0));
        assert_eq!(options.power_startup.output_voltage_v, Some(12.0));
        assert_eq!(options.power_startup.output_current_a, Some(5.0));
        assert_eq!(
            options.power_startup.switching_frequency_hz,
            Some(100_000.0)
        );
        assert_eq!(options.power_startup.duty_cycle, Some(0.5));
        assert_eq!(options.power_startup.component.as_deref(), Some("Q1"));
        assert!(parse(&["board.kicad_sch", "--duty", "1.5"]).is_err());
        assert!(parse(&["board.kicad_pcb", "--vin", "0"]).is_err());
    }
}
