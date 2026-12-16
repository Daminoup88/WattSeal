use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
};

use common::types::{CPUData, EnergyUj, SensorData};

use super::{Sensor, SensorError};

/// Linux CPU energy sensor reading package and available subzone counters from powercap.
pub struct LinuxCPUSensor {
    package_energy: EnergyCounter,
    pp0_energy: Option<EnergyCounter>,
    pp1_energy: Option<EnergyCounter>,
    dram_energy: Option<EnergyCounter>,
}

impl LinuxCPUSensor {
    /// Creates a sensor for the first available package power zone.
    pub fn new() -> Result<Self, SensorError> {
        let package_path = find_package_zone()?;

        Ok(Self {
            package_energy: EnergyCounter::new(&package_path)?,
            pp0_energy: optional_subzone(&package_path, &["core", "pp0"])?,
            // Linux's Intel RAPL driver exposes PP1 as the "uncore" zone.
            pp1_energy: optional_subzone(&package_path, &["uncore", "gpu", "graphics", "pp1"])?,
            dram_energy: optional_subzone(&package_path, &["dram"])?,
        })
    }
}

impl Sensor for LinuxCPUSensor {
    fn read_full_data(&self) -> Result<SensorData, SensorError> {
        Ok(SensorData::CPU(CPUData {
            total_energy: self.package_energy.read_delta()?,
            pp0_energy: read_optional_delta(&self.pp0_energy)?,
            pp1_energy: read_optional_delta(&self.pp1_energy)?,
            dram_energy: read_optional_delta(&self.dram_energy)?,
            usage_percent: None,
        }))
    }
}

struct EnergyCounter {
    zone_path: PathBuf,
    max_energy_uj: u64,
    last_reading: Cell<Option<u64>>,
}

impl EnergyCounter {
    fn new(zone_path: &Path) -> Result<Self, SensorError> {
        let max_path = zone_path.join("max_energy_range_uj");
        let max_energy_uj = read_u64(&max_path, "RAPL max energy range")?;
        if max_energy_uj == 0 {
            return Err(SensorError::ReadError(format!(
                "Invalid zero RAPL max energy range at {}",
                max_path.display()
            )));
        }

        Ok(Self {
            zone_path: zone_path.to_path_buf(),
            max_energy_uj,
            last_reading: Cell::new(None),
        })
    }

    fn read_delta(&self) -> Result<Option<EnergyUj>, SensorError> {
        let energy_path = self.zone_path.join("energy_uj");
        let current_uj = read_u64(&energy_path, "RAPL energy")?;
        let delta_uj = energy_delta(current_uj, self.last_reading.get(), self.max_energy_uj);
        self.last_reading.set(Some(current_uj));
        Ok(delta_uj.map(EnergyUj::from_u64))
    }
}

fn find_package_zone() -> Result<PathBuf, SensorError> {
    let powercap_path = Path::new("/sys/class/powercap");
    let entries = fs::read_dir(powercap_path).map_err(|e| {
        SensorError::ReadError(format!(
            "Failed to read powercap zones at {}: {}",
            powercap_path.display(),
            e
        ))
    })?;

    for entry in entries {
        let path = entry
            .map_err(|e| SensorError::ReadError(format!("Failed to read powercap entry: {}", e)))?
            .path();

        if zone_name(&path).is_some_and(|name| name.starts_with("package")) {
            return Ok(path);
        }

        if path.is_dir() {
            let children = fs::read_dir(&path).map_err(|e| {
                SensorError::ReadError(format!("Failed to read powercap zones at {}: {}", path.display(), e))
            })?;
            for child in children {
                let child_path = child
                    .map_err(|e| SensorError::ReadError(format!("Failed to read powercap entry: {}", e)))?
                    .path();
                if zone_name(&child_path).is_some_and(|name| name.starts_with("package")) {
                    return Ok(child_path);
                }
            }
        }
    }

    Err(SensorError::NotSupported)
}

fn optional_subzone(package_path: &Path, names: &[&str]) -> Result<Option<EnergyCounter>, SensorError> {
    let entries = fs::read_dir(package_path).map_err(|e| {
        SensorError::ReadError(format!(
            "Failed to read powercap subzones at {}: {}",
            package_path.display(),
            e
        ))
    })?;

    for entry in entries {
        let path = entry
            .map_err(|e| SensorError::ReadError(format!("Failed to read powercap entry: {}", e)))?
            .path();
        if zone_name(&path).is_some_and(|name| names.contains(&name.as_str())) {
            return EnergyCounter::new(&path).map(Some);
        }
    }

    Ok(None)
}

fn zone_name(zone_path: &Path) -> Option<String> {
    fs::read_to_string(zone_path.join("name"))
        .ok()
        .map(|name| name.trim().to_ascii_lowercase())
}

fn read_optional_delta(counter: &Option<EnergyCounter>) -> Result<Option<EnergyUj>, SensorError> {
    counter
        .as_ref()
        .map(EnergyCounter::read_delta)
        .transpose()
        .map(Option::flatten)
}

fn read_u64(path: &Path, description: &str) -> Result<u64, SensorError> {
    fs::read_to_string(path)
        .map_err(|e| SensorError::ReadError(format!("Failed to read {} at {}: {}", description, path.display(), e)))?
        .trim()
        .parse::<u64>()
        .map_err(|e| SensorError::ReadError(format!("Failed to parse {} at {}: {}", description, path.display(), e)))
}

fn energy_delta(current: u64, previous: Option<u64>, max_range: u64) -> Option<u64> {
    previous.map(|previous| {
        if current >= previous {
            current - previous
        } else {
            max_range.saturating_sub(previous).saturating_add(current)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::energy_delta;

    #[test]
    fn energy_delta_is_unavailable_without_a_previous_sample() {
        assert_eq!(energy_delta(10, None, 100), None);
    }

    #[test]
    fn energy_delta_handles_counter_wraparound() {
        assert_eq!(energy_delta(5, Some(95), 100), Some(10));
    }

    #[test]
    fn energy_delta_handles_normal_increments() {
        assert_eq!(energy_delta(30, Some(10), 100), Some(20));
    }
}
