use std::{collections::HashMap, time::SystemTime};

use chrono::{DateTime, Local};
use common::{
    AllTimeData, CPUData, CloseBehavior, ComputedSensorData, Database, DatabaseEntry, DatabaseError, GPUData,
    HardwareInfo, ProcessData, TotalData, UiSettings, generic_name_for_table,
};
use iced::{
    Alignment, ContentFit, Element, Length, Subscription, Task, event,
    time::{Duration, every},
    widget::{Button, Column, Container, Row, Scrollable, Text, button, checkbox, image, stack, svg},
    window,
};

use crate::{
    components::{
        footer::Footer,
        header::Header,
        helpers::{format_gpu_display_names, modal},
        sensor_state::SensorState,
    },
    message::Message,
    pages::{Page, dashboard::DashboardPage, info::InfoPage, settings::SettingsPage},
    styles::{
        button::ButtonStyle,
        container::ContainerStyle,
        style_constants::{
            FONT_BOLD, FONT_SIZE_BODY, FONT_SIZE_HEADER, FONT_SIZE_SUBTITLE, PADDING_XLARGE, SPACING_LARGE,
            SPACING_MEDIUM,
        },
        text::TextStyle,
    },
    themes::AppTheme,
    translations::{
        app_name, carbon_info_measured, close_dialog_description, close_dialog_title, close_everything,
        close_remember_choice, close_ui_only, database_migrating_description, database_migrating_title,
        format_emissions, format_energy, format_number, info_modal_all_time_power, info_modal_all_time_top_consumer,
        info_modal_current_power, info_modal_current_top_consumer, info_modal_description, info_modal_title,
        info_modal_top_process, modal_close, na, theme_name,
    },
    types::{
        AppLanguage, CarbonIntensity, CountryKey, DashboardTimeRange, ElectricityCost, ProcessLimit, PsuClass,
        PsuEfficiency, SensorRecord, TimeRange,
    },
    update_check::{self, UpdateInfo},
};

const FPS: u64 = 1;

