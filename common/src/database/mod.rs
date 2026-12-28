pub mod entries;
mod migration;
pub mod purge;

use core::time;
use std::{
    collections::HashMap,
    time::{Duration, SystemTime},
};

pub use entries::DatabaseEntry;
pub use purge::averaging_and_purging_data;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{
    AllTimeData, MetricSample,
    types::{
        CPUData, ComputedSensorData, DiskData, EnergyUj, GPUData, HardwareInfo, NetworkData, ProcessData, RamData,
        TotalData,
    },
};

pub const DATABASE_TARGET_VERSION: i32 = 3;
pub const LIVE_SAMPLING_PERIOD_SECONDS: i64 = 1;
pub const HOURLY_SAMPLING_PERIOD_SECONDS: i64 = 3600;
pub const HOUR_MS: i64 = 3_600_000;
/// Upper bound for the `-wal` file after a checkpoint. Without it, SQLite keeps the WAL at its
/// high-water mark forever, so a single big transaction (e.g. the daily purge) leaves a huge
/// file behind (#170).
pub const WAL_SIZE_LIMIT_BYTES: i64 = 4 * 1024 * 1024;

pub fn is_live_duration(duration_ms: i64) -> bool {
    duration_ms < HOUR_MS
}

macro_rules! dispatch_entry {
    // Static method dispatch based on table name
    ($table_name:expr, $method:ident ( $($arg:expr),* )) => {{
        if $table_name == CPUData::table_name_static() { Some(CPUData::$method($($arg),*)) }
        else if $table_name == GPUData::table_name_static() { Some(GPUData::$method($($arg),*)) }
        else if $table_name == RamData::table_name_static() { Some(RamData::$method($($arg),*)) }
        else if $table_name == DiskData::table_name_static() { Some(DiskData::$method($($arg),*)) }
        else if $table_name == NetworkData::table_name_static() { Some(NetworkData::$method($($arg),*)) }
        else if $table_name == TotalData::table_name_static() { Some(TotalData::$method($($arg),*)) }
        else if $table_name == ProcessData::table_name_static() { Some(ProcessData::$method($($arg),*)) }
        else { None }
    }};

    // Instance method dispatch based on table name and generic type
    ($table_name:expr, $instance:expr, $method:ident, $generic_p:ty, ( $($arg:expr),* )) => {{
        if $table_name == CPUData::table_name_static() { Some($instance.$method::<CPUData, $generic_p>($($arg),*)) }
        else if $table_name == GPUData::table_name_static() { Some($instance.$method::<GPUData, $generic_p>($($arg),*)) }
        else if $table_name == RamData::table_name_static() { Some($instance.$method::<RamData, $generic_p>($($arg),*)) }
        else if $table_name == DiskData::table_name_static() { Some($instance.$method::<DiskData, $generic_p>($($arg),*)) }
        else if $table_name == NetworkData::table_name_static() { Some($instance.$method::<NetworkData, $generic_p>($($arg),*)) }
        else if $table_name == TotalData::table_name_static() || $table_name == AllTimeData::table_name_static() {
            Some($instance.$method::<TotalData, $generic_p>($($arg),*))
        }
        else if $table_name == ProcessData::table_name_static() { Some($instance.$method::<ProcessData, $generic_p>($($arg),*)) }
        else { None }
    }};
}

/// Returns `true` if the table name is in the known list of sensor tables.
pub fn is_valid_table_name(name: &str) -> bool {
    dispatch_entry!(name, table_name_static()).is_some()
}

/// Returns the display name for a given table name (e.g. "cpu_data" -> "CPU").
pub fn generic_name_for_table(table_name: &str) -> Option<&'static str> {
    dispatch_entry!(table_name, generic_name())
}

/// SQLite database handle with tracked table list.
pub struct Database {
    pub(crate) conn: Connection,
    tables: Option<Vec<String>>,
}

/// All persisted UI preference fields.
#[derive(Debug, Clone)]
pub struct UiSettings {
    pub language: String,
    pub carbon_intensity: String,
    pub kwh_cost: String,
    pub theme: String,
    pub currency: String,
    pub close_behavior: CloseBehavior,
    pub psu_efficiency: f64,
    pub check_for_updates: bool,
}

/// The remembered action when the user closes the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CloseBehavior {
    #[default]
    Ask,
    WindowOnly,
    Everything,
}

impl CloseBehavior {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::WindowOnly => "window",
            Self::Everything => "everything",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "window" => Self::WindowOnly,
            "everything" => Self::Everything,
            _ => Self::Ask,
        }
    }
}

/// Error types for database operations.
#[derive(Debug)]
pub enum DatabaseError {
    TimeError(String),
    QueryError(String),
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DatabaseError::QueryError(msg) | DatabaseError::TimeError(msg) => {
                write!(f, "Database error: {}", msg)
            }
        }
    }
}

impl From<std::time::SystemTimeError> for DatabaseError {
    fn from(err: std::time::SystemTimeError) -> Self {
        DatabaseError::TimeError(err.to_string())
    }
}

impl From<rusqlite::Error> for DatabaseError {
    fn from(err: rusqlite::Error) -> Self {
        DatabaseError::QueryError(err.to_string())
    }
}

impl Database {
    /// Opens the database, applies collector-owned migrations, and reads metadata.
    pub fn new() -> Result<Self, DatabaseError> {
        let mut conn = Self::open_connection()?;
        let current_version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;

        if current_version == 0 {
            // Differentiate between a fresh DB and a version 0 DB:
            // v0 legacy databases have the old `timestamp` table.
            let is_legacy_v0: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='timestamp')",
                [],
                |row| row.get(0),
            )?;

