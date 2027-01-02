use std::{
    cell::{Cell, RefCell},
    time::Instant,
};

use common::{
    EnergyUj,
    types::{Byte, DiskData, DiskInfo, InitialInfo, SensorData},
};
use sysinfo::{DiskKind, Disks};

use crate::sensors::{Sensor, SensorError};

const SSD_IDLE_W: f64 = 0.05;
const HDD_IDLE_W: f64 = 3.0;
const UNKNOWN_IDLE_W: f64 = 0.3;

// Watts per MB/s
const SSD_W_PER_MB_S: f64 = 0.015;
const HDD_W_PER_MB_S: f64 = 0.035;
const UNKNOWN_W_PER_MB_S: f64 = 0.02;

// Highest active power in the Samsung 990 PRO (5.8 W) and Seagate IronWolf Pro (10.1 W) data sheets, rounded.
const SSD_MAX_W: f64 = 6.0;
const HDD_MAX_W: f64 = 10.0;
const UNKNOWN_MAX_W: f64 = SSD_MAX_W;

/// Disk I/O sensor that estimates power from throughput.
pub struct DiskSensor {
    disks: RefCell<Disks>,
    last_reading: Cell<Instant>,
}

impl DiskSensor {
    /// Creates a sensor with a refreshed list of disks.
    pub fn new() -> Result<Self, SensorError> {
        let disks = Disks::new_with_refreshed_list()
            .map_err(|e| SensorError::ReadError(format!("Failed to initialize disks: {e:?}")))?;

        Ok(Self {
            disks: RefCell::new(disks),
            last_reading: Cell::new(Instant::now()),
        })
    }
}

impl Sensor for DiskSensor {
    fn read_full_data(&self) -> Result<SensorData, SensorError> {
        let now = Instant::now();
        let duration = now.duration_since(self.last_reading.get()).as_secs_f64().max(0.001);

        let mut read_bytes = 0;
        let mut written_bytes = 0;
        let mut total_energy_j = 0.0;

        let mut disks = self
            .disks
            .try_borrow_mut()
            .map_err(|e| SensorError::ReadError(format!("Failed to borrow disks: {}", e)))?;
        disks.refresh(true);

        for disk in disks.iter() {
            let usage = disk.usage();
            let rd_b = usage.read_bytes;
            let wr_b = usage.written_bytes;
            read_bytes += rd_b;
            written_bytes += wr_b;
            let throughput_mb_s = (rd_b + wr_b) as f64 / 1_048_576.0 / duration;
            let power = estimate_power(disk.kind(), throughput_mb_s);
            total_energy_j += power * duration;
        }

        self.last_reading.set(now);

        Ok(SensorData::Disk(DiskData {
            total_energy: Some(EnergyUj::from_joules(total_energy_j)),
            read_bytes: Byte::from(read_bytes),
            written_bytes: Byte::from(written_bytes),
        }))
    }

    fn read_initial_info(&self) -> Result<InitialInfo, SensorError> {
        let disks = self
            .disks
            .try_borrow()
            .map_err(|e| SensorError::ReadError(format!("Failed to borrow disks: {}", e)))?;

        let mut disk_info = Vec::new();
        for disk in disks.iter() {
            let name = disk.name().to_string_lossy().to_string();
            let mount = disk.mount_point().display().to_string();
            let kind = disk_kind_label(disk);
            let total = disk.total_space();
            let avail = disk.available_space();
            let used = total - avail;
            let fs = disk.file_system().to_string_lossy().to_string();

            disk_info.push(DiskInfo {
                name: name.clone(),
                mount_point: mount.clone(),
                file_system: fs,
                disk_type: kind.to_string(),
                total_bytes: total,
                used_bytes: used,
            });
        }
        Ok(InitialInfo::Disks(disk_info))
    }

    fn read_name(&self) -> Result<String, SensorError> {
        let disks = self
            .disks
            .try_borrow()
            .map_err(|e| SensorError::ReadError(format!("Failed to borrow disks: {}", e)))?;

        let names: Vec<String> = disks
            .iter()
            .map(|disk| disk.name().to_string_lossy().to_string())
            .collect();

        Ok(format!("Disk(s): [{}]", names.join(", ")))
    }
}

/// Estimates disk power in watts from its throughput in MB/s, limited to what the disk type can draw.
fn estimate_power(kind: DiskKind, throughput_mb_s: f64) -> f64 {
    let (idle, per_mb_s, max) = match kind {
        DiskKind::SSD => (SSD_IDLE_W, SSD_W_PER_MB_S, SSD_MAX_W),
        DiskKind::HDD => (HDD_IDLE_W, HDD_W_PER_MB_S, HDD_MAX_W),
        _ => (UNKNOWN_IDLE_W, UNKNOWN_W_PER_MB_S, UNKNOWN_MAX_W),
    };
    (idle + throughput_mb_s * per_mb_s).min(max)
}

/// Returns a string label for the disk type.
fn disk_kind_label(kind: &sysinfo::Disk) -> &'static str {
    if kind.is_removable() {
        "Removable"
    } else {
        match kind.kind() {
            DiskKind::HDD => "HDD",
            DiskKind::SSD => "SSD",
            _ => "Unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_disk_draws_idle_power() {
        assert_eq!(estimate_power(DiskKind::SSD, 0.0), SSD_IDLE_W);
        assert_eq!(estimate_power(DiskKind::HDD, 0.0), HDD_IDLE_W);
    }

    #[test]
    fn power_grows_with_throughput_below_the_limit() {
        assert!((estimate_power(DiskKind::SSD, 100.0) - 1.55).abs() < 1e-9);
        assert!((estimate_power(DiskKind::HDD, 100.0) - 6.5).abs() < 1e-9);
    }

    #[test]
    fn fast_disks_are_limited_to_their_maximum_power() {
        assert_eq!(estimate_power(DiskKind::SSD, 2_000.0), SSD_MAX_W);
        assert_eq!(estimate_power(DiskKind::HDD, 1_000.0), HDD_MAX_W);
        assert_eq!(estimate_power(DiskKind::Unknown(-1), 2_000.0), UNKNOWN_MAX_W);
    }
}