fn non_empty_string(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Main application state managing pages, sensors, and database.
pub struct App {
    current_page: Page,
    sensors: HashMap<String, SensorState>,
    hardware_info: HardwareInfo,
    dashboard_page: DashboardPage,
    info_page: InfoPage,
    settings_page: SettingsPage,
    settings_open: bool,
    info_modal_open: Option<String>,
    language: AppLanguage,
    carbon_intensity: CarbonIntensity,
    custom_carbon_input: String,
    electricity_cost: ElectricityCost,
    custom_kwh_cost_input: String,
    psu_efficiency: PsuEfficiency,
    custom_psu_efficiency_input: String,
    launch_on_startup: bool,
    check_for_updates: bool,
    update_available: Option<UpdateInfo>,
    show_setup: bool,
    header: Header,
    footer: Footer,
    theme: AppTheme,
    database: Database,
    all_time_data: AllTimeData,
    dashboard_time_range: DashboardTimeRange,
    dashboard_energy_wh: Option<f64>,
    dashboard_peak_power_w: Option<f64>,
    tick_count: u64,
    show_close_dialog: bool,
    close_behavior: CloseBehavior,
    remember_close_choice: bool,
    database_migration_pending: bool,
}

impl App {
    /// Initializes the app, opens the database, and loads settings.
    pub fn new() -> (Self, Task<Message>) {
        match Database::open_without_migrations() {
            Ok(database) => {
                if database.is_schema_current().unwrap_or(false) {
                    Self::ready(database)
                } else {
                    Self::waiting_for_migration(database)
                }
            }
            Err(e) => {
                let err_msg = format!("Failed to open database: {e}");
                common::clog!("✗ {err_msg}");
                panic!("{err_msg}");
            }
        }
    }

    fn ready(database: Database) -> (Self, Task<Message>) {
        let current_page = Page::Dashboard;

        let (
            language,
            carbon_intensity,
            theme,
            electricity_cost,
            show_setup,
            close_behavior,
            psu_efficiency,
            check_for_updates,
        ) = match database.load_ui_settings() {
            Ok(Some(s)) => {
                let lang = AppLanguage::from_code(&s.language);
                let ci = CarbonIntensity::from_stored(&s.carbon_intensity);
                let theme = AppTheme::from_name(&s.theme);
                let ec = ElectricityCost::from_stored(&s.kwh_cost, Some(&s.currency));
                let psu = PsuEfficiency::from_stored(s.psu_efficiency);
                (lang, ci, theme, ec, false, s.close_behavior, psu, s.check_for_updates)
            }
            _ => (
                AppLanguage::from_os(),
                CarbonIntensity::from_os(),
                AppTheme::default(),
                ElectricityCost::from_os(),
                true,
                CloseBehavior::default(),
                PsuEfficiency::default(),
                false,
            ),
        };
        let custom_carbon_input = if carbon_intensity.is_custom() {
            format!("{:.0}", carbon_intensity.g_per_kwh)
        } else {
            String::new()
        };
        let custom_kwh_cost_input = if electricity_cost.is_custom() {
            format!("{:.4}", electricity_cost.price_per_kwh)
        } else {
            String::new()
        };
        let custom_psu_efficiency_input = if psu_efficiency.is_custom() {
            format!("{}", psu_efficiency.eta)
        } else {
            String::new()
        };

        let hardware_info = database.get_hardware_info().unwrap_or_default();
        let gpu_display_names = format_gpu_display_names(
            &hardware_info
                .gpus
                .iter()
                .filter_map(|name| non_empty_string(name))
                .collect::<Vec<_>>(),
        );
        let sensors = database
            .get_tables()
            .into_iter()
            .map(|table_name| {
                let display_name = generic_name_for_table(table_name.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or(table_name.clone());
                let hardware_model = if table_name == CPUData::table_name_static() {
                    non_empty_string(&hardware_info.cpu.name)
                } else if table_name == GPUData::table_name_static() {
                    non_empty_string(&gpu_display_names.join("\n"))
                } else {
                    None
                };
                (
                    table_name.clone(),
                    SensorState::new(table_name, display_name, hardware_model, theme, language),
                )
            })
            .collect();
        let dashboard_page = DashboardPage;
        let mut app = Self {
            current_page,
            sensors,
            dashboard_page,
            header: Header::new(Page::all(), current_page),
            footer: Footer,
            info_page: InfoPage::new(),
            settings_page: SettingsPage::new(),
            settings_open: false,
            info_modal_open: None,
            language,
            carbon_intensity,
            custom_carbon_input,
            electricity_cost,
            custom_kwh_cost_input,
            psu_efficiency,
            custom_psu_efficiency_input,
            launch_on_startup: common::autostart::is_enabled(),
            check_for_updates,
            update_available: None,
            show_setup,
            theme,
            database,
            hardware_info,
            all_time_data: AllTimeData::default(),
            dashboard_time_range: DashboardTimeRange::default(),
            dashboard_energy_wh: None,
            dashboard_peak_power_w: None,
            tick_count: 0,
            show_close_dialog: false,
            close_behavior,
            remember_close_choice: false,
            database_migration_pending: false,
        };
        app.refresh_all_time_data();
        app.refresh_dashboard_energy();
        app.refresh_dashboard_peak_power();
        let mut task = Task::done(Message::FetchAllChartsData(TimeRange::default()));
        if check_for_updates {
            task = task.chain(update_check::start_check());
        }

        (app, task)
    }

    fn waiting_for_migration(database: Database) -> (Self, Task<Message>) {
        let current_page = Page::Dashboard;
        let language = AppLanguage::from_os();
        let theme = AppTheme::default();

        (
            Self {
                current_page,
                sensors: HashMap::new(),
                dashboard_page: DashboardPage,
                header: Header::new(Page::all(), current_page),
                footer: Footer,
                info_page: InfoPage::new(),
                settings_page: SettingsPage::new(),
                settings_open: false,
                info_modal_open: None,
                language,
                carbon_intensity: CarbonIntensity::from_os(),
                custom_carbon_input: String::new(),
                electricity_cost: ElectricityCost::from_os(),
                custom_kwh_cost_input: String::new(),
                psu_efficiency: PsuEfficiency::default(),
                custom_psu_efficiency_input: String::new(),
                launch_on_startup: common::autostart::is_enabled(),
                check_for_updates: false,
                update_available: None,
                show_setup: false,
                theme,
                database,
                hardware_info: HardwareInfo::default(),
                all_time_data: AllTimeData::default(),
                dashboard_time_range: DashboardTimeRange::default(),
                dashboard_energy_wh: None,
                dashboard_peak_power_w: None,
                tick_count: 0,
                show_close_dialog: false,
                close_behavior: CloseBehavior::default(),
                remember_close_choice: false,
                database_migration_pending: true,
            },
            Task::none(),
        )
    }

    /// Handles incoming messages and returns follow-up tasks.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                if self.database_migration_pending {
                    return self.retry_database_migration();
                }

                let data = self.load_latest_data(1);
                for record in &data {
                    if let Some(sensor) = self.sensors.get_mut(record.data.table_name()) {
                        sensor.push_data(record);
                    }
                }
                self.refresh_all_time_data();
                self.refresh_dashboard_energy();
                self.tick_count += 1;
                // The peak query scans the selected range, so it runs less often than the energy total.
                if self.tick_count % 10 == 0 {
                    self.refresh_dashboard_peak_power();
                }
                // Need to wait for 2 ticks before refreshing processes for the first time because it needs 2 ticks to compute the delta
                if self.tick_count == 2 || self.tick_count % 10 == 0 {
                    self.refresh_process_data();
                }
                Task::none()
            }
            Message::NavigateTo(page) => {
                self.current_page = page;
                self.header.change_page(page);
                Task::none()
            }
            Message::ChangeTheme(theme) => {
                self.theme = theme;
                for sensor in self.sensors.values_mut() {
                    sensor.update_theme(theme);
                }
                self.persist_ui_settings();
                Task::none()
            }
            Message::ChangeLanguage(language) => {
                self.language = language;
                for sensor in self.sensors.values_mut() {
                    sensor.update_language(language);
                }
                self.persist_ui_settings();
                Task::none()
            }
            Message::ChangeCarbonIntensity(ci) => {
                if ci.is_custom() {
                    if !self.carbon_intensity.is_custom() {
                        self.custom_carbon_input = String::new();
                    }
                    let g = self
                        .custom_carbon_input
                        .parse::<f64>()
                        .ok()
                        .filter(|&v| v > 0.0)
                        .unwrap_or(0.0);
                    self.carbon_intensity = CarbonIntensity {
                        country: CountryKey::Custom,
                        g_per_kwh: g,
                    };
                } else {
                    self.carbon_intensity = ci;
                    self.persist_ui_settings();
                }
                Task::none()
            }
            Message::CustomCarbonInput(text) => {
                self.custom_carbon_input = text.clone();
                if let Some(val) = text.parse::<f64>().ok().filter(|&v| v > 0.0) {
                    self.carbon_intensity = CarbonIntensity {
                        country: CountryKey::Custom,
                        g_per_kwh: val,
                    };
                    self.persist_ui_settings();
                } else {
                    self.carbon_intensity = CarbonIntensity {
                        country: CountryKey::Custom,
                        g_per_kwh: 0.0,
                    };
                }
                Task::none()
            }
            Message::OpenSettings => {
                self.settings_open = true;
                Task::none()
            }
            Message::CloseSettings => {
                self.settings_open = false;
                Task::none()
            }
            Message::OpenInfoModal(target) => {
                self.info_modal_open = Some(target);
                Task::none()
            }
            Message::CloseInfoModal => {
                self.info_modal_open = None;
                Task::none()
            }
            Message::ChangeElectricityCost(ec) => {
                if ec.is_custom() {
                    if !self.electricity_cost.is_custom() {
                        self.custom_kwh_cost_input = String::new();
                    }
                    let v = self
                        .custom_kwh_cost_input
                        .parse::<f64>()
                        .ok()
                        .filter(|&v| v >= 0.0)
                        .unwrap_or(0.0);
                    self.electricity_cost = ElectricityCost {
                        country: CountryKey::Custom,
                        price_per_kwh: v,
                        currency_symbol: self.electricity_cost.currency_symbol,
                        currency_code: self.electricity_cost.currency_code,
                    };
                } else {
                    self.electricity_cost = ec;
                    self.persist_ui_settings();
                }
                Task::none()
            }
            Message::CustomKwhCostInput(text) => {
                self.custom_kwh_cost_input = text.clone();
                let sym = self.electricity_cost.currency_symbol;
                let code = self.electricity_cost.currency_code;
                if let Some(val) = text.parse::<f64>().ok().filter(|&v| v >= 0.0) {
                    self.electricity_cost = ElectricityCost {
                        country: CountryKey::Custom,
                        price_per_kwh: val,
                        currency_symbol: sym,
                        currency_code: code,
                    };
                    self.persist_ui_settings();
                } else {
                    self.electricity_cost = ElectricityCost {
                        country: CountryKey::Custom,
                        price_per_kwh: 0.0,
                        currency_symbol: sym,
                        currency_code: code,
                    };
                }
                Task::none()
            }
            Message::ChangeCustomCurrency(curr) => {
                self.electricity_cost = ElectricityCost {
                    country: CountryKey::Custom,
                    price_per_kwh: self.electricity_cost.price_per_kwh,
                    currency_symbol: curr.symbol,
                    currency_code: curr.code,
                };
                self.persist_ui_settings();
                Task::none()
            }
            Message::ChangePsuEfficiency(psu) => {
                if psu.is_custom() {
                    if !self.psu_efficiency.is_custom() {
                        self.custom_psu_efficiency_input = String::new();
                    }
                    let eta = self
                        .custom_psu_efficiency_input
                        .parse::<f64>()
                        .ok()
                        .filter(|&v| v > 0.0 && v <= 1.0)
                        .unwrap_or(1.0);
                    self.psu_efficiency = PsuEfficiency {
                        class: PsuClass::Custom,
                        eta,
                        wall_power_factor: 1.0 / eta,
                    };
                } else {
                    self.psu_efficiency = psu;
                    self.persist_ui_settings();
                }
                self.refresh_all_time_data();
                self.refresh_dashboard_energy();
                self.refresh_dashboard_peak_power();
                self.reload_all_charts();
                Task::none()
            }
            Message::CustomPsuEfficiencyInput(text) => {
                self.custom_psu_efficiency_input = text.clone();
                let eta = text.parse::<f64>().ok().filter(|&v| v > 0.0 && v <= 1.0).unwrap_or(1.0);
                self.psu_efficiency = PsuEfficiency {
                    class: PsuClass::Custom,
                    eta,
                    wall_power_factor: 1.0 / eta,
                };
                if text.parse::<f64>().ok().filter(|&v| v > 0.0 && v <= 1.0).is_some() {
                    self.persist_ui_settings();
                }
                self.refresh_all_time_data();
                self.refresh_dashboard_energy();
                self.refresh_dashboard_peak_power();
                self.reload_all_charts();
                Task::none()
            }
            Message::ToggleLaunchOnStartup(enabled) => {
                match common::autostart::set_enabled(enabled) {
                    Ok(()) => {
                        self.launch_on_startup = enabled;
                        common::clog!("✓ Launch-on-startup {}", if enabled { "enabled" } else { "disabled" });
                    }
                    Err(e) => common::clog!("✗ Failed to update launch-on-startup setting: {e}"),
                }
                Task::none()
            }
            Message::ToggleCheckForUpdates(enabled) => {
                let previous = self.check_for_updates;
                self.check_for_updates = enabled;
                if !self.persist_ui_settings() {
                    self.check_for_updates = previous;
                    return Task::none();
                }
                if enabled {
                    update_check::start_check()
                } else {
                    self.update_available = None;
                    Task::none()
                }
            }
            Message::UpdateCheckFinished(update) => {
                self.update_available = if self.check_for_updates { update } else { None };
                Task::none()
            }
            Message::ChangeChartMetricType(table_name, metric_type) => {
                if let Some(sensor) = self.sensors.get_mut(&table_name) {
                    sensor.set_metric_type(metric_type);
                }
                Task::none()
            }
            Message::ChangeProcessLimit(limit) => {
                if let Some(sensor) = self.sensors.get_mut(ProcessData::table_name_static()) {
                    sensor.set_process_limit(limit);
                }
                self.refresh_process_data();
                Task::none()
            }
            Message::ChangeCustomProcessLimit(input) => {
                let should_refresh = self
                    .sensors
                    .get_mut(ProcessData::table_name_static())
                    .is_some_and(|sensor| sensor.set_custom_process_limit(input));
                if should_refresh {
                    self.refresh_process_data();
                }
                Task::none()
            }
            Message::ChangeChartTimeRange(table_name, time_range) => {
                if let Some(sensor) = self.sensors.get_mut(&table_name) {
                    return sensor.update_time_range(time_range);
                }
                Task::none()
            }
            Message::ChangeDashboardTimeRange(time_range) => {
                if self.dashboard_time_range != time_range {
                    self.dashboard_time_range = time_range;
                    self.refresh_dashboard_energy();
                    self.refresh_dashboard_peak_power();
                }
                Task::none()
            }
            Message::FetchChartData(table_name, time_range) => {
                let data = self.load_history(&table_name, time_range);
                if let Some(sensor) = self.sensors.get_mut(&table_name) {
                    sensor.load_history_batch(&data);
                }
                Task::none()
            }
            Message::FetchAllChartsData(time_range) => {
                let table_names = self.database.get_tables();
                for table_name in table_names {
                    let data = self.load_history(&table_name, time_range.clone());
                    if let Some(sensor) = self.sensors.get_mut(&table_name) {
                        sensor.load_history_batch(&data);
                    }
                }
                Task::none()
            }
            Message::UpdateChartData(data) => {
                for record in &data {
                    if let Some(sensor) = self.sensors.get_mut(record.data.table_name()) {
                        sensor.push_data(record);
                    }
                }
                Task::none()
            }
            Message::ReplaceChartData(table_name, data) => {
                if let Some(sensor) = self.sensors.get_mut(&table_name) {
                    sensor.load_history_batch(&data);
                }
                Task::none()
            }
            Message::ConfirmSetup => {
                self.show_setup = false;
                self.persist_ui_settings();
                Task::none()
            }
            Message::CloseRequested => match self.close_behavior {
                CloseBehavior::Ask => {
                    self.remember_close_choice = false;
                    self.show_close_dialog = true;
                    Task::none()
                }
                behavior => self.close(behavior),
            },
            Message::ChangeCloseBehavior(behavior) => {
                let previous = self.close_behavior;
                self.close_behavior = behavior;
                if !self.persist_ui_settings() {
                    self.close_behavior = previous;
                }
                Task::none()
            }
            Message::ToggleRememberCloseChoice(enabled) => {
                self.remember_close_choice = enabled;
                Task::none()
            }
            Message::DismissCloseDialog => {
                self.show_close_dialog = false;
                self.remember_close_choice = false;
                Task::none()
            }
            Message::CloseUIOnly => self.close(CloseBehavior::WindowOnly),
            Message::CloseAll => self.close(CloseBehavior::Everything),
            Message::OpenFolder(path) => {
                std::thread::spawn(move || {
                    let _ = open::that(path);
                });
                Task::none()
            }
            Message::OpenUrl(url) => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    open::that(&url).ok();
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn load_latest_data(&mut self, n: i64) -> Vec<SensorRecord> {
        let records = self
            .database
            .select_last_n_records(n)
            .unwrap_or_default()
            .into_iter()
            .map(|(ts, duration_ms, data)| SensorRecord {
                timestamp: ts.into(),
                duration_ms,
                data,
            })
            .collect();
        self.with_psu_correction(records)
    }

    fn load_history(&mut self, table_name: &str, time_range: TimeRange) -> Vec<SensorRecord> {
        if table_name == ProcessData::table_name_static() {
            return self.load_process_data(time_range);
        }
        let result = match time_range {
            TimeRange::LastMinute => self.database.select_data_in_time_range(
                table_name,
                time_range.start_time().into(),
                time_range.end_time().into(),
            ),
            _ => {
                let window = time_range.granularity_seconds();
                self.database
                    .select_last_n_seconds_average(time_range.seconds(), table_name, window)
            }
        };
        self.with_psu_correction(from_db_with_duration(result))
    }

    fn load_process_data(&mut self, time_range: TimeRange) -> Vec<SensorRecord> {
        let process_limit = self
            .sensors
            .get(ProcessData::table_name_static())
            .map(SensorState::process_limit)
            .unwrap_or_else(|| ProcessLimit::default().resolve(None));
        let records = from_db(
            self.database
                .select_top_processes_average(time_range.seconds(), process_limit),
        )
        .into_iter()
        .map(|(timestamp, data)| SensorRecord {
            timestamp,
            duration_ms: 0,
            data,
        })
        .collect();
        self.with_psu_correction(records)
    }

    fn refresh_process_data(&mut self) {
        let table_name = ProcessData::table_name_static();
        let time_range = self
            .sensors
            .get(table_name)
            .map(|sensor| sensor.current_time_range().clone())
            .unwrap_or_default();
        let process_data = self.load_process_data(time_range);
        if let Some(sensor) = self.sensors.get_mut(table_name) {
            sensor.load_history_batch(&process_data);
        }
    }

    fn reload_all_charts(&mut self) {
        let queries: Vec<(String, TimeRange)> = self
            .sensors
            .iter()
            .map(|(name, sensor)| (name.clone(), sensor.current_time_range().clone()))
            .collect();
        for (table_name, time_range) in queries {
            let data = self.load_history(&table_name, time_range);
            if let Some(sensor) = self.sensors.get_mut(&table_name) {
                sensor.load_history_batch(&data);
            }
        }
    }

    /// Builds the root UI element tree.
    pub fn view(&self) -> Element<'_, Message, AppTheme> {
        if self.database_migration_pending {
            return self.migration_waiting_view();
        }

        let page_content = match self.current_page {
            Page::Dashboard => self.dashboard_page.view(
                &self.sensors,
                &self.dashboard_time_range,
                self.dashboard_energy_wh,
                self.dashboard_peak_power_w,
                self.language,
                self.carbon_intensity,
                self.electricity_cost,
            ),
            Page::Info => self.info_page.view(&self.hardware_info, self.theme, self.language),
        };

        let content: Element<'_, Message, AppTheme> = Column::new()
            .push(self.header.view(self.language))
            .push(page_content)
            .push(self.footer.view(self.language, self.update_available.as_ref()))
            .into();

        if self.show_close_dialog {
            modal(content, self.close_dialog_view(), Message::DismissCloseDialog)
        } else if self.settings_open {
            modal(
                content,
                self.settings_page.view(
                    self.theme,
                    self.language,
                    self.carbon_intensity,
                    &self.custom_carbon_input,
                    self.electricity_cost,
                    &self.custom_kwh_cost_input,
                    self.psu_efficiency,
                    &self.custom_psu_efficiency_input,
                    self.launch_on_startup,
                    self.close_behavior,
                    self.check_for_updates,
                ),
                Message::CloseSettings,
            )
        } else if self.show_setup {
            modal(
                content,
                self.settings_page.setup_view(
                    self.language,
                    self.carbon_intensity,
                    &self.custom_carbon_input,
                    self.electricity_cost,
                    &self.custom_kwh_cost_input,
                    self.psu_efficiency,
                    &self.custom_psu_efficiency_input,
                    self.launch_on_startup,
                ),
                Message::ConfirmSetup,
            )
        } else if let Some(ref target) = self.info_modal_open {
            modal(content, self.info_modal_view(target), Message::CloseInfoModal)
        } else {
            stack![content].into()
        }
    }

    fn migration_waiting_view(&self) -> Element<'_, Message, AppTheme> {
        let card = Column::new()
            .spacing(SPACING_MEDIUM)
            .align_x(Alignment::Center)
            .push(
                Text::new(database_migrating_title(self.language))
                    .size(FONT_SIZE_HEADER)
                    .font(FONT_BOLD)
                    .class(TextStyle::Primary),
            )
            .push(
                Text::new(database_migrating_description(self.language))
                    .size(FONT_SIZE_BODY)
                    .class(TextStyle::Muted),
            );

        Container::new(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .padding(PADDING_XLARGE)
            .class(ContainerStyle::Card)
            .into()
    }

    fn info_modal_view(&self, target: &str) -> Element<'_, Message, AppTheme> {
        let language = self.language;

        let title = Text::new(info_modal_title(language, target))
            .size(FONT_SIZE_HEADER)
            .font(FONT_BOLD)
            .width(Length::Fill);

        let close_button: Button<'_, Message, AppTheme> = button(Text::new(modal_close(language)).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press(Message::CloseInfoModal);

        let top_row = Row::new()
            .spacing(SPACING_LARGE)
            .align_y(Alignment::Center)
            .push(title)
            .push(close_button);

        let description = Text::new(info_modal_description(language, target)).size(FONT_SIZE_BODY);

        let mut content = Column::new()
            .spacing(SPACING_LARGE)
            .align_x(Alignment::Start)
            .push(top_row)
            .push(description);

        if let Some(sensor) = self.sensors.get(target) {
            let power = sensor
                .get_latest_reading()
                .and_then(|d| d.total_energy())
                .map(|energy| energy.as_watts_for_seconds(1.0));

            let power_text = power
                .map(|p| format!("{} W", format_number(p, 1, language)))
                .unwrap_or_else(|| na(language).to_string());

            let power_row = Row::new()
                .spacing(SPACING_MEDIUM)
                .align_y(Alignment::Center)
                .push(
                    Text::new(info_modal_current_power(language))
                        .size(FONT_SIZE_BODY)
                        .class(TextStyle::Muted),
                )
                .push(
                    Text::new(power_text)
                        .size(FONT_SIZE_SUBTITLE)
                        .font(FONT_BOLD)
                        .class(TextStyle::Primary),
                );

            if target != ProcessData::table_name_static() {
                content = content.push(power_row);
            }
        }

        if let Some(&energy) = self.all_time_data.components.get(target) {
            let (val, unit) = crate::translations::format_energy(energy.as_watt_hours(), language);
            let energy_text = format!("{} {}", val, unit);
            let all_time_row = Row::new()
                .spacing(SPACING_MEDIUM)
                .align_y(Alignment::Center)
                .push(
                    Text::new(info_modal_all_time_power(language))
                        .size(FONT_SIZE_BODY)
                        .class(TextStyle::Muted),
                )
                .push(
                    Text::new(energy_text)
                        .size(FONT_SIZE_SUBTITLE)
                        .font(FONT_BOLD)
                        .class(TextStyle::Secondary),
                );
            content = content.push(all_time_row);
        }

        if target == TotalData::table_name_static() {
            if let Some((name, power)) = self.find_current_top_consumer() {
                let consumer_row = Row::new()
                    .spacing(SPACING_MEDIUM)
                    .align_y(Alignment::Center)
                    .push(
                        Text::new(info_modal_current_top_consumer(language))
                            .size(FONT_SIZE_BODY)
                            .class(TextStyle::Muted),
                    )
                    .push(
                        Text::new(format!("{} ({} W)", name, format_number(power, 1, language)))
                            .size(FONT_SIZE_SUBTITLE)
                            .font(FONT_BOLD)
                            .class(TextStyle::Primary),
                    );
                content = content.push(consumer_row);
            }

            if let Some((name, energy)) = self.find_all_time_top_consumer() {
                let consumer_row = Row::new()
                    .spacing(SPACING_MEDIUM)
                    .align_y(Alignment::Center)
                    .push(
                        Text::new(info_modal_all_time_top_consumer(language))
                            .size(FONT_SIZE_BODY)
                            .class(TextStyle::Muted),
                    )
                    .push(
                        Text::new({
                            let (val, unit) = format_energy(energy, language);
                            format!("{} ({} {})", name, val, unit)
                        })
                        .size(FONT_SIZE_SUBTITLE)
                        .font(FONT_BOLD)
                        .class(TextStyle::Secondary),
                    );
                content = content.push(consumer_row);
            }
        }

        if target == ProcessData::table_name_static() {
            if let Some(proc_sensor) = self.sensors.get(ProcessData::table_name_static()) {
                if let Some(top_proc) = proc_sensor.get_top_process() {
                    let mut proc_row = Row::new().spacing(SPACING_MEDIUM).align_y(Alignment::Center).push(
                        Text::new(info_modal_top_process(language))
                            .size(FONT_SIZE_BODY)
                            .class(TextStyle::Muted),
                    );

                    if let Some(icon_handle) = proc_sensor.get_process_icon(top_proc) {
                        let icon: Element<'_, Message, AppTheme> = match icon_handle {
                            picon::IconHandle::Image(handle) => image(handle)
                                .width(Length::Fixed(16.0))
                                .height(Length::Fixed(16.0))
                                .content_fit(ContentFit::Contain)
                                .into(),
                            picon::IconHandle::Svg(handle) => svg(handle)
                                .width(Length::Fixed(16.0))
                                .height(Length::Fixed(16.0))
                                .content_fit(ContentFit::Contain)
                                .into(),
                        };
                        proc_row = proc_row.push(icon);
                    }

                    let range = proc_sensor.current_time_range();
                    let value = if range.is_energy_mode() {
                        top_proc.process_energy.as_watt_hours()
                    } else {
                        top_proc.process_energy.as_watts_for_seconds(range.seconds() as f64)
                    };

                    proc_row = proc_row.push(
                        Text::new(format!(
                            "{} ({} {})",
                            top_proc.measured.app_name,
                            format_number(value, 1, language),
                            range.power_unit()
                        ))
                        .size(FONT_SIZE_SUBTITLE)
                        .font(FONT_BOLD)
                        .class(TextStyle::Primary),
                    );

                    content = content.push(proc_row);
                }
            }
        }

        if target == "carbon_emissions" {
            let total_energy_wh = self
                .all_time_data
                .components
                .get(TotalData::table_name_static())
                .copied()
                .map(|energy| energy.as_watt_hours())
                .unwrap_or(0.0);
            let measured_g = (total_energy_wh / 1000.0) * self.carbon_intensity.g_per_kwh;

            let make_co2_row = |label: &'static str, value: String, style: TextStyle| {
                Row::new()
                    .spacing(SPACING_MEDIUM)
                    .align_y(Alignment::Center)
                    .push(Text::new(label).size(FONT_SIZE_BODY).class(TextStyle::Muted))
                    .push(Text::new(value).size(FONT_SIZE_SUBTITLE).font(FONT_BOLD).class(style))
            };

            let measured_row = make_co2_row(
                carbon_info_measured(language),
                {
                    let (val, unit) = format_emissions(measured_g, language);
                    format!("{} {}", val, unit)
                },
                TextStyle::Tertiary,
            );

            content = content.push(measured_row);
        }

        Container::new(Scrollable::new(content).width(Length::Fill).height(Length::Shrink))
            .width(Length::Fixed(560.0))
            .max_height(500.0)
            .padding(PADDING_XLARGE)
            .class(ContainerStyle::ModalCard)
            .into()
    }

    fn find_current_top_consumer(&self) -> Option<(String, f64)> {
        self.sensors
            .iter()
            .filter(|(name, _)| *name != TotalData::table_name_static() && *name != ProcessData::table_name_static())
            .filter_map(|(_, sensor)| {
                let power = sensor
                    .get_latest_reading()
                    .and_then(|d| d.total_energy())?
                    .as_watts_for_seconds(1.0);
                Some((sensor.name().to_string(), power))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    }

    fn find_all_time_top_consumer(&self) -> Option<(String, f64)> {
        self.all_time_data
            .components
            .iter()
            .filter(|(name, _)| *name != TotalData::table_name_static() && *name != ProcessData::table_name_static())
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(name, energy)| (info_modal_title(self.language, name), energy.as_watt_hours()))
    }

    /// Produces a 1 Hz tick and listens for window-close requests.
    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            every(Duration::from_millis(1000 / FPS)).map(|_| Message::Tick),
            event::listen_with(|evt, _status, _id| {
                if let iced::Event::Window(window::Event::CloseRequested) = evt {
                    Some(Message::CloseRequested)
                } else {
                    None
                }
            }),
        ])
    }

    /// Returns the localized window title.
    pub fn title(&self) -> String {
        app_name(self.language).to_string()
    }

    /// Returns the active theme.
    pub fn theme(&self) -> AppTheme {
        self.theme
    }

    fn refresh_all_time_data(&mut self) {
        if let Ok(all_time_data) = self.database.get_all_time_data() {
            let factor = self.psu_factor();
            if (factor - 1.0).abs() < 1e-9 {
                self.all_time_data = all_time_data;
            } else {
                self.all_time_data = AllTimeData {
                    components: all_time_data
                        .components
                        .into_iter()
                        .map(|(k, v)| (k, v * factor))
                        .collect(),
                };
            }
        }
    }

    fn refresh_dashboard_energy(&mut self) {
        let energy = match self.dashboard_time_range.time_range() {
            Some(time_range) => {
                let end_time = SystemTime::now();
                let start_time = end_time - std::time::Duration::from_secs(time_range.seconds() as u64);
                self.database.total_energy_in_time_range(start_time, end_time)
            }
            None => self.database.all_time_total_energy(),
        };
        match energy {
            Ok(energy) => {
                self.dashboard_energy_wh = Some(energy.as_watt_hours() * self.psu_factor());
            }
            Err(error) => {
                self.dashboard_energy_wh = None;
                common::clog!("✗ Failed to load dashboard energy from database: {error}");
            }
        }
    }

    fn refresh_dashboard_peak_power(&mut self) {
        let end_time = SystemTime::now();
        let start_time = self
            .dashboard_time_range
            .time_range()
            .map(|time_range| end_time - std::time::Duration::from_secs(time_range.seconds() as u64));
        match self.database.peak_power_in_time_range(start_time, end_time) {
            Ok(peak) => self.dashboard_peak_power_w = peak.map(|watts| watts * self.psu_factor()),
            Err(error) => {
                self.dashboard_peak_power_w = None;
                common::clog!("✗ Failed to load dashboard peak power from database: {error}");
            }
        }
    }

    fn retry_database_migration(&mut self) -> Task<Message> {
        if let Ok(database) = Database::open_without_migrations() {
            if database.is_schema_current().unwrap_or(false) {
                let (ready, task) = Self::ready(database);
                *self = ready;
                return task;
            } else {
                self.database = database;
            }
        }
        Task::none()
    }

    fn close(&mut self, behavior: CloseBehavior) -> Task<Message> {
        if self.remember_close_choice {
            let previous = self.close_behavior;
            self.close_behavior = behavior;
            if !self.persist_ui_settings() {
                self.close_behavior = previous;
                return Task::none();
            }
        }
        match behavior {
            CloseBehavior::WindowOnly => iced::exit(),
            CloseBehavior::Everything => std::process::exit(common::EXIT_CODE_SHUTDOWN_ALL),
            CloseBehavior::Ask => Task::none(),
        }
    }

    fn psu_factor(&self) -> f64 {
        self.psu_efficiency.wall_power_factor()
    }

    fn with_psu_correction(&self, mut records: Vec<SensorRecord>) -> Vec<SensorRecord> {
        let factor = self.psu_factor();
        if (factor - 1.0).abs() > 1e-9 {
            for record in &mut records {
                record.data.scale_energy(factor);
            }
        }
        records
    }

    fn persist_ui_settings(&mut self) -> bool {
        let carbon_str = if self.carbon_intensity.is_custom() {
            format!("{}", self.carbon_intensity.g_per_kwh)
        } else {
            self.carbon_intensity.country.code().to_string()
        };
        let kwh_str = if self.electricity_cost.is_custom() {
            format!("{}", self.electricity_cost.price_per_kwh)
        } else {
            self.electricity_cost.country.code().to_string()
        };
        let settings = UiSettings {
            language: self.language.code().to_string(),
            carbon_intensity: carbon_str,
            kwh_cost: kwh_str,
            theme: theme_name(AppLanguage::English, self.theme).to_string(),
            currency: self.electricity_cost.currency_code.to_string(),
            close_behavior: self.close_behavior,
            psu_efficiency: self.psu_efficiency.to_stored(),
            check_for_updates: self.check_for_updates,
        };
        match self.database.save_ui_settings(&settings) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("Failed to save UI settings: {error}");
                false
            }
        }
    }

    fn close_dialog_view(&self) -> Element<'_, Message, AppTheme> {
        let language = self.language;

        let title = Text::new(close_dialog_title(language))
            .size(FONT_SIZE_HEADER)
            .font(FONT_BOLD)
            .width(Length::Fill);

        let description = Text::new(close_dialog_description(language)).size(FONT_SIZE_BODY);

        let ui_only_btn = button(Text::new(close_ui_only(language)).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press(Message::CloseUIOnly);

        let close_all_btn = button(Text::new(close_everything(language)).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press(Message::CloseAll);

        let buttons = Row::new()
            .spacing(SPACING_MEDIUM)
            .push(ui_only_btn)
            .push(close_all_btn)
            .wrap()
            .vertical_spacing(SPACING_MEDIUM);

        let mut content = Column::new()
            .spacing(SPACING_LARGE)
            .align_x(Alignment::Start)
            .push(title)
            .push(description);

        content = content.push(
            checkbox(self.remember_close_choice)
                .label(close_remember_choice(language))
                .text_size(FONT_SIZE_BODY)
                .on_toggle(Message::ToggleRememberCloseChoice)
                .size(18),
        );

        let content = content.align_x(Alignment::Center).push(buttons);

        Container::new(content)
            .width(Length::Fixed(520.0))
            .padding(PADDING_XLARGE)
            .class(ContainerStyle::ModalCard)
            .into()
    }
}

fn from_db(
    data: Result<Vec<(SystemTime, ComputedSensorData)>, DatabaseError>,
) -> Vec<(DateTime<Local>, ComputedSensorData)> {
    data.unwrap_or_default()
        .into_iter()
        .map(|(ts, data)| (ts.into(), data))
        .collect()
}

fn from_db_with_duration(data: Result<Vec<(SystemTime, i64, ComputedSensorData)>, DatabaseError>) -> Vec<SensorRecord> {
    data.unwrap_or_default()
        .into_iter()
        .map(|(ts, duration_ms, data)| SensorRecord {
            timestamp: ts.into(),
            duration_ms,
            data,
        })
        .collect()
}
