pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod network;
pub mod process;
pub mod ram;

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, SystemTime},
};

use battery::Manager;
use common::types::EnergyUj;
pub use common::{
    AllTimeData, ComputedSensorData, GPUData, ProcessData, SensorData, TotalData,
    types::{BatteryInfo, CpuInfo, DiskInfo, HardwareInfo, InitialInfo, MemoryInfo, ScreenInfo, SystemInfo},
};
pub use cpu::CPUSensor;
pub use disk::DiskSensor;
use display_info::DisplayInfo;
pub use gpu::{GPUSensor, GpuAdapter, get_gpu_adapters};
pub use network::NetworkSensor;
pub use ram::RamSensor;
use sysinfo::System;

use crate::sensors::process::{compute_processes_energy, get_measured_processes, sort_processes_by_energy};

/// Variant wrapper for all supported sensor types.
pub enum SensorType {
    CPU(CPUSensor),
    GPU(GPUSensor),
    RAM(RamSensor),
    Disk(DiskSensor),
    Network(NetworkSensor),
}

impl SensorType {
    /// Returns the sensor category/kind name.
    pub fn sensor_kind(&self) -> &'static str {
        match self {
            SensorType::CPU(_) => "CPU",
            SensorType::GPU(_) => "GPU",
            SensorType::RAM(_) => "RAM",
            SensorType::Disk(_) => "Disk",
            SensorType::Network(_) => "Network",
        }
    }
}

impl Sensor for SensorType {
    fn read_full_data(&self) -> Result<SensorData, SensorError> {
        match self {
            SensorType::CPU(sensor) => sensor.read_full_data(),
            SensorType::GPU(sensor) => sensor.read_full_data(),
            SensorType::RAM(sensor) => sensor.read_full_data(),
            SensorType::Disk(sensor) => sensor.read_full_data(),
            SensorType::Network(sensor) => sensor.read_full_data(),
        }
    }

    fn read_initial_info(&self) -> Result<InitialInfo, SensorError> {
        match self {
            SensorType::CPU(sensor) => sensor.read_initial_info(),
            SensorType::GPU(sensor) => sensor.read_initial_info(),
            SensorType::RAM(sensor) => sensor.read_initial_info(),
            SensorType::Disk(sensor) => sensor.read_initial_info(),
            SensorType::Network(_) => Err(SensorError::NotSupported),
        }
    }

    fn read_name(&self) -> Result<String, SensorError> {
        match self {
            SensorType::CPU(sensor) => sensor.read_name(),
            SensorType::GPU(sensor) => sensor.read_name(),
            SensorType::Disk(sensor) => sensor.read_name(),
            SensorType::Network(sensor) => sensor.read_name(),
            SensorType::RAM(_) => Err(SensorError::NotSupported),
        }
    }
}

/// Common interface for hardware sensors.
pub trait Sensor {
    /// Reads energy consumption since last call, usage, and throughput data.
    fn read_full_data(&self) -> Result<SensorData, SensorError>;
    /// Returns static hardware specs (model, capacity, etc.).
    fn read_initial_info(&self) -> Result<InitialInfo, SensorError> {
        Err(SensorError::NotSupported)
    }
    fn read_name(&self) -> Result<String, SensorError> {
        Err(SensorError::NotSupported)
    }
}

#[derive(Debug)]
pub enum SensorError {
    NotSupported,
    ReadError(String),
}