            if is_legacy_v0 {
                // Legacy Version 0
                migration::run_migrations(&mut conn)?;
            } else {
                // Fresh database
                Self::create_base_tables(&conn)?;
                conn.pragma_update(None, "user_version", DATABASE_TARGET_VERSION)?;
            }
        } else if current_version < DATABASE_TARGET_VERSION {
            // Legacy versioned database
            migration::run_migrations(&mut conn)?;
        }

        Self::from_connection(conn)
    }

    fn create_base_tables(conn: &Connection) -> Result<(), DatabaseError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS devices (
                id   INTEGER PRIMARY KEY,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                UNIQUE(kind, name)
            );

            CREATE TABLE IF NOT EXISTS apps (
                id       INTEGER PRIMARY KEY,
                identity TEXT NOT NULL UNIQUE,
                name     TEXT NOT NULL,
                exe_path TEXT
            );

            CREATE TABLE IF NOT EXISTS hardware_info (
                id            INTEGER PRIMARY KEY,
                tables        TEXT,
                hardware_data TEXT
            );

            CREATE TABLE IF NOT EXISTS component_all_time_data (
                id              INTEGER PRIMARY KEY,
                component_name  TEXT UNIQUE NOT NULL,
                total_energy_uj INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        Ok(())
    }

    /// Opens the database for the UI without running migrations.
    pub fn open_without_migrations() -> Result<Self, DatabaseError> {
        Self::from_connection(Self::open_connection()?)
    }

    fn open_connection() -> Result<Connection, DatabaseError> {
        let conn = Connection::open(crate::paths::database_path())?;
        Self::configure_connection(&conn)?;
        Self::create_settings_table_if_not_exists(&conn)?;
        Ok(conn)
    }

    fn configure_connection(conn: &Connection) -> Result<(), DatabaseError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", "5000")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        conn.pragma_update(None, "journal_size_limit", WAL_SIZE_LIMIT_BYTES)?;
        Ok(())
    }

    fn create_settings_table_if_not_exists(conn: &Connection) -> Result<(), DatabaseError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ui_settings (
                id               INTEGER PRIMARY KEY CHECK (id = 1),
                language         TEXT NOT NULL DEFAULT 'EN',
                carbon_intensity TEXT NOT NULL DEFAULT 'WORLD',
                kwh_cost         TEXT NOT NULL DEFAULT 'WORLD',
                theme            TEXT NOT NULL DEFAULT 'Hunting',
                currency         TEXT NOT NULL DEFAULT 'USD',
                close_behavior TEXT NOT NULL DEFAULT 'ask'
            )",
        )?;
        // UI owned migration
        let _ = conn.execute(
            "ALTER TABLE ui_settings ADD COLUMN currency TEXT NOT NULL DEFAULT 'USD'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE ui_settings ADD COLUMN close_behavior TEXT NOT NULL DEFAULT 'ask'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE ui_settings ADD COLUMN psu_efficiency REAL NOT NULL DEFAULT 1.0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE ui_settings ADD COLUMN check_for_updates INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(())
    }

    fn from_connection(conn: Connection) -> Result<Self, DatabaseError> {
        let tables = match conn.prepare("SELECT tables FROM hardware_info ORDER BY id DESC LIMIT 1") {
            Err(e) => {
                crate::clog!("✗ Failed to read hardware_info tables: {:?}", e);
                None
            }
            Ok(mut stmt) => match stmt.query_row([], |row| row.get::<_, String>(0)).optional() {
                Ok(Some(materials)) => Some(
                    materials
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|name| is_valid_table_name(name))
                        .collect(),
                ),
                _ => None,
            },
        };
        Ok(Database { conn, tables })
    }

    pub fn user_version(&self) -> Result<i32, DatabaseError> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    pub fn is_schema_current(&self) -> Result<bool, DatabaseError> {
        Ok(self.user_version()? >= DATABASE_TARGET_VERSION)
    }

    /// Creates sensor tables that don't already exist.
    pub fn create_tables_if_not_exists(&mut self, hardware: &HardwareInfo) -> Result<(), DatabaseError> {
        let tx = self.conn.transaction()?;

        let mut current_tables = self.tables.clone().unwrap_or_default();
        let mut has_changed = false;
        for name in hardware.sensor_table_names() {
            if !current_tables.contains(&name.to_string()) {
                if let Some(create_sql) = dispatch_entry!(name, create_table_sql()) {
                    tx.execute_batch(&create_sql)?;
                    current_tables.push(name.to_string());
                    has_changed = true;
                }
            }
        }
        if has_changed {
            self.tables = Some(current_tables);
        }
        tx.commit()?;
        Ok(())
    }

    /// Returns the list of active sensor table names.
    pub fn get_tables(&self) -> Vec<String> {
        self.tables.clone().unwrap_or_default()
    }

    /// Insert an event and update component energy totals in a single transaction.
    pub fn insert_sample_and_update_energy(&mut self, sample: &MetricSample) -> Result<(), DatabaseError> {
        let timestamp_ms = sample.timestamp_ms();
        let duration_ms = sample.duration.as_millis().max(1) as i64;

        let tx = self.conn.transaction()?;
        for sensor_data in sample.data() {
            Self::insert_sensor_data(&tx, timestamp_ms, duration_ms, sensor_data)?;
        }

        // Batch energy updates in the same transaction
        for sensor_data in sample.data() {
            if let Some(energy) = sensor_data.total_energy() {
                tx.execute(
                    "INSERT INTO component_all_time_data (component_name, total_energy_uj) VALUES (?1, ?2) \
                     ON CONFLICT(component_name) DO UPDATE SET total_energy_uj = total_energy_uj + ?2",
                    params![sensor_data.table_name(), energy],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Inserts a sensor event with all its readings.
    pub fn insert_sample(&mut self, sample: &MetricSample) -> Result<(), DatabaseError> {
        let timestamp_ms = sample.timestamp_ms();
        let duration_ms = sample.duration.as_millis().max(1) as i64;

        let tx = self.conn.transaction()?;
        for sensor_data in sample.data() {
            Self::insert_sensor_data(&tx, timestamp_ms, duration_ms, sensor_data)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Insert hardware info if line with id=1 doesn't exist, otherwise update it
    pub fn insert_hardware_info(&mut self, hardware: &HardwareInfo) -> Result<(), DatabaseError> {
        let tables = hardware.sensor_table_names().join(",");
        let tx = self.conn.transaction()?;

        let existing: Option<i64> = tx
            .query_row("SELECT id FROM hardware_info WHERE id = 1", [], |row| row.get(0))
            .optional()?;

        if existing.is_some() {
            tx.execute(
                "UPDATE hardware_info SET tables = ?1, hardware_data = ?2 WHERE id = 1",
                params![tables, hardware.serialized()],
            )?;
        } else {
            tx.execute(
                "INSERT INTO hardware_info (id, tables, hardware_data) VALUES (1, ?1, ?2)",
                params![tables, hardware.serialized()],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    /// Loads the stored hardware info from the database.
    pub fn get_hardware_info(&self) -> Result<HardwareInfo, DatabaseError> {
        let query = "SELECT hardware_data FROM hardware_info WHERE id = 1";
        let mut stmt = self.conn.prepare(query)?;
        let result = stmt.query_row([], |row| {
            let hardware_info_serialized: String = row.get(0)?;
            let hardware_info: HardwareInfo = serde_json::from_str(&hardware_info_serialized)
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?;
            Ok(hardware_info)
        })?;

        Ok(result)
    }

    /// Adds energy to a component's cumulative total.
    pub fn update_component_all_time_data(
        &mut self,
        component_name: &str,
        energy: EnergyUj,
    ) -> Result<(), DatabaseError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO component_all_time_data (component_name, total_energy_uj) VALUES (?1, ?2) \
             ON CONFLICT(component_name) DO UPDATE SET total_energy_uj = total_energy_uj + ?2",
            params![component_name, energy],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Loads all persisted UI settings.
    pub fn load_ui_settings(&self) -> Result<Option<UiSettings>, DatabaseError> {
        let mut stmt = self.conn.prepare(
            "SELECT language, carbon_intensity, kwh_cost, theme, currency, close_behavior, psu_efficiency, check_for_updates \
             FROM ui_settings WHERE id = 1",
        )?;
        let result = stmt
            .query_row([], |row| {
                Ok(UiSettings {
                    language: row.get(0)?,
                    carbon_intensity: row.get(1)?,
                    kwh_cost: row.get(2)?,
                    theme: row.get(3)?,
                    currency: row.get::<_, Option<String>>(4)?.unwrap_or_else(|| "USD".to_string()),
                    close_behavior: CloseBehavior::from_code(&row.get::<_, String>(5)?),
                    psu_efficiency: row.get::<_, Option<f64>>(6)?.unwrap_or(1.0),
                    check_for_updates: row.get::<_, Option<i64>>(7)?.unwrap_or(0) != 0,
                })
            })
            .optional()?;
        Ok(result)
    }

    /// Persists all UI settings.
    pub fn save_ui_settings(&mut self, settings: &UiSettings) -> Result<(), DatabaseError> {
        self.conn.execute(
            "INSERT INTO ui_settings (id, language, carbon_intensity, kwh_cost, theme, currency, close_behavior, psu_efficiency, check_for_updates) \
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             ON CONFLICT(id) DO UPDATE SET \
               language = ?1, carbon_intensity = ?2, kwh_cost = ?3, theme = ?4, currency = ?5, close_behavior = ?6, psu_efficiency = ?7, check_for_updates = ?8",
            params![
                settings.language,
                settings.carbon_intensity,
                settings.kwh_cost,
                settings.theme,
                settings.currency,
                settings.close_behavior.code(),
                settings.psu_efficiency,
                settings.check_for_updates
            ],
        )?;
        Ok(())
    }

    fn insert_sensor_data(
        tx: &Transaction,
        timestamp_ms: i64,
        duration_ms: i64,
        sensor_data: &ComputedSensorData,
    ) -> Result<(), DatabaseError> {
        match sensor_data {
            ComputedSensorData::GPU(gpu) => {
                let device_id = get_or_create_device_id(tx, "gpu", gpu.name.as_deref().unwrap_or("unknown"))?;
                tx.execute(
                    "INSERT OR IGNORE INTO gpu_data \
                     (timestamp, duration_ms, device_id, total_energy_uj, usage_percent, vram_usage_percent) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        timestamp_ms,
                        duration_ms,
                        device_id,
                        gpu.total_energy,
                        gpu.usage_percent,
                        gpu.vram_usage_percent
                    ],
                )?;
                Ok(())
            }
            ComputedSensorData::Process(processes) => {
                for process in processes {
                    let identity = process
                        .measured
                        .process_exe_path
                        .as_deref()
                        .unwrap_or(&process.measured.app_name);
                    let app_id = get_or_create_app_id(
                        tx,
                        identity,
                        &process.measured.app_name,
                        process.measured.process_exe_path.as_deref(),
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO process_data \
                         (timestamp, duration_ms, app_id, process_energy_uj, \
                          process_cpu_usage, process_gpu_usage, process_mem_usage, \
                          read_bytes, written_bytes, subprocess_count) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            timestamp_ms,
                            duration_ms,
                            app_id,
                            process.process_energy,
                            process.measured.process_cpu_usage,
                            process.measured.process_gpu_usage,
                            process.measured.process_mem_usage,
                            process.measured.read_bytes,
                            process.measured.written_bytes,
                            process.subprocess_count
                        ],
                    )?;
                }
                Ok(())
            }
            ComputedSensorData::CPU(data) => Self::insert_entry(tx, timestamp_ms, duration_ms, data),
            ComputedSensorData::Ram(data) => Self::insert_entry(tx, timestamp_ms, duration_ms, data),
            ComputedSensorData::Disk(data) => Self::insert_entry(tx, timestamp_ms, duration_ms, data),
            ComputedSensorData::Network(data) => Self::insert_entry(tx, timestamp_ms, duration_ms, data),
            ComputedSensorData::Total(data) => Self::insert_entry(tx, timestamp_ms, duration_ms, data),
        }
    }

    fn insert_entry<T: DatabaseEntry>(
        tx: &Transaction,
        timestamp_ms: i64,
        duration_ms: i64,
        entry: &T,
    ) -> Result<(), DatabaseError> {
        let sql = T::insert_sql();
        let params = entry.insert_params(&timestamp_ms, &duration_ms);
        tx.execute(&sql, params.as_slice())?;
        Ok(())
    }

    /// Queries sensor data between two timestamps.
    pub fn select_data_in_time_range(
        &mut self,
        table_name: &str,
        start_time: SystemTime,
        end_time: SystemTime,
    ) -> Result<Vec<(SystemTime, i64, ComputedSensorData)>, DatabaseError> {
        let start_time_millis = to_epoch_millis(start_time)?;
        let end_time_millis = to_epoch_millis(end_time)?;

        let sensor_data_list = self.select_table_between_millis(table_name, start_time_millis, end_time_millis)?;
        Ok(to_system_time_records_with_duration(sensor_data_list))
    }

    /// Sums the stored total-energy readings in the given time range without averaging or normalization.
    pub fn total_energy_in_time_range(
        &self,
        start_time: SystemTime,
        end_time: SystemTime,
    ) -> Result<EnergyUj, DatabaseError> {
        let start_time_millis = to_epoch_millis(start_time)?;
        let end_time_millis = to_epoch_millis(end_time)?;
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(total_energy_uj), 0) FROM total_data \
             WHERE timestamp >= ?1 AND timestamp < ?2",
            params![start_time_millis, end_time_millis],
            |row| row.get(0),
        )?)
    }

    /// Sums all stored total-energy readings.
    pub fn all_time_total_energy(&self) -> Result<EnergyUj, DatabaseError> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(SUM(total_energy_uj), 0) FROM total_data", [], |row| {
                row.get(0)
            })?)
    }

    /// Queries all sensor tables between two timestamps.
    pub fn select_all_data_in_time_range(
        &mut self,
        start_time: SystemTime,
        end_time: SystemTime,
    ) -> Result<Vec<(SystemTime, i64, ComputedSensorData)>, DatabaseError> {
        let start_time_millis = to_epoch_millis(start_time)?;
        let end_time_millis = to_epoch_millis(end_time)?;

        let mut records = Vec::<(i64, i64, ComputedSensorData)>::new();
        if let Some(tables) = &self.tables {
            for table_name in tables {
                let mut table_records =
                    self.select_table_between_millis(table_name, start_time_millis, end_time_millis)?;
                records.append(&mut table_records);
            }
        }
        Ok(to_system_time_records_with_duration(records))
    }

    /// Returns windowed averages over the last N seconds.
    pub fn select_last_n_seconds_average(
        &mut self,
        n: i64,
        table_name: &str,
        window_seconds: i64,
    ) -> Result<Vec<(SystemTime, i64, ComputedSensorData)>, DatabaseError> {
        if n <= 0 || window_seconds <= 0 {
            return Ok(Vec::new());
        }

        if table_name == ProcessData::table_name_static() {
            return Ok(Vec::new());
        }

        let now_ms = to_epoch_millis(SystemTime::now())?;
        let window_ms = window_seconds * 1000;
        let bucket_count = ((n + window_seconds) / window_seconds).max(1);

        let end_window_start = align_to_window_start(now_ms, window_ms);
        let start_window_start = end_window_start - (bucket_count) * window_ms;
        let query_end_exclusive = end_window_start + window_ms;

        let sensor_data_list = if table_name == TotalData::table_name_static() {
            self.select_windowed_total_data(start_window_start, query_end_exclusive, window_seconds)?
        } else {
            self.select_windowed_table_data(table_name, start_window_start, query_end_exclusive, window_seconds)?
        };

        Ok(to_system_time_records_with_duration(sensor_data_list))
    }

    /// Returns the most recent N timestamped records.
    pub fn select_last_n_records(
        &mut self,
        n: i64,
    ) -> Result<Vec<(SystemTime, i64, ComputedSensorData)>, DatabaseError> {
        let mut records = Vec::<(SystemTime, i64, ComputedSensorData)>::new();

        let tables = match &self.tables {
            Some(t) => t.clone(),
            None => return Ok(records),
        };

        let union_parts: Vec<String> = tables
            .iter()
            .filter(|t| is_valid_table_name(t) && t.as_str() != ProcessData::table_name_static())
            .map(|t| format!("SELECT timestamp, duration_ms FROM {t}"))
            .collect();

        if union_parts.is_empty() {
            return Ok(records);
        }

        let union_sql = format!(
            "SELECT DISTINCT timestamp, duration_ms FROM ({}) \
             WHERE duration_ms < {HOUR_MS} \
             ORDER BY timestamp DESC LIMIT ?1",
            union_parts.join(" UNION ALL ")
        );

        let ts_pairs: Vec<(i64, i64)> = self
            .conn
            .prepare(&union_sql)?
            .query_map(params![n], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        if ts_pairs.is_empty() {
            return Ok(records);
        }

        // Build a map from timestamp_ms -> (SystemTime, duration_ms)
        let mut ts_map: HashMap<i64, (SystemTime, i64)> = HashMap::new();
        for &(ts_ms, dur_ms) in &ts_pairs {
            ts_map.entry(ts_ms).or_insert_with(|| {
                (
                    SystemTime::UNIX_EPOCH + time::Duration::from_millis(ts_ms as u64),
                    dur_ms,
                )
            });
        }

        // Build the IN-clause for timestamp values
        let ts_list: Vec<String> = ts_pairs.iter().map(|(ts, _)| ts.to_string()).collect();
        let ts_in = ts_list.join(",");

        for table_name in &tables {
            if table_name == ProcessData::table_name_static() {
                continue;
            }
            if !is_valid_table_name(table_name) {
                continue;
            }

            // TODO: unify the query when the UI can handle several gpu values per timestamp
            let query = if table_name == GPUData::table_name_static() {
                format!(
                    "SELECT d.timestamp, \
                     SUM(d.total_energy_uj) AS total_energy_uj, \
                     AVG(d.usage_percent) AS usage_percent, \
                     AVG(d.vram_usage_percent) AS vram_usage_percent \
                     FROM gpu_data d \
                     WHERE d.timestamp IN ({ts_in}) AND d.duration_ms < {HOUR_MS} \
                     GROUP BY d.timestamp",
                )
            } else {
                format!(
                    "SELECT d.timestamp, d.* FROM {table} d \
                     WHERE d.timestamp IN ({ts_in}) AND d.duration_ms < {HOUR_MS}",
                    table = table_name,
                )
            };

            let sensor_data_list = self.execute_sensor_query(table_name, &query, [])?;
            for (ts_ms, _, sensor_data) in sensor_data_list {
                if let Some(&(sys_time, dur_ms)) = ts_map.get(&ts_ms) {
                    records.push((sys_time, dur_ms, sensor_data));
                }
            }
        }
        Ok(records)
    }

    /// Loads cumulative energy totals for all components.
    pub fn get_all_time_data(&mut self) -> Result<AllTimeData, DatabaseError> {
        let mut components = HashMap::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT component_name, total_energy_uj FROM component_all_time_data")
        {
            if let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, EnergyUj>(1)?))) {
                for row in rows.flatten() {
                    components.insert(row.0, row.1);
                }
            }
        }
        Ok(AllTimeData { components })
    }

    /// Dispatches a raw SQL query to the correct typed table reader.
    pub fn execute_sensor_query<P>(
        &self,
        table_name: &str,
        query: &str,
        params: P,
    ) -> rusqlite::Result<Vec<(i64, i64, ComputedSensorData)>>
    where
        P: rusqlite::Params,
    {
        dispatch_entry!(table_name, self, query_sensor_table, P, (query, params)).unwrap_or_else(|| Ok(Vec::new()))
    }

    fn query_sensor_table<T, P>(&self, query: &str, params: P) -> rusqlite::Result<Vec<(i64, i64, ComputedSensorData)>>
    where
        T: DatabaseEntry + Into<ComputedSensorData>,
        P: rusqlite::Params,
    {
        let mut stmt = self.conn.prepare(query)?;
        let rows = stmt.query_map(params, |row| {
            let ts_id_or_millis: i64 = row.get(0)?;
            let duration_ms: i64 = row.get(1)?;
            let data = T::from_row(row)?;
            Ok((ts_id_or_millis, duration_ms, data.into()))
        })?;

        rows.collect()
    }

    fn select_table_between_millis(
        &self,
        table_name: &str,
        start_time_millis: i64,
        end_time_millis: i64,
    ) -> Result<Vec<(i64, i64, ComputedSensorData)>, DatabaseError> {
        if !is_valid_table_name(table_name) {
            return Err(DatabaseError::QueryError(format!(
                "Rejected table name: {}",
                table_name
            )));
        }
        // Aggregate multiple GPU device rows into a single reading per timestamp
        let query = if table_name == GPUData::table_name_static() {
            "SELECT timestamp, \
                  MAX(duration_ms) AS duration_ms, \
                  SUM(total_energy_uj) AS total_energy_uj, \
                  AVG(usage_percent) AS usage_percent, \
                  AVG(vram_usage_percent) AS vram_usage_percent \
              FROM gpu_data \
              WHERE timestamp >= ?1 AND timestamp <= ?2 \
              GROUP BY timestamp \
              ORDER BY timestamp ASC"
                .to_string()
        } else {
            format!(
                "SELECT timestamp, duration_ms, {table}.* \
                  FROM {table} \
                  WHERE timestamp >= ?1 AND timestamp <= ?2 \
                  ORDER BY timestamp ASC",
                table = table_name
            )
        };

        Ok(self.execute_sensor_query(table_name, &query, params![start_time_millis, end_time_millis])?)
    }

    fn select_windowed_table_data(
        &self,
        table_name: &str,
        start_window_start: i64,
        end_exclusive: i64,
        window_seconds: i64,
    ) -> Result<Vec<(i64, i64, ComputedSensorData)>, DatabaseError> {
        if !is_valid_table_name(table_name) {
            return Err(DatabaseError::QueryError(format!(
                "Rejected table name: {}",
                table_name
            )));
        }
        let live_cols = get_windowed_columns(table_name, "d.", window_seconds, WindowedSource::Live)?;
        let hourly_cols = get_windowed_columns(table_name, "d.", window_seconds, WindowedSource::Hourly)?;
        let query = |cols: &str, is_live: bool| {
            let dur_filter = if is_live {
                format!("d.duration_ms < {HOUR_MS}")
            } else {
                format!("d.duration_ms >= {HOUR_MS}")
            };
            if table_name == "gpu_data" {
                format!(
                    "SELECT \
                        (d.timestamp / (?2 * 1000)) * (?2 * 1000) AS window_start, \
                        (?2 * 1000) AS duration_ms, \
                        {} \
                     FROM ( \
                        SELECT duration_ms, timestamp, \
                               SUM(total_energy_uj) AS total_energy_uj, \
                               SUM(usage_percent) AS usage_percent, \
                               SUM(vram_usage_percent) AS vram_usage_percent \
                        FROM gpu_data \
                        GROUP BY duration_ms, timestamp \
                     ) d \
                     WHERE d.timestamp >= ?1 AND d.timestamp < ?3 \
                       AND {} \
                     GROUP BY window_start \
                     ORDER BY window_start ASC",
                    cols, dur_filter
                )
            } else {
                format!(
                    "SELECT \
                        (d.timestamp / (?2 * 1000)) * (?2 * 1000) AS window_start, \
                        (?2 * 1000) AS duration_ms, \
                        {} \
                     FROM {table} d \
                     WHERE d.timestamp >= ?1 AND d.timestamp < ?3 \
                       AND {} \
                     GROUP BY window_start \
                     ORDER BY window_start ASC",
                    cols,
                    dur_filter,
                    table = table_name
                )
            }
        };

        let live_rows = self.execute_sensor_query(
            table_name,
            &query(&live_cols, true),
            params![start_window_start, window_seconds, end_exclusive],
        )?;
        let hourly_rows = self.execute_sensor_query(
            table_name,
            &query(&hourly_cols, false),
            params![start_window_start, window_seconds, end_exclusive],
        )?;

        let mut live_by_window = HashMap::new();
        for (window_start, duration_ms, data) in live_rows {
            live_by_window.insert(window_start, (duration_ms, data));
        }

        let mut hourly_by_window = HashMap::new();
        for (window_start, duration_ms, data) in hourly_rows {
            hourly_by_window.insert(window_start, (duration_ms, data));
        }

        let mut filled = Vec::new();
        let mut current = start_window_start;
        while current < end_exclusive {
            let (duration_ms, data) = live_by_window
                .remove(&current)
                .or_else(|| hourly_by_window.remove(&current))
                .or_else(|| zero_sensor_data(table_name).map(|data| (window_seconds * 1000, data)))
                .ok_or_else(|| {
                    DatabaseError::QueryError(format!("Unsupported table for windowed average: {}", table_name))
                })?;
            filled.push((current, duration_ms, data));
            current += window_seconds * 1000;
        }

        Ok(filled)
    }

    fn select_windowed_total_data(
        &self,
        start_window_start: i64,
        end_exclusive: i64,
        window_seconds: i64,
    ) -> Result<Vec<(i64, i64, ComputedSensorData)>, DatabaseError> {
        let second_query = "SELECT \
                (timestamp / (?2 * 1000)) * (?2 * 1000) AS window_start, \
            (?2 * 1000) AS duration_ms, \
                CAST(SUM(COALESCE(total_energy_uj, 0)) / ?2 AS INTEGER) AS total_energy_uj \
             FROM total_data \
             WHERE duration_ms < ?4 \
               AND timestamp >= ?1 \
               AND timestamp < ?3 \
             GROUP BY window_start \
             ORDER BY window_start ASC";

        let hour_query = "SELECT \
                (timestamp / (?2 * 1000)) * (?2 * 1000) AS window_start, \
            (?2 * 1000) AS duration_ms, \
                CAST(AVG(COALESCE(total_energy_uj, 0)) / (?4 / 1000) AS INTEGER) AS total_energy_uj \
             FROM total_data \
             WHERE duration_ms >= ?4 \
               AND timestamp >= ?1 \
               AND timestamp < ?3 \
             GROUP BY window_start \
             ORDER BY window_start ASC";

        let second_rows = self.execute_sensor_query(
            TotalData::table_name_static(),
            second_query,
            params![start_window_start, window_seconds, end_exclusive, HOUR_MS],
        )?;

        let hour_rows = self.execute_sensor_query(
            TotalData::table_name_static(),
            hour_query,
            params![start_window_start, window_seconds, end_exclusive, HOUR_MS],
        )?;

        let mut second_by_window = HashMap::new();
        for (window_start, duration_ms, data) in second_rows {
            second_by_window.insert(window_start, (duration_ms, data));
        }

        let mut hour_by_window = HashMap::new();
        for (window_start, duration_ms, data) in hour_rows {
            hour_by_window.insert(window_start, (duration_ms, data));
        }

        let mut filled = Vec::new();
        let mut current = start_window_start;
        while current < end_exclusive {
            let (duration_ms, data) = if let Some(second_data) = second_by_window.remove(&current) {
                second_data
            } else if let Some(hour_data) = hour_by_window.remove(&current) {
                hour_data
            } else {
                (
                    window_seconds * 1000,
                    ComputedSensorData::Total(TotalData {
                        total_energy: EnergyUj::from_u64(0),
                    }),
                )
            };

            filled.push((current, duration_ms, data));
            current += window_seconds * 1000;
        }

        Ok(filled)
    }

    /// Returns top-N processes averaged over the given time range.
    pub fn select_top_processes_average(
        &self,
        n_seconds: i64,
        top_n: usize,
    ) -> Result<Vec<(SystemTime, ComputedSensorData)>, DatabaseError> {
        if n_seconds == 0 {
            return Ok(vec![(SystemTime::now(), ComputedSensorData::Process(Vec::new()))]);
        }

        let now_ms = to_epoch_millis(SystemTime::now())?;
        let start = now_ms - n_seconds * 1000;

        // JOIN apps to recover app_name and exe_path
        let query = "\
                SELECT \
                    ?2 AS timestamp, \
                    (?2 - ?1) AS duration_ms, \
                    a.name AS app_name, \
                    a.exe_path AS process_exe_path, \
                    CAST(SUM(COALESCE(p.process_energy_uj, 0)) AS INTEGER) AS process_energy_uj, \
                    MIN(SUM(COALESCE(p.process_cpu_usage, 0.0) * p.duration_ms) / SUM(p.duration_ms), 100.0) AS process_cpu_usage, \
                    MIN(SUM(COALESCE(p.process_gpu_usage, 0.0) * p.duration_ms) / SUM(p.duration_ms), 100.0) AS process_gpu_usage, \
                    MIN(SUM(COALESCE(p.process_mem_usage, 0.0) * p.duration_ms) / SUM(p.duration_ms), 100.0) AS process_mem_usage, \
                    CAST(SUM(COALESCE(p.read_bytes, 0)) * 1000.0 / SUM(p.duration_ms) AS INTEGER) AS read_bytes, \
                    CAST(SUM(COALESCE(p.written_bytes, 0)) * 1000.0 / SUM(p.duration_ms) AS INTEGER) AS written_bytes, \
                    CAST(MAX(p.subprocess_count) AS INTEGER) AS subprocess_count \
                FROM process_data p \
                JOIN apps a ON p.app_id = a.id \
                WHERE p.timestamp >= ?1 AND p.timestamp < ?2 \
                GROUP BY p.app_id \
                ORDER BY process_energy_uj DESC \
                LIMIT ?3";

        let top_n = i64::try_from(top_n).unwrap_or(i64::MAX);
        let rows = self.execute_sensor_query(
            ProcessData::table_name_static(),
            query,
            rusqlite::params![start, now_ms, top_n],
        )?;

        let mut processes = Vec::new();
        for (_, _, data) in rows {
            if let ComputedSensorData::Process(mut proc_data) = data {
                processes.append(&mut proc_data);
            }
        }
        Ok(vec![(
            from_epoch_millis(now_ms as i64),
            ComputedSensorData::Process(processes),
        )])
    }

    /// Returns the top energy consumer per window for the last N seconds.
    ///
    /// Windows are aligned exactly like `select_last_n_seconds_average`, so every returned
    /// window start matches a bucket of the total chart. One query covers the whole range.
    pub fn select_last_n_seconds_top_processes(
        &self,
        n: i64,
        window_seconds: i64,
    ) -> Result<Vec<(i64, String)>, DatabaseError> {
        if n <= 0 || window_seconds <= 0 {
            return Ok(Vec::new());
        }

        let now_ms = to_epoch_millis(SystemTime::now())?;
        let window_ms = window_seconds * 1000;
        let bucket_count = ((n + window_seconds) / window_seconds).max(1);

        let end_window_start = align_to_window_start(now_ms, window_ms);
        let start_window_start = end_window_start - bucket_count * window_ms;
        let query_end_exclusive = end_window_start + window_ms;

        self.select_top_process_per_window(start_window_start, query_end_exclusive, window_seconds)
    }

    /// Returns `(window_start_ms, app_name)` for the app with the most energy in each window.
    ///
    /// Energy is summed per app inside each window, ties are broken by app name, and windows
    /// whose top energy is zero are skipped. Runs as a single query over `process_data`.
    pub fn select_top_process_per_window(
        &self,
        start_ms: i64,
        end_exclusive_ms: i64,
        window_seconds: i64,
    ) -> Result<Vec<(i64, String)>, DatabaseError> {
        if window_seconds <= 0 || end_exclusive_ms <= start_ms {
            return Ok(Vec::new());
        }

        let query = "\
            SELECT window_start, app_name FROM ( \
                SELECT window_start, app_name, energy, \
                       ROW_NUMBER() OVER ( \
                           PARTITION BY window_start \
                           ORDER BY energy DESC, app_name ASC \
                       ) AS rank_in_window \
                FROM ( \
                    SELECT (p.timestamp / (?3 * 1000)) * (?3 * 1000) AS window_start, \
                           MAX(a.name) AS app_name, \
                           SUM(COALESCE(p.process_energy_uj, 0)) AS energy \
                    FROM process_data p \
                    JOIN apps a ON p.app_id = a.id \
                    WHERE p.timestamp >= ?1 AND p.timestamp < ?2 \
                    GROUP BY window_start, p.app_id \
                ) \
            ) \
            WHERE rank_in_window = 1 AND energy > 0 \
            ORDER BY window_start ASC";

        let mut stmt = self.conn.prepare(query)?;
        let rows = stmt.query_map(params![start_ms, end_exclusive_ms, window_seconds], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

/// Returns the id of the device row matching (kind, name), inserting if absent.
pub fn get_or_create_device_id(conn: &Connection, kind: &str, name: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "INSERT INTO devices (kind, name) VALUES (?1, ?2)
         ON CONFLICT (kind, name) DO UPDATE SET kind = excluded.kind
         RETURNING id",
        params![kind, name],
        |row| row.get(0),
    )
}

/// Returns the id of the app row matching identity, inserting or updating if absent.
pub fn get_or_create_app_id(
    conn: &Connection,
    identity: &str,
    name: &str,
    exe_path: Option<&str>,
) -> rusqlite::Result<i64> {
    conn.query_row(
        "INSERT INTO apps (identity, name, exe_path) VALUES (?1, ?2, ?3)
         ON CONFLICT (identity) DO UPDATE SET name = excluded.name
         RETURNING id",
        params![identity, name, exe_path],
        |row| row.get(0),
    )
}

#[derive(Clone, Copy)]
enum WindowedSource {
    Live,
    Hourly,
}

fn get_windowed_columns(
    table_name: &str,
    prefix: &str,
    window_seconds: i64,
    source: WindowedSource,
) -> Result<String, DatabaseError> {
    let columns = dispatch_entry!(table_name, columns_static())
        .ok_or_else(|| DatabaseError::QueryError(format!("Unknown table for average columns: {}", table_name)))?;

    let aggregated = columns
        .iter()
        .filter(|(name, _)| *name != "device_id" && *name != "app_id")
        .map(|(name, sql_type)| windowed_column_expr(prefix, name, sql_type, window_seconds, source))
        .collect::<Vec<_>>()
        .join(", ");

    Ok(aggregated)
}

fn windowed_column_expr(
    prefix: &str,
    name: &str,
    sql_type: &str,
    window_seconds: i64,
    source: WindowedSource,
) -> String {
    let qualified = format!("{prefix}{name}");
    // Aggregation semantics are inferred from the column-name suffix:
    //   _percent → simple average (already a ratio, no time weighting needed)
    //   _uj      → energy; sum live records and normalize per second
    //   _bytes   → byte rate; live records sum/normalize, hourly records are
    //              already per-second averages so a plain AVG is correct
    //   anything else → plain average
    let expr = if name.ends_with("_percent") {
        format!("AVG({qualified})")
    } else if name.ends_with("_uj") {
        format!("SUM(COALESCE({qualified}, 0)) / {window_seconds}")
    } else if name.ends_with("_bytes") {
        match source {
            WindowedSource::Live => format!("SUM(COALESCE({qualified}, 0)) / {window_seconds}"),
            WindowedSource::Hourly => format!("AVG(COALESCE({qualified}, 0))"),
        }
    } else {
        format!("AVG({qualified})")
    };
    if sql_type.contains("INTEGER") {
        format!("CAST({expr} AS INTEGER) AS {name}")
    } else {
        format!("{expr} AS {name}")
    }
}

fn zero_sensor_data(table_name: &str) -> Option<ComputedSensorData> {
    dispatch_entry!(table_name, zero())
}

fn to_epoch_millis(ts: SystemTime) -> Result<i64, DatabaseError> {
    Ok(ts.duration_since(SystemTime::UNIX_EPOCH)?.as_millis() as i64)
}

fn from_epoch_millis(ts_millis: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(ts_millis as u64)
}

fn to_system_time_records_with_duration(
    records: Vec<(i64, i64, ComputedSensorData)>,
) -> Vec<(SystemTime, i64, ComputedSensorData)> {
    records
        .into_iter()
        .map(|(ts_millis, duration_ms, data)| (from_epoch_millis(ts_millis), duration_ms, data))
        .collect()
}

fn align_to_window_start(timestamp_ms: i64, window_ms: i64) -> i64 {
    timestamp_ms - timestamp_ms.rem_euclid(window_ms)
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    fn wal_size(db_path: &std::path::Path) -> u64 {
        let mut wal = db_path.as_os_str().to_owned();
        wal.push("-wal");
        std::fs::metadata(wal).map(|m| m.len()).unwrap_or(0)
    }

    /// Regression test for #170: one large transaction (e.g. the daily purge) used to
    /// inflate the WAL file, which SQLite then reused forever without shrinking it.
    #[test]
    fn wal_file_shrinks_back_after_a_large_transaction() {
        let path = std::env::temp_dir().join(format!(
            "wattseal-wal-{}-{}.db",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut conn = Connection::open(&path).unwrap();
        Database::configure_connection(&conn).unwrap();
        conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY, payload BLOB NOT NULL)")
            .unwrap();

        // One big transaction: ~32 MB of WAL frames, far above the auto-checkpoint threshold.
        let tx = conn.transaction().unwrap();
        for _ in 0..8_000 {
            tx.execute("INSERT INTO t (payload) VALUES (zeroblob(4000))", [])
                .unwrap();
        }
        tx.commit().unwrap();
        assert!(wal_size(&path) > 16 * 1024 * 1024, "test setup should inflate the WAL");

        // Normal small writes afterwards, like the 1 Hz collector. Auto-checkpoint resets the WAL.
        for _ in 0..3_000 {
            conn.execute("INSERT INTO t (payload) VALUES (zeroblob(16))", [])
                .unwrap();
        }

        let size = wal_size(&path);
        drop(conn);
        for suffix in ["", "-wal", "-shm"] {
            let mut p = path.as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
        assert!(
            size <= WAL_SIZE_LIMIT_BYTES as u64,
            "WAL stayed at {size} bytes after checkpoints, limit is {WAL_SIZE_LIMIT_BYTES}"
        );
    }

    #[test]
    fn update_check_is_disabled_by_default_and_round_trips() {
        // Fresh install: the row is created without naming the column, so it must default to off.
        let conn = Connection::open_in_memory().unwrap();
        Database::create_settings_table_if_not_exists(&conn).unwrap();
        let mut database = Database { conn, tables: None };
        database
            .conn
            .execute("INSERT INTO ui_settings (id) VALUES (1)", [])
            .unwrap();
        let mut settings = database.load_ui_settings().unwrap().unwrap();
        assert!(!settings.check_for_updates);

        settings.check_for_updates = true;
        database.save_ui_settings(&settings).unwrap();
        assert!(database.load_ui_settings().unwrap().unwrap().check_for_updates);

        settings.check_for_updates = false;
        database.save_ui_settings(&settings).unwrap();
        assert!(!database.load_ui_settings().unwrap().unwrap().check_for_updates);
    }

    #[test]
    fn existing_settings_get_update_check_disabled_by_migration() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE ui_settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                language TEXT NOT NULL DEFAULT 'EN',
                carbon_intensity TEXT NOT NULL DEFAULT 'WORLD',
                kwh_cost TEXT NOT NULL DEFAULT 'WORLD',
                theme TEXT NOT NULL DEFAULT 'Hunting'
            );
            INSERT INTO ui_settings VALUES (1, 'EN', 'WORLD', 'WORLD', 'Hunting');",
        )
        .unwrap();

        Database::create_settings_table_if_not_exists(&conn).unwrap();
        let database = Database { conn, tables: None };
        assert!(!database.load_ui_settings().unwrap().unwrap().check_for_updates);
    }

    #[test]
    fn existing_settings_default_to_asking_before_close() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE ui_settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                language TEXT NOT NULL DEFAULT 'EN',
                carbon_intensity TEXT NOT NULL DEFAULT 'World average',
                kwh_cost TEXT NOT NULL DEFAULT 'World average',
                theme TEXT NOT NULL DEFAULT 'Hunting'
            );
            INSERT INTO ui_settings VALUES (1, 'DE', 'Germany', '0.35', 'Hunting');",
        )
        .unwrap();

        Database::create_settings_table_if_not_exists(&conn).unwrap();
        Database::create_settings_table_if_not_exists(&conn).unwrap();
        let database = Database { conn, tables: None };
        let settings = database.load_ui_settings().unwrap().unwrap();
        assert_eq!(settings.close_behavior, CloseBehavior::Ask);
        assert_eq!(settings.language, "DE");
        assert_eq!(settings.carbon_intensity, "Germany");
        assert_eq!(settings.kwh_cost, "0.35");
        assert_eq!(settings.theme, "Hunting");
        assert_eq!(settings.currency, "USD");
    }

    #[test]
    fn close_preference_survives_reopening_and_can_be_disabled() {
        let path = std::env::temp_dir().join(format!(
            "wattseal-close-settings-{}-{}.db",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let open = || {
            let conn = Connection::open(&path).unwrap();
            Database::create_settings_table_if_not_exists(&conn).unwrap();
            Database { conn, tables: None }
        };
        {
            let mut database = open();
            assert!(database.load_ui_settings().unwrap().is_none());
            database
                .conn
                .execute("INSERT INTO ui_settings (id) VALUES (1)", [])
                .unwrap();
            let mut settings = database.load_ui_settings().unwrap().unwrap();
            assert_eq!(settings.close_behavior, CloseBehavior::Ask);
            settings.close_behavior = CloseBehavior::WindowOnly;
            settings.currency = "EUR".into();
            database.save_ui_settings(&settings).unwrap();
        }
        {
            let mut database = open();
            let mut settings = database.load_ui_settings().unwrap().unwrap();
            assert_eq!(settings.close_behavior, CloseBehavior::WindowOnly);
            assert_eq!(settings.currency, "EUR");
            settings.close_behavior = CloseBehavior::Everything;
            database.save_ui_settings(&settings).unwrap();
        }
        {
            let mut database = open();
            let mut settings = database.load_ui_settings().unwrap().unwrap();
            assert_eq!(settings.close_behavior, CloseBehavior::Everything);
            settings.close_behavior = CloseBehavior::Ask;
            database.save_ui_settings(&settings).unwrap();
        }
        assert_eq!(
            open().load_ui_settings().unwrap().unwrap().close_behavior,
            CloseBehavior::Ask
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unknown_close_behavior_prompts_instead_of_exiting() {
        let conn = Connection::open_in_memory().unwrap();
        Database::create_settings_table_if_not_exists(&conn).unwrap();
        conn.execute("INSERT INTO ui_settings (id, close_behavior) VALUES (1, 'unknown')", [])
            .unwrap();
        let database = Database { conn, tables: None };
        assert_eq!(
            database.load_ui_settings().unwrap().unwrap().close_behavior,
            CloseBehavior::Ask
        );
    }

    #[test]
    fn total_energy_queries_sum_stored_records_without_normalizing_them() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE total_data (
                timestamp INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL,
                total_energy_uj INTEGER NOT NULL
            );
            INSERT INTO total_data VALUES
                (100, 1000, 1000000),
                (200, 3600000, 7200000),
                (300, 1000, 3000000);",
        )
        .unwrap();
        let database = Database { conn, tables: None };

        let range_total = database
            .total_energy_in_time_range(
                SystemTime::UNIX_EPOCH + Duration::from_millis(150),
                SystemTime::UNIX_EPOCH + Duration::from_millis(300),
            )
            .unwrap();
        let all_time_total = database.all_time_total_energy().unwrap();

        assert_eq!(range_total.as_u64(), 7_200_000);
        assert_eq!(all_time_total.as_u64(), 11_200_000);
        assert!(range_total <= all_time_total);
    }

    fn process_test_database() -> Database {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE apps (
                id       INTEGER PRIMARY KEY,
                identity TEXT NOT NULL UNIQUE,
                name     TEXT NOT NULL,
                exe_path TEXT
            );
            CREATE TABLE process_data (
                timestamp          INTEGER NOT NULL,
                duration_ms        INTEGER NOT NULL,
                app_id             INTEGER NOT NULL REFERENCES apps(id),
                process_energy_uj  INTEGER,
                process_cpu_usage  REAL,
                process_gpu_usage  REAL,
                process_mem_usage  REAL,
                read_bytes         INTEGER,
                written_bytes      INTEGER,
                subprocess_count   INTEGER,
                PRIMARY KEY (timestamp, duration_ms, app_id)) WITHOUT ROWID;
            INSERT INTO apps (id, identity, name) VALUES (1, 'alpha', 'Alpha'), (2, 'beta', 'Beta');
            INSERT INTO process_data (timestamp, duration_ms, app_id, process_energy_uj) VALUES
                (100000, 1000, 1, 5), (100000, 1000, 2, 3),
                (101000, 1000, 1, 1), (101000, 1000, 2, 4),
                (102100, 1000, 1, 2), (102900, 1000, 1, 2), (102500, 1000, 2, 3),
                (103000, 1000, 1, 0),
                (99000, 1000, 2, 100), (104000, 1000, 2, 100);",
        )
        .unwrap();
        Database { conn, tables: None }
    }

    #[test]
    fn top_process_per_window_picks_max_energy_app_per_bucket() {
        let database = process_test_database();

        let rows = database.select_top_process_per_window(100_000, 104_000, 1).unwrap();

        // 100000: Alpha 5 > Beta 3. 101000: Beta 4 > Alpha 1.
        // 102000: Alpha 4 (two samples summed) > Beta 3. 103000: all zero, skipped.
        assert_eq!(
            rows,
            vec![
                (100_000, "Alpha".to_string()),
                (101_000, "Beta".to_string()),
                (102_000, "Alpha".to_string()),
            ]
        );
    }

    #[test]
    fn top_process_per_window_breaks_ties_by_app_name() {
        let database = process_test_database();
        database
            .conn
            .execute_batch(
                "INSERT INTO process_data (timestamp, duration_ms, app_id, process_energy_uj) VALUES
                    (105000, 1000, 1, 7), (105000, 1000, 2, 7);",
            )
            .unwrap();

        let rows = database.select_top_process_per_window(105_000, 106_000, 1).unwrap();

        assert_eq!(rows, vec![(105_000, "Alpha".to_string())]);
    }

    #[test]
    fn top_process_per_window_sums_samples_inside_coarse_buckets() {
        let database = process_test_database();

        // One 10 s window covering 100000..110000 (the 104000 sample is excluded by the range end).
        let rows = database.select_top_process_per_window(100_000, 104_000, 10).unwrap();

        // Alpha: 5 + 1 + 2 + 2 + 0 = 10, Beta: 3 + 4 + 3 = 10 → tie → "Alpha".
        assert_eq!(rows, vec![(100_000, "Alpha".to_string())]);
    }

    #[test]
    fn top_process_per_window_ignores_rows_outside_range_and_empty_ranges() {
        let database = process_test_database();

        let outside = database.select_top_process_per_window(200_000, 300_000, 1).unwrap();
        assert!(outside.is_empty());

        let inverted = database.select_top_process_per_window(104_000, 100_000, 1).unwrap();
        assert!(inverted.is_empty());

        let zero_window = database.select_top_process_per_window(100_000, 104_000, 0).unwrap();
        assert!(zero_window.is_empty());
    }
}
