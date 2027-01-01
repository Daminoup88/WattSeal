#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    net::SocketAddr,
    process::{Child, Command},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use bpaf::{OptionParser, Parser, construct, long, short};
use collector::{Collector, ConsumptionUnit};
use common::WINDOW_ICON_BYTES;
use connectors::{Connectors, DatabaseConnector, MqttConfig, MqttConnector};
use tray_icon::{
    TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
#[cfg(not(target_os = "linux"))]
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::WindowId,
};

#[cfg(target_os = "windows")]
fn attach_console_for_cli() {
    use std::os::windows::io::RawHandle;

    use windows_sys::Win32::{
        Foundation::{ERROR_ACCESS_DENIED, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle},
    };

    // No arguments means a normal GUI launch.
    if std::env::args_os().nth(1).is_none() {
        return;
    }

    // Attach to the launching terminal. ERROR_ACCESS_DENIED also means that this process is already attached to a console, which is fine.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
            return;
        }
    }

    // Open the console output device and redirect both standard streams.
    let console_name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
    let console = unsafe {
        CreateFileW(
            console_name.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if console == INVALID_HANDLE_VALUE {
        return;
    }

    // Keep this handle alive for the process lifetime: the standard handles reference it, and Windows reclaims it when the process exits.
    let console = console as RawHandle;
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, console as _);
        SetStdHandle(STD_ERROR_HANDLE, console as _);
    }
}

/// Configuration options for the application.
#[derive(Debug, Clone)]
struct Options {
    ui_mode: bool,
    background_mode: bool,
    headless_mode: bool,
    mqtt_id: Option<String>,
    mqtt_addr: Option<SocketAddr>,
    mqtt_unit: Option<ConsumptionUnit>,
    home_assistant: bool,
    process_limit: Option<usize>,
    mqtt_user: Option<String>,
    mqtt_pass: Option<String>,
    mqtt_tls: bool,
    db_mode: bool,
    data_dir: Option<std::path::PathBuf>,
    #[cfg(target_os = "windows")]
    install_cpu_driver: bool,
    #[cfg(target_os = "windows")]
    uninstall_cpu_driver: bool,
}