/// Aggregates readings from all sensors into a single timestamped event.
pub fn measure_sensors(
    sensors: &Vec<SensorType>,
    system: Rc<RefCell<System>>,
    since_last_update: Duration,
    process_limit: usize,
) -> Vec<SensorData> {
    let mut data: Vec<SensorData> = Vec::new();

    let mut integrated_gpu_energy: Option<EnergyUj> = None;
    let mut dram_energies: Vec<(usize, EnergyUj)> = Vec::new();
    let mut has_pp1_source = false;
    let mut integrated_gpu_indice: Option<usize> = None;
    let mut ram_index: Option<usize> = None;
    let mut gpu_indices: Vec<(usize, String)> = Vec::new();
    let mut cpu_package_measured = false;
    let mut estimated_cpu_indices: Vec<usize> = Vec::new();
    let mut package_power_gpu_indices: Vec<usize> = Vec::new();
    for sensor in sensors {
        if let SensorType::CPU(cpu_sensor) = sensor {
            cpu_package_measured |= cpu_sensor.measures_package_energy();
            if !cpu_sensor.measures_package_energy() {
                estimated_cpu_indices.push(data.len());
            }
        }
        let sensor_data = sensor.read_full_data();
        match sensor_data {
            Ok(mut d) => {
                if let (SensorType::GPU(gpu_sensor), SensorData::GPU(gpu_data)) = (sensor, &mut d) {
                    gpu_data.name = Some(gpu_sensor.name());
                }
                if let SensorData::CPU(ref mut cpu) = d {
                    if let Some(pp1) = cpu.pp1_energy.take() {
                        has_pp1_source = true;
                        if pp1 > 0.0 {
                            if let Some(ref mut total) = cpu.total_energy {
                                *total -= pp1;
                            }
                            integrated_gpu_energy = Some(pp1);
                        }
                    }
                    if let Some(dram) = cpu.dram_energy.take() {
                        if dram > 0.0 {
                            dram_energies.push((data.len(), dram));
                        }
                    }
                }

                // Track integrated GPUs for energy resolution.
                if let SensorType::GPU(gpu_sensor) = sensor {
                    if gpu_sensor.is_integrated() {
                        integrated_gpu_indice = Some(data.len());
                    }
                    if gpu_sensor.reports_cpu_package_power() {
                        package_power_gpu_indices.push(data.len());
                    }
                    gpu_indices.push((data.len(), gpu_sensor.name()));
                }

                if let SensorData::Ram(_) = d {
                    ram_index = Some(data.len());
                }

                data.push(d);
            }
            Err(e) => common::logging::log_component_error(
                sensor.sensor_kind(),
                &format!("Failed to read sensor data: {:?}", e),
            ),
        }
    }

    apply_dram_energy(&mut data, ram_index, &dram_energies);

    // GPUs whose reading is the whole CPU package are already covered by a measured CPU reading.
    let covered_gpu_indices: &[usize] = if cpu_package_measured {
        &package_power_gpu_indices
    } else {
        &[]
    };
    exclude_gpu_energy_covered_by_cpu(&mut data, covered_gpu_indices);

    // Without a measured CPU package, the GPU's package reading replaces the usage-based CPU
    // estimate instead of being added on top of it.
    let replaced_gpu_indices: Vec<usize> = if cpu_package_measured {
        Vec::new()
    } else {
        replace_estimated_cpu_with_package_gpu(&mut data, &estimated_cpu_indices, &package_power_gpu_indices)
    };

    // --- Integrated-GPU energy resolution ---
    // Priority 1: Real PP1 reading from MSR.
    if let Some(igpu_energy) = integrated_gpu_energy {
        let mut merged = false;
        // Try to merge into the tracked integrated GPU first
        if let Some(idx) = integrated_gpu_indice {
            if let Some(SensorData::GPU(gpu)) = data.get_mut(idx) {
                if gpu.total_energy.is_none() {
                    gpu.total_energy = Some(igpu_energy);
                    merged = true;
                }
            }
        }
        // Fallback to any GPU without energy reading
        if !merged {
            merged = data.iter_mut().any(|d| {
                if let SensorData::GPU(gpu) = d {
                    if gpu.total_energy.is_none() {
                        gpu.total_energy = Some(igpu_energy);
                        return true;
                    }
                }
                false
            });
        }
        if !merged {
            let igpu_name = sensors.iter().find_map(|s| {
                if let SensorType::GPU(gpu_sensor) = s {
                    if gpu_sensor.is_integrated() {
                        return Some(gpu_sensor.name());
                    }
                }
                None
            });
            data.push(SensorData::GPU(GPUData {
                total_energy: Some(igpu_energy),
                usage_percent: None,
                vram_usage_percent: None,
                name: igpu_name,
            }));
        }
    }

    // Priority 2: Estimate all GPU energy from usage when unavailable including integrated GPUs.
    for (idx, name) in &gpu_indices {
        // Its energy is already part of the CPU package; estimating it would count it again.
        if covered_gpu_indices.contains(idx) || replaced_gpu_indices.contains(idx) {
            continue;
        }
        // Skip the integrated GPU if it has a PP1 source (already accounted for).
        if let Some(igpu_idx) = integrated_gpu_indice {
            if *idx == igpu_idx && has_pp1_source {
                continue;
            }
        }
        if let Some(SensorData::GPU(gpu)) = data.get_mut(*idx) {
            if gpu.total_energy.is_none() {
                if let Some(usage) = gpu.usage_percent {
                    gpu.total_energy = Some(gpu::estimation::estimate_energy(name, usage, since_last_update));
                }
            }
        }
    }

    if process_limit > 0 {
        let proc_gpu_usage = get_process_gpu_usage(sensors);
        let measured_processes = get_measured_processes(system, proc_gpu_usage);
        data.push(SensorData::Process(measured_processes));
    }

    return data;
}

