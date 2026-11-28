//! Probing of the kernel's power-supply interfaces: `/sys/class/power_supply`.
//!
//! Owns the power-supply snapshot (`PowerSupply`) and everything AC /
//! battery specific: AC-adapter detection and battery throughput. Pure
//! file reads, no process spawns. The NVIDIA GPU half of the snapshot
//! comes from [`crate::nvidia`].

use crate::nvidia;
use std::fs;
use std::path::Path;

const POWER_SUPPLY_PATH: &str = "/sys/class/power_supply";

/// What the kernel currently says about the power hardware.
pub struct PowerSupply {
	/// True if any node reports being online (AC adapter / USB-C source)
	pub on_ac: bool,
	/// Battery power throughput in watts, `None` if unavailable
	pub watts: Option<f64>,
	/// Battery `status` ("Discharging", "Charging", ...), empty if
	/// unavailable
	pub battery_status: String,
	/// True if any NVIDIA GPU reports runtime PM status "active" (i.e. is
	/// awake and draining the battery)
	pub gpu_awake: bool,
	/// True if any NVIDIA GPU is visible at all (whether or not awake);
	/// false on machines without one
	pub gpu_present: bool,
	/// NVIDIA GPU model name ("NVIDIA GeForce RTX 5070 Laptop GPU"),
	/// empty if none
	pub gpu_model: String,
}

impl PowerSupply {
	/// All fields blank/unknown; call `refresh()` to populate.
	pub fn empty() -> Self {
		Self {
			on_ac: false,
			watts: None,
			battery_status: String::new(),
			gpu_awake: false,
			gpu_present: false,
			gpu_model: String::new(),
		}
	}

	/// Re-read the sysfs state in place.
	pub fn refresh(&mut self) {
		self.on_ac = ac_connected();
		match battery_power() {
			Some((watts, status)) => {
				self.watts = Some(watts);
				self.battery_status = status;
			}
			None => {
				self.watts = None;
				self.battery_status.clear();
			}
		}
		let (gpu_present, gpu_awake) = nvidia::gpu_state();
		self.gpu_awake = gpu_awake;
		self.gpu_present = gpu_present;
		self.gpu_model = nvidia::gpu_model().unwrap_or_default();
	}
}

/// Plugged in? A machine can expose more than one node with an `online`
/// file (e.g. a USB-C power-source supply in addition to the AC adapter);
/// report on-AC if *any* of them claims to be online.
fn ac_connected() -> bool {
	fs::read_dir(POWER_SUPPLY_PATH)
		.iter_mut()
		.flatten()
		.flatten()
		.any(|entry| {
			fs::read_to_string(entry.path().join("online"))
				.map(|status| status.trim() == "1")
				.unwrap_or(false)
		})
}

/// Read the battery's live power throughput in watts.
///
/// Returns `(watts, direction)`, where `direction` is the battery's sysfs
/// `status` ("Discharging", "Charging", ...). Only battery nodes (names
/// starting with `BAT`) are considered; the first one is used, which is
/// fine for the single-battery machines this tool targets.
///
/// `power_now` (µW) is preferred; for charge-based supplies without it,
/// fall back to `current_now` × `voltage_now` (µA × µV). Returns `None` if
/// no usable battery node is found.
pub fn battery_power() -> Option<(f64, String)> {
	let dir = fs::read_dir(POWER_SUPPLY_PATH).ok()?;
	for entry in dir.flatten() {
		if !entry.file_name().to_string_lossy().starts_with("BAT") {
			continue;
		}
		let path = entry.path();
		let status = fs::read_to_string(path.join("status"))
			.ok()?
			.trim()
			.to_string();

		let micro_watts = match read_metric(&path, "power_now") {
			Some(v) => v,
			None => read_metric(&path, "current_now")? * read_metric(&path, "voltage_now")?,
		};
		return Some((micro_watts / 1_000_000.0, status));
	}
	None
}

/// Read a power_supply numeric attribute (µW / µA / µV depending on the
/// attribute); `None` if the attribute doesn't exist or doesn't parse.
fn read_metric(path: &Path, attribute: &str) -> Option<f64> {
	fs::read_to_string(path.join(attribute))
		.ok()
		.and_then(|v| v.trim().parse().ok())
}