/// Returns options parser to run
fn options() -> OptionParser<Options> {
    let ui_mode = long("ui")
        .help("Launch Wattseal with the graphical user interface.")
        .switch();

    let background_mode = short('b')
        .long("background")
        .long("bg")
        .help(
            "Runs Wattseal in the background. It's possible to return to the
            UI mode from the tray icons",
        )
        .switch();

    let headless_mode = long("headless")
        .help("Runs only Wattseal sensors, without UI and tray icon.")
        .switch();

    let mqtt_id = long("mqtt-id")
        .help("Identifier used as the root of MQTT topics (e.g. my-machine/cpu, my-machine/ram). Requires --mqtt-addr to be set. Defaults to \"wattseal_collector\".")
        .argument::<String>("ID")
        .optional();

    let mqtt_addr = long("mqtt-addr")
        .help("Specify MQTT broker address to send sensors data.")
        .argument::<SocketAddr>("ADDRESS")
        .optional();

    let mqtt_unit = long("mqtt-unit")
        .help(
            "Unit for collector consumption values published via MQTT. \
       One of: uj (microjoules), wh (watt-hours). \
       If omitted, returns raw collector values with their original unit (uj).",
        )
        .argument::<String>("UNIT")
        .parse(|s| match s.as_str() {
            "uj" => Ok(ConsumptionUnit::UJoule),
            "wh" => Ok(ConsumptionUnit::WattHour),
            other => Err(format!("Unknown returns unit '{}' for MQTT: expected uj or wh.", other)),
        })
        .optional();

    let home_assistant = long("home-assistant")
        .help("Simple mode for Home Assistant integration: disables process metrics, enables MQTT discovery and publishes Wh data.")
        .switch();

    let process_limit = long("process-limit")
        .help("Maximum number of processes to collect. Defaults to 10, or 0 with --home-assistant.")
        .argument::<usize>("LIMIT")
        .optional();

    let mqtt_user = long("mqtt-user")
        .help("Username for MQTT broker authentication.")
        .argument::<String>("USER")
        .optional();

    let mqtt_pass = long("mqtt-pass")
        .help("Password for MQTT broker authentication.")
        .argument::<String>("PASS")
        .optional();

    let mqtt_tls = long("mqtt-tls").help("Enable TLS for MQTT broker connection.").switch();

    let db_mode = long("no-db")
        .help("Do not save sensors metrics in local database.")
        .flag(false, true);

    let data_dir = long("data-dir")
        .help("Store the database and logs in this folder instead of the OS default (no legacy migration).")
        .argument::<std::path::PathBuf>("PATH")
        .optional();

    let description = "WattSeal - Per-app power monitoring tool";

    #[cfg(target_os = "windows")]
    {
        let install_cpu_driver = long("install-cpu-driver")
            .help("Install the Windows CPU MSR driver (requires Administrator privileges).")
            .switch();

        let uninstall_cpu_driver = long("uninstall-cpu-driver")
            .help("Uninstall the Windows CPU MSR driver (requires Administrator privileges).")
            .switch();

        return construct!(Options {
            ui_mode,
            background_mode,
            headless_mode,
            mqtt_id,
            mqtt_addr,
            mqtt_unit,
            home_assistant,
            process_limit,
            mqtt_user,
            mqtt_pass,
            mqtt_tls,
            db_mode,
            data_dir,
            install_cpu_driver,
            uninstall_cpu_driver,
        })
        .to_options()
        .descr(description);
    }

    #[cfg(not(target_os = "windows"))]
    {
        return construct!(Options {
            ui_mode,
            background_mode,
            headless_mode,
            mqtt_id,
            mqtt_addr,
            mqtt_unit,
            home_assistant,
            process_limit,
            mqtt_user,
            mqtt_pass,
            mqtt_tls,
            db_mode,
            data_dir,
        })
        .to_options()
        .descr(description);
    }
}

/// Spawns the UI subprocess if not already running.
fn spawn_ui(ui_child: &Arc<Mutex<Option<Child>>>) -> Result<(), String> {
    let mut guard = ui_child.lock().map_err(|e| {
        let msg = format!("Failed to lock UI child mutex: {}", e);
        common::clog!("✗ {msg}");
        msg
    })?;
    let already_running = guard.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
    if already_running {
        return Ok(());
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = Command::new(exe);
        cmd.arg("--ui");
        if let Some(dir) = common::paths::custom_data_dir() {
            cmd.arg("--data-dir").arg(dir); // UI must use the same folder as the collector
        }
        match cmd.spawn() {
            Ok(child) => {
                *guard = Some(child);
                Ok(())
            }
            Err(e) => {
                let msg = format!("Failed to spawn UI process: {}", e);
                common::clog!("✗ {msg}");
                #[cfg(target_os = "windows")]
                if std::env::var("ICED_BACKEND").as_deref() != Ok("tiny-skia") {
                    // Safe on Windows even in multi-threaded
                    unsafe {
                        std::env::set_var("ICED_BACKEND", "tiny-skia");
                    }
                    drop(guard);
                    return spawn_ui(ui_child);
                }
                Err(msg)
            }
        }
    } else {
        let msg = "Failed to determine current executable path".to_string();
        common::clog!("✗ {msg}");
        Err(msg)
    }
}