/// Clears the energy of GPUs whose reading duplicates the measured CPU package energy.
fn exclude_gpu_energy_covered_by_cpu(data: &mut [SensorData], gpu_indices: &[usize]) {
    for idx in gpu_indices {
        if let Some(SensorData::GPU(gpu)) = data.get_mut(*idx) {
            gpu.total_energy = None;
        }
    }
}

/// When the CPU energy is only estimated, uses the energy of a GPU that reports the whole CPU
/// package as the CPU energy, and clears it from the GPU so it is not counted twice.
/// Returns the indices of the GPUs whose energy was moved. Leaves everything untouched when the
/// GPU has no positive reading.
fn replace_estimated_cpu_with_package_gpu(
    data: &mut [SensorData],
    cpu_indices: &[usize],
    gpu_indices: &[usize],
) -> Vec<usize> {
    let mut moved = Vec::new();
    let (Some(&cpu_idx), Some(&gpu_idx)) = (cpu_indices.first(), gpu_indices.first()) else {
        return moved;
    };
    let package = match data.get(gpu_idx) {
        Some(SensorData::GPU(gpu)) => gpu.total_energy.filter(|e| *e > EnergyUj::from_u64(0)),
        _ => None,
    };
    let Some(package) = package else {
        return moved;
    };
    if let Some(SensorData::CPU(cpu)) = data.get_mut(cpu_idx) {
        cpu.total_energy = Some(package);
    } else {
        return moved;
    }
    if let Some(SensorData::GPU(gpu)) = data.get_mut(gpu_idx) {
        gpu.total_energy = None;
    }
    moved.push(gpu_idx);
    moved
}

fn apply_dram_energy(data: &mut [SensorData], ram_index: Option<usize>, dram_energies: &[(usize, EnergyUj)]) {
    if dram_energies.is_empty() {
        return;
    }

    let Some(ram_index) = ram_index else {
        return;
    };
    let Some(SensorData::Ram(ram)) = data.get_mut(ram_index) else {
        return;
    };

    let dram_total = dram_energies
        .iter()
        .fold(EnergyUj::from_u64(0), |mut total, (_, energy)| {
            total += *energy;
            total
        });
    ram.total_energy.replace(dram_total);

    for (cpu_indice, dram) in dram_energies {
        if let Some(SensorData::CPU(cpu)) = data.get_mut(*cpu_indice) {
            if let Some(total) = cpu.total_energy.as_mut() {
                *total -= *dram;
            }
        }
    }
}

