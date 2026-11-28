//! Probing of the NVIDIA dGPU's runtime-power state, via the driver's
//! procfs index into PCI sysfs: `/proc/driver/nvidia/gpus` for the GPU
//! list and model name, PCI `/sys` for the runtime-PM status.
//!
//! Pure file reads, no process spawns — notably, asking NVML
//! (`nvidia-smi`) instead would yank the GPU out of runtime-D3 just by
//! asking.

use std::fs;
use std::path::Path;

/// PCI bus addresses of NVIDIA GPUs (pure procfs indexes into PCI sysfs)
const NVIDIA_GPUS_PATH: &str = "/proc/driver/nvidia/gpus";

/// `(present, awake)` for the NVIDIA GPU(s).
///
/// `awake` means any GPU reports PCI runtime PM status "active" (i.e. it
/// is awake and draining the battery); `present` is merely "at least one
/// GPU is visible", whether or not awake — the two are reported
/// separately so the tray can distinguish "no NVIDIA dGPU" (say nothing)
/// from "dGPU asleep" (fair to say it's not draining anything).
///
/// Reads only `/proc`/`/sys` — NVML would wake the GPU just by asking.
pub fn gpu_state() -> (bool, bool) {
	let mut present = false;
	let mut awake = false;
	if let Ok(gpus) = fs::read_dir(NVIDIA_GPUS_PATH) {
		for gpu in gpus.flatten() {
			present = true;
			if fs::read_to_string(
				Path::new("/sys/bus/pci/devices")
					.join(gpu.file_name())
					.join("power/runtime_status"),
			)
			.ok()
			.is_some_and(|status| status.trim() == "active")
			{
				awake = true;
			}
		}
	}
	(present, awake)
}

/// NVIDIA GPU model name, from the procfs `information` file the driver
/// exports next to the runtime state (`Model: NVIDIA GeForce ...`).
///
/// Static for the hardware, but re-read on every refresh anyway — it's a
/// few-hundred-byte procfs file, and skipping the one-shot flag keeps this
/// module free of "did we already look" state. Reads only `/proc` — same
/// refrigerator-light courtesy as `gpu_state`: `nvidia-smi` would wake the
/// GPU just to ask its name. `None` when it can't be read.
pub fn gpu_model() -> Option<String> {
	let gpus = fs::read_dir(NVIDIA_GPUS_PATH).ok()?;
	gpus.flatten().find_map(|gpu| {
		let path = Path::new(NVIDIA_GPUS_PATH).join(gpu.file_name()).join("information");
		parse_gpu_model(&fs::read_to_string(path).ok()?)
	})
}

/// Pull the value of the `Model:` line out of a GPU `information` file.
fn parse_gpu_model(info: &str) -> Option<String> {
	info.lines()
		.map(str::trim)
		.find_map(|l| l.strip_prefix("Model:"))
		.map(str::trim)
		.filter(|v| !v.is_empty())
		.map(String::from)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn gpu_model_parses_from_information_file() {
		let info = "Model: \t\t NVIDIA GeForce RTX 5070 Laptop GPU\nIRQ: 16\n";
		assert_eq!(
			parse_gpu_model(info),
			Some("NVIDIA GeForce RTX 5070 Laptop GPU".to_string())
		);
		assert_eq!(parse_gpu_model("IRQ: 16\n"), None);
		assert_eq!(parse_gpu_model("Model:\t\n"), None);
	}
}