/// Loads the application icon from the embedded PNG for the system tray.
fn load_tray_icon() -> Option<tray_icon::Icon> {
    let img = image::load_from_memory(WINDOW_ICON_BYTES).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// Sets up the tray icon menu, event handlers, and builds the tray icon.
/// Returns `Some(TrayIcon)` on success, `None` if icon loading or tray creation fails.
fn setup_tray(ui_child: &Arc<Mutex<Option<Child>>>) -> Option<tray_icon::TrayIcon> {
    let tray_menu = Menu::new();
    let open_ui_i = MenuItem::new("Open UI", true, None);
    let quit_i = MenuItem::new("Quit", true, None);
    let open_ui_id = open_ui_i.id().to_owned();
    let quit_id = quit_i.id().to_owned();

    tray_menu
        .append_items(&[&open_ui_i, &PredefinedMenuItem::separator(), &quit_i])
        .ok();

    let ui_child_menu = Arc::clone(ui_child);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == open_ui_id {
            spawn_ui(&ui_child_menu).ok();
        } else if event.id == quit_id {
            if let Ok(mut child_guard) = ui_child_menu.lock() {
                if let Some(c) = child_guard.as_mut() {
                    let _ = c.kill();
                }
            }
            std::process::exit(0);
        }
    }));

    let ui_child_tray = Arc::clone(ui_child);
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::DoubleClick { .. } = event {
            spawn_ui(&ui_child_tray).ok();
        }
    }));

    let icon = load_tray_icon()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("WattSeal")
        .with_icon(icon)
        .build()
        .ok()
}

/// Linux: `libappindicator-sys` panics if no appindicator shared library is available.
/// Check for the presence of a known appindicator library before trying to load it.
#[cfg(target_os = "linux")]
fn appindicator_available() -> bool {
    const CANDIDATES: [&str; 4] = [
        "libayatana-appindicator3.so.1",
        "libappindicator3.so.1",
        "libayatana-appindicator3.so",
        "libappindicator3.so",
    ];
    CANDIDATES
        .iter()
        .any(|name| unsafe { libloading::Library::new(name).is_ok() })
}

/// Linux: try to initialise GTK, create the tray icon and run the GTK event loop.
/// Returns `true` if the tray was set up and the GTK loop ran (i.e. the app lifecycle
/// was fully handled). Returns `false` if setup failed so the caller can fall back.
#[cfg(target_os = "linux")]
fn run_linux_tray(ui_child: &Arc<Mutex<Option<Child>>>) -> bool {
    if !appindicator_available() {
        common::clog!(
            "⚠ No appindicator library found (libayatana-appindicator3 / libappindicator3), \
             tray icon disabled"
        );
        return false;
    }

    if gtk::init().is_err() {
        return false;
    }

    let _tray_icon = match setup_tray(ui_child) {
        Some(t) => t,
        None => return false,
    };

    // Monitor UI child process via GTK periodic callback
    let ui_child_watcher = Arc::clone(ui_child);
    gtk::glib::timeout_add_local(Duration::from_millis(250), move || {
        if let Ok(mut guard) = ui_child_watcher.lock() {
            if let Some(child) = guard.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    let code = status.code().unwrap_or(0);
                    *guard = None;
                    if code == common::EXIT_CODE_SHUTDOWN_ALL {
                        std::process::exit(0);
                    }
                }
            }
        }
        gtk::glib::ControlFlow::Continue
    });

    gtk::main();
    true
}

const DEFAULT_SAMPLING_INTERVAL: Duration = Duration::from_secs(1);

/// Longest gap between samples that still counts as running time.
/// Well above a slow iteration, such as one that waits 5 s for a busy database.
const MAX_SAMPLE_GAP: Duration = Duration::from_secs(30);

/// Initializes the collector and configured output connectors.
fn init_collector_and_connectors(options: &Options) -> Result<(Collector, Connectors), String> {
    let mut collector = Collector::new().map_err(|e| format!("Failed to create Collector: {e}"))?;
    let process_limit = options
        .process_limit
        .unwrap_or(if options.home_assistant { 0 } else { 10 });
    collector.set_process_limit(process_limit);

    let database = if options.db_mode {
        Some(DatabaseConnector::new(collector.hardware_info())?)
    } else {
        None
    };

    let mqtt = if let Some(mqtt_addr) = options.mqtt_addr {
        let id = options.mqtt_id.clone().unwrap_or_else(|| {
            std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "wattseal_collector".to_string())
        });
        let mut config = MqttConfig::new(id, mqtt_addr);
        config.home_assistant = options.home_assistant;
        config.user = options.mqtt_user.clone();
        config.pass = options.mqtt_pass.clone();
        config.tls = options.mqtt_tls;

        if options.home_assistant {
            config.unit = Some(ConsumptionUnit::WattHour);
        } else {
            config.unit = options.mqtt_unit;
        }

        Some(MqttConnector::new(config, collector.hardware_info())?)
    } else {
        None
    };

    let connectors = Connectors::new(database, mqtt);
    Ok((collector, connectors))
}