pub fn compute_sensors(sensors_data: &Vec<SensorData>, process_limit: usize) -> Vec<ComputedSensorData> {
    let mut data: Vec<ComputedSensorData> = Vec::new();
    let (mut cpu_energy, mut cpu_usage, mut nb_cpus) = (EnergyUj::from_u64(0), 0.0, 0);
    let (mut gpu_energy, mut gpu_usage, mut nb_gpus) = (EnergyUj::from_u64(0), 0.0, 0);

    let mut total_energy = EnergyUj::from_u64(0);
    let mut process_index = None;

    for sensor_data in sensors_data.iter() {
        if let Some(energy) = sensor_data.total_energy() {
            total_energy += energy;

            if let SensorData::CPU(cpu) = &sensor_data {
                cpu_energy += energy;
                cpu_usage += cpu.usage_percent.unwrap_or(0.0);
                nb_cpus += 1;
            }

            if let SensorData::GPU(gpu) = &sensor_data {
                gpu_energy += energy;
                gpu_usage += gpu.usage_percent.unwrap_or(0.0);
                nb_gpus += 1;
            }
        }
        if let SensorData::Process(_) = sensor_data {
            process_index = Some(data.len());
            continue;
        }
        data.push(sensor_data.clone().into());
    }

    data.push(ComputedSensorData::Total(TotalData { total_energy }));

    cpu_usage /= nb_cpus.max(1) as f64;
    gpu_usage /= nb_gpus.max(1) as f64;

    if process_limit > 0 {
        let computed_process_data = compute_processes_energy(
            process_index
                .and_then(|idx| {
                    if let SensorData::Process(measured_processes) = &sensors_data[idx] {
                        Some(measured_processes.to_vec())
                    } else {
                        None
                    }
                })
                .unwrap_or_default(),
            cpu_energy,
            cpu_usage,
            gpu_energy,
            gpu_usage,
            total_energy,
        );
        let process_list = sort_processes_by_energy(computed_process_data)
            .into_iter()
            .take(process_limit)
            .collect();
        data.push(ComputedSensorData::Process(process_list));
    }

    return data;
}

pub fn get_process_gpu_usage(sensors: &Vec<SensorType>) -> HashMap<u32, f64> {
    let time = SystemTime::now();
    let mut proc_gpu_usage = HashMap::new();

    for sensor in sensors {
        match sensor {
            SensorType::GPU(gpu_sensor) => {
                if let Ok(gpu_process_usage) = gpu_sensor.get_process_gpu_usage(
                    time.duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                ) {
                    proc_gpu_usage.extend(gpu_process_usage);
                }
            }
            _ => {}
        }
    }

    proc_gpu_usage
}

/// Collects hardware info (names + initial specs) from all sensors.
pub fn gather_hardware_info(sensors: &[SensorType]) -> HardwareInfo {
    let mut sensors_info: Vec<InitialInfo> = Vec::new();

    for sensor in sensors {
        match sensor.read_name() {
            Ok(name) => {
                crate::clog!("✓ Added sensor {}: {}", sensor.sensor_kind(), name)
            }
            Err(SensorError::NotSupported) => {}
            Err(e) => crate::clog!("✗ Failed to read sensor name for {}: {:?}", sensor.sensor_kind(), e),
        }

        match sensor.read_initial_info() {
            Ok(info) => sensors_info.push(info),
            Err(SensorError::NotSupported) => {}
            Err(e) => crate::clog!(
                "✗ Failed to read initial info for sensor {}: {:?}",
                sensor.sensor_kind(),
                e
            ),
        }
    }

    // System information
    let os_name = format!(
        "{} {}",
        System::name().unwrap_or_default(),
        System::os_version().unwrap_or_default()
    );
    let hostname = System::host_name().unwrap_or_default();

    let system_info = SystemInfo {
        os: os_name,
        hostname,
        is_virtual_machine: false,
    };
    sensors_info.push(InitialInfo::System(system_info));

    // Display info
    let display_info = DisplayInfo::all().unwrap_or_default();
    let mut display_names = Vec::new();
    let mut screen_info = Vec::new();
    for display_info in display_info {
        let resolution = format!("{}x{}", display_info.width, display_info.height);
        let friendly_name = display_info.friendly_name.clone();
        display_names.push(friendly_name.clone());
        screen_info.push(ScreenInfo {
            model: friendly_name,
            resolution: resolution,
            refresh_rate_hz: display_info.frequency as u32,
            is_primary: display_info.is_primary,
        });
    }
    crate::clog!(
        "✓ Added {} display(s): [{}]",
        screen_info.len(),
        display_names.join(", ")
    );
    sensors_info.push(InitialInfo::Displays(screen_info));

    // Battery info
    let battery_info = BatteryInfo {
        present: false,
        name: None,
        design_capacity_wh: None,
        full_charge_capacity_wh: None,
        cycle_count: None,
    };

    let mut battery_names: Vec<String> = Vec::new();
    let battery_info = match Manager::new() {
        Ok(manager) => match manager.batteries() {
            Ok(mut batteries) => {
                if let Some(Ok(battery)) = batteries.next() {
                    let battery_name = battery.vendor().map(|v| v.to_string());
                    if let Some(ref name) = battery_name {
                        battery_names.push(name.clone());
                    }
                    BatteryInfo {
                        present: true,
                        name: battery_name,
                        design_capacity_wh: Some(
                            battery.energy_full_design().get::<battery::units::energy::watt_hour>(),
                        ),
                        full_charge_capacity_wh: Some(battery.energy_full().get::<battery::units::energy::watt_hour>()),
                        cycle_count: battery.cycle_count(),
                    }
                } else {
                    battery_info
                }
            }
            Err(e) => {
                crate::clog!("✗ Failed to read battery info: {:?}", e);
                battery_info
            }
        },
        Err(e) => {
            crate::clog!("✗ Failed to initialize battery manager: {:?}", e);
            battery_info
        }
    };
    crate::clog!(
        "✓ Added battery info: present={}, name(s)=[{}], design_capacity={:?}Wh, full_charge_capacity={:?}Wh, cycle_count={:?}",
        battery_info.present,
        battery_names.join(", "),
        battery_info.design_capacity_wh,
        battery_info.full_charge_capacity_wh,
        battery_info.cycle_count
    );
    sensors_info.push(InitialInfo::Battery(battery_info));
    sensors_info.into()
}

#[cfg(test)]
mod tests {
    use common::{
        ComputedSensorData,
        types::{CPUData, EnergyUj, GPUData, RamData, SensorData},
    };

    use super::{
        apply_dram_energy, compute_sensors, exclude_gpu_energy_covered_by_cpu, replace_estimated_cpu_with_package_gpu,
    };

    #[test]
    fn process_limit_zero_omits_process_metric() {
        let data = compute_sensors(&Vec::new(), 0);

        assert!(
            data.iter()
                .all(|sensor| !matches!(sensor, ComputedSensorData::Process(_)))
        );
    }

    fn gpu(name: &str, watts: u64) -> SensorData {
        SensorData::GPU(GPUData {
            total_energy: Some(EnergyUj::from_u64(watts * 1_000_000)),
            usage_percent: Some(0.0),
            vram_usage_percent: None,
            name: Some(name.to_string()),
        })
    }

    #[test]
    fn integrated_gpu_covered_by_cpu_package_is_not_counted_twice() {
        // Values from #213: CPU package 28.9 W, RX 6950 XT 298.7 W, iGPU 28.5 W (package power).
        let mut data = vec![
            SensorData::CPU(CPUData {
                total_energy: Some(EnergyUj::from_u64(28_900_000)),
                pp0_energy: None,
                pp1_energy: None,
                dram_energy: None,
                usage_percent: Some(10.0),
            }),
            SensorData::GPU(GPUData {
                total_energy: Some(EnergyUj::from_u64(298_700_000)),
                usage_percent: Some(90.0),
                vram_usage_percent: None,
                name: Some("AMD Radeon RX 6950 XT (0)".to_string()),
            }),
            SensorData::GPU(GPUData {
                total_energy: Some(EnergyUj::from_u64(28_500_000)),
                usage_percent: Some(0.0),
                vram_usage_percent: None,
                name: Some("AMD Radeon(TM) Graphics (0)".to_string()),
            }),
        ];

        exclude_gpu_energy_covered_by_cpu(&mut data, &[2]);

        let total = compute_sensors(&data, 0)
            .into_iter()
            .find_map(|d| match d {
                ComputedSensorData::Total(total) => Some(total.total_energy),
                _ => None,
            })
            .unwrap();
        assert_eq!(total, EnergyUj::from_u64(327_600_000));
        let SensorData::GPU(igpu) = &data[2] else {
            panic!("expected GPU data");
        };
        assert_eq!(igpu.total_energy, None);
    }