/// Returns `true` if the system or the process was suspended before or while the sample was taken.
/// On Windows, `Instant` keeps running during sleep, so such a sample contains idle energy for the whole gap.
fn spans_suspension(since_last_sample: Duration, sampling_time: Duration) -> bool {
    since_last_sample.max(sampling_time) > MAX_SAMPLE_GAP
}

fn run_collector_loop(mut collector: Collector, mut connectors: Connectors) {
    let interval = DEFAULT_SAMPLING_INTERVAL;
    #[cfg(debug_assertions)]
    let mut iteration = 0u64;

    // Wait at least one interval before first collection to avoid skewed delta readings
    thread::sleep(interval);

    #[cfg(debug_assertions)]
    println!(
        "\n========== POWER CONSUMPTION MONITORING ==========\nLogging to configured outputs every {:?}. Press Ctrl+C to stop.\n",
        interval
    );

    loop {
        let start = Instant::now();
        let sample = collector.sample();
        let skip_sample = spans_suspension(sample.duration, start.elapsed());
        #[cfg(debug_assertions)]
        {
            println!("\n--- Iteration {} ---", iteration);
            for sensor_data in &sample.data {
                println!("{sensor_data}");
            }
        }
        if skip_sample {
            common::clog!("⚠ Sample skipped: the system or the collector was suspended");
        } else {
            connectors.handle_sample(&sample);
        }

        #[cfg(debug_assertions)]
        {
            iteration += 1;
            if start.elapsed() > interval {
                eprintln!(
                    "WARNING: Iteration {} took longer than {:?} s.",
                    iteration,
                    interval.as_secs()
                );
            }
        }
        let elapsed = start.elapsed();
        if elapsed < interval {
            thread::sleep(interval - elapsed);
        }
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    attach_console_for_cli();

    let options = options().run();
    common::paths::init(options.data_dir.as_ref());

    #[cfg(target_os = "windows")]
    {
        if options.install_cpu_driver {
            collector::sensors::cpu::windows_cpu::install();
            return;
        }

        if options.uninstall_cpu_driver {
            collector::sensors::cpu::windows_cpu::uninstall();
            return;
        }

        // Prevent UI process from trying to setup the driver again
        if !options.ui_mode {
            collector::sensors::cpu::windows_cpu::setup();
        }
    }

    if !options.db_mode && options.mqtt_addr.is_none() {
        let msg = format!("Impossible to run without both local data storage and an MQTT broker.");
        common::clog!("✗ {msg}");
        return;
    }

    if options.mqtt_addr.is_none() && options.mqtt_id.is_some() {
        let msg = format!("An MQTT broker address must be entered in order to specify the collector's MQTT topic.");
        common::clog!("✗ {msg}");
        return;
    }

    if options.headless_mode && (options.ui_mode || options.background_mode) {
        let msg = format!("Impossible to run headless mode if UI or background mode is enabled");
        common::clog!("✗ {msg}");
        return;
    }

    if options.ui_mode {
        if let Err(err) = ui::run() {
            common::clog!("✗ UI failed to start: {err}");
        }
        return;
    }

    // Prevent a second collector from writing the same database
    let _singleton = match common::SingletonGuard::acquire(&common::paths::database_path()) {
        Ok(guard) => guard,
        Err(msg) => {
            common::clog!("✗ {msg}");
            return;
        }
    };

    if options.headless_mode {
        match init_collector_and_connectors(&options) {
            Ok((collector, connectors)) => run_collector_loop(collector, connectors),
            Err(e) => common::clog!("✗ {e}"),
        }
        return;
    }

    // Doesn't run in headless mode
    let (tx, rx) = mpsc::channel::<Result<(), String>>();

    // Windows/macOS: system tray + winit event loop
    #[cfg(not(target_os = "linux"))]
    let event_loop = {
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

            let mut builder = EventLoop::builder();
            builder.with_activation_policy(ActivationPolicy::Accessory);
            builder.build()
        }
        #[cfg(not(target_os = "macos"))]
        {
            EventLoop::new()
        }
    };

    let options_clone = options.clone();
    thread::spawn(move || {
        let (collector, connectors) = match init_collector_and_connectors(&options_clone) {
            Ok(res) => res,
            Err(e) => {
                common::clog!("✗ {e}");
                let _ = tx.send(Err(e));
                return;
            }
        };
        let _ = tx.send(Ok(()));
        run_collector_loop(collector, connectors);
    });

    // Wait for collector to finish initializing
    match rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => {
            common::clog!("✗ {msg}");
            return;
        }
        Err(e) => {
            common::clog!("✗ Collector thread ended before signaling readiness: {}", e);
            return;
        }
    }

    let ui_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    if !options.background_mode {
        spawn_ui(&ui_child).ok();
    }

    // Windows/macOS: system tray + winit event loop
    #[cfg(not(target_os = "linux"))]
    {
        let event_loop = match event_loop {
            Ok(loop_handle) => loop_handle,
            Err(e) => {
                common::clog!("✗ Failed to create event loop: {e}");
                return;
            }
        };

        let _tray_icon = setup_tray(&ui_child);

        let ui_child_watcher = Arc::clone(&ui_child);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_millis(250));
                let mut guard = match ui_child_watcher.lock() {
                    Ok(g) => g,
                    Err(e) => {
                        common::clog!("✗ Failed to lock UI child mutex: {}", e);
                        continue;
                    }
                };
                if let Some(child) = guard.as_mut() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let code = status.code().unwrap_or(0);
                            *guard = None;
                            if code == common::EXIT_CODE_SHUTDOWN_ALL {
                                std::process::exit(0);
                            }
                        }
                        _ => {}
                    }
                }
            }
        });

        struct TrayApp;
        impl ApplicationHandler for TrayApp {
            fn resumed(&mut self, event_loop: &ActiveEventLoop) {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}
        }
        event_loop.run_app(&mut TrayApp).ok();
    }

    // Linux: try tray with GTK, fall back to simple monitoring
    #[cfg(target_os = "linux")]
    {
        if !run_linux_tray(&ui_child) {
            common::clog!("⚠ System tray unavailable, running without tray icon");
            loop {
                thread::sleep(Duration::from_millis(250));
                let mut guard = match ui_child.lock() {
                    Ok(g) => g,
                    Err(e) => {
                        common::clog!("✗ Failed to lock UI child mutex: {}", e);
                        continue;
                    }
                };
                if let Some(child) = guard.as_mut() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let code = status.code().unwrap_or(0);
                            *guard = None;
                            if code == common::EXIT_CODE_SHUTDOWN_ALL {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_and_slow_samples_are_kept() {
        assert!(!spans_suspension(DEFAULT_SAMPLING_INTERVAL, Duration::from_millis(200)));
        assert!(!spans_suspension(Duration::from_secs(12), Duration::from_secs(6)));
    }

    #[test]
    fn sample_after_suspension_is_skipped() {
        assert!(spans_suspension(
            Duration::from_secs(8 * 3600),
            Duration::from_millis(200)
        ));
    }

    #[test]
    fn sample_interrupted_by_suspension_is_skipped() {
        assert!(spans_suspension(
            DEFAULT_SAMPLING_INTERVAL,
            Duration::from_secs(8 * 3600)
        ));
    }
}