    #[test]
    fn no_covered_gpu_leaves_all_gpu_energy() {
        let mut data = vec![gpu("A", 10), gpu("B", 20)];

        exclude_gpu_energy_covered_by_cpu(&mut data, &[]);

        let energies: Vec<_> = data
            .iter()
            .map(|d| match d {
                SensorData::GPU(gpu) => gpu.total_energy,
                _ => None,
            })
            .collect();
        assert_eq!(
            energies,
            [
                Some(EnergyUj::from_u64(10_000_000)),
                Some(EnergyUj::from_u64(20_000_000))
            ]
        );
    }

    fn cpu_with(energy: u64) -> SensorData {
        SensorData::CPU(CPUData {
            total_energy: Some(EnergyUj::from_u64(energy)),
            pp0_energy: None,
            pp1_energy: None,
            dram_energy: None,
            usage_percent: Some(5.0),
        })
    }

    fn total_of(data: &[SensorData]) -> EnergyUj {
        compute_sensors(&data.to_vec(), 0)
            .into_iter()
            .find_map(|d| match d {
                ComputedSensorData::Total(total) => Some(total.total_energy),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn estimated_cpu_is_replaced_by_the_package_gpu_reading() {
        // Values from the #215 test: estimated CPU 24.5 W, iGPU (package) 17.7 W.
        let mut data = vec![cpu_with(24_500_000), gpu("AMD Radeon(TM) Graphics (0)", 0)];
        if let SensorData::GPU(g) = &mut data[1] {
            g.total_energy = Some(EnergyUj::from_u64(17_700_000));
        }

        let moved = replace_estimated_cpu_with_package_gpu(&mut data, &[0], &[1]);

        assert_eq!(moved, [1]);
        assert_eq!(total_of(&data), EnergyUj::from_u64(17_700_000));
        let SensorData::GPU(igpu) = &data[1] else {
            panic!("expected GPU data");
        };
        assert_eq!(igpu.total_energy, None);
    }

    #[test]
    fn estimated_cpu_is_kept_when_the_package_gpu_has_no_reading() {
        let mut data = vec![cpu_with(24_500_000), gpu("AMD Radeon(TM) Graphics (0)", 0)];

        let moved = replace_estimated_cpu_with_package_gpu(&mut data, &[0], &[1]);

        assert!(moved.is_empty());
        assert_eq!(total_of(&data), EnergyUj::from_u64(24_500_000));
    }

    #[test]
    fn dram_energy_is_moved_from_cpu_package_total_to_ram() {
        let mut data = vec![
            SensorData::CPU(CPUData {
                total_energy: Some(EnergyUj::from_u64(100)),
                pp0_energy: None,
                pp1_energy: None,
                dram_energy: None,
                usage_percent: None,
            }),
            SensorData::Ram(RamData {
                total_energy: None,
                usage_percent: None,
            }),
        ];

        apply_dram_energy(&mut data, Some(1), &[(0, EnergyUj::from_u64(20))]);

        let SensorData::CPU(cpu) = &data[0] else {
            panic!("expected CPU data");
        };
        let SensorData::Ram(ram) = &data[1] else {
            panic!("expected RAM data");
        };
        assert_eq!(cpu.total_energy, Some(EnergyUj::from_u64(80)));
        assert_eq!(ram.total_energy, Some(EnergyUj::from_u64(20)));
    }
}
