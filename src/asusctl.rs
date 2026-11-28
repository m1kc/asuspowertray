//! Wrapper around the `asusctl` CLI.
//!
//! Owns everything CLI specific: reading the profile state
//! (`asusctl profile get` / `list`), switching profiles
//! (`asusctl profile set -a` / `-b`) and setting the battery charge
//! limit (`asusctl -c`). Sysfs power-supply probing lives in
//! [`crate::power`].

use std::process::Command;

use crate::power::PowerSupply;

const ASUSCTL: &str = "asusctl";

fn asusctl(args: &[&str]) -> Result<String, String> {
	let out = Command::new(ASUSCTL)
		.args(args)
		.output()
		.map_err(|e| format!("failed to run {ASUSCTL}: {e}"))?;
	if out.status.success() {
		Ok(String::from_utf8_lossy(&out.stdout).into_owned())
	} else {
		Err(format!(
			"{ASUSCTL} {args:?} failed: {}",
			String::from_utf8_lossy(&out.stderr).trim()
		))
	}
}

fn parse_profiles(out: &str) -> impl Iterator<Item = String> {
	out.lines()
		.map(str::trim)
		.filter(|l| !l.is_empty())
		.map(String::from)
}

/// Pull `Product family:` / `Board name:` out of `asusctl info` output.
/// Missing lines come back as empty strings.
fn parse_info(out: &str) -> (String, String) {
	let mut product = String::new();
	let mut board = String::new();
	for line in out.lines().map(str::trim) {
		if let Some(v) = line.strip_prefix("Product family:") {
			product = v.trim().to_string();
		} else if let Some(v) = line.strip_prefix("Board name:") {
			board = v.trim().to_string();
		}
	}
	(product, board)
}

/// Pull the battery charge limit out of `asusctl battery info` output
/// (`Current battery charge limit: 80%`). `None` when absent or unreadable.
fn parse_charge_limit(out: &str) -> Option<u8> {
	out.lines()
		.map(str::trim)
		.find_map(|l| l.strip_prefix("Current battery charge limit:"))
		.and_then(|v| v.trim().strip_suffix('%'))
		.and_then(|v| v.trim().parse().ok())
		.filter(|v| *v <= 100)
}

/// Snapshot of the power-profile state: what `asusctl` reports, plus the
/// kernel's power-hardware view (see [`PowerState::refresh`]).
pub struct PowerState {
	/// AC-adapter status and battery throughput, straight from sysfs
	pub supply: PowerSupply,
	/// Currently effective profile
	pub active: String,
	/// Profile configured for AC power
	pub ac_profile: String,
	/// Profile configured for battery power
	pub bat_profile: String,
	/// Profiles `asusctl` supports
	pub available: Vec<String>,
	/// Battery charge limit in percent (`asusctl battery info`); `None`
	/// while unknown/unavailable
	pub charge_limit: Option<u8>,
	/// "Product family" from `asusctl info` (static, fetched once)
	pub product: String,
	/// "Board name" from `asusctl info` (static, fetched once)
	pub board: String,
	/// Last error, shown as a disabled menu entry
	pub error: Option<String>,
	/// Whether we already tried to fetch the static model info
	info_queried: bool,
}

impl PowerState {
	/// All fields blank; call `refresh()` to populate.
	pub fn empty() -> Self {
		Self {
			supply: PowerSupply::empty(),
			active: String::new(),
			ac_profile: String::new(),
			bat_profile: String::new(),
			available: Vec::new(),
			charge_limit: None,
			product: String::new(),
			board: String::new(),
			error: None,
			info_queried: false,
		}
	}

	/// Populate the profile state from `asusctl`: three lines of
	/// `Active profile:` / `AC profile` / `Battery profile`, plus the
	/// battery charge limit (`battery info`), `profile list` for the
	/// supported names, and the sysfs side.
	pub fn refresh(&mut self) {
		self.supply.refresh();

		// Machine identity is constant, so `asusctl info` only ever runs
		// once per process — no point re-spawning it on every tick.
		if !self.info_queried {
			self.info_queried = true;
			if let Ok(out) = asusctl(&["info"]) {
				(self.product, self.board) = parse_info(&out);
			}
		}

		match asusctl(&["profile", "get"]) {
			Ok(out) => {
				self.error = None;
				for line in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
					if let Some(p) = line.strip_prefix("Active profile:") {
						self.active = p.trim().to_string();
					} else if let Some(p) = line.strip_prefix("AC profile") {
						self.ac_profile = p.trim().to_string();
					} else if let Some(p) = line.strip_prefix("Battery profile") {
						self.bat_profile = p.trim().to_string();
					}
				}
			}
			Err(e) => self.error = Some(e),
		}

		match asusctl(&["battery", "info"]) {
			Ok(out) => self.charge_limit = parse_charge_limit(&out),
			// Drop the previous value so a dead/flapping daemon doesn't
			// leave us displaying a stale limit.
			Err(_) => self.charge_limit = None,
		}

		// Only query the supported list while we don't have it; profiles
		// don't change under a running kernel, and every unnecessary spawn
		// of `asusctl` is one more chance to freeze the menu behind a
		// wedged daemon.
		if self.available.is_empty()
			&& let Ok(out) = asusctl(&["profile", "list"]) {
				self.available = parse_profiles(&out).collect();
			}
	}

	/// Set the profile for the given power source:
	/// `asusctl profile set -a` on AC, `-b` on battery.
	pub fn set_profile(&mut self, profile: &str, on_ac: bool) {
		let flag = if on_ac { "-a" } else { "-b" };
		if let Err(e) = asusctl(&["profile", "set", flag, profile]) {
			self.error = Some(e);
			return;
		}
		self.refresh();
	}

	/// Set the battery charge limit: `asusctl -c <percent>` (e.g.
	/// `asusctl -c 80` stops charging at 80%). Valid range is 20..=100;
	/// anything `asusctl` rejects lands in [`PowerState::error`] like
	/// every other `asusctl` failure, and the limit read back by
	/// `refresh()` only ever comes from `asusctl battery info`.
	pub fn set_charge_limit(&mut self, percent: u8) {
		if let Err(e) = asusctl(&["-c", &percent.to_string()]) {
			self.error = Some(e);
			return;
		}
		self.refresh();
	}

	/// "ASUS TUF Gaming F16 (FX608JPR)"-style model string, or "" when
	/// `asusctl info` gave us nothing usable.
	pub fn model(&self) -> String {
		match (self.product.as_str(), self.board.as_str()) {
			("", "") => String::new(),
			("", board) => board.to_string(),
			(product, "") => product.to_string(),
			(product, board) => format!("{product} ({board})"),
		}
	}

	/// The profile *configured for* the given power source (not the
	/// currently-active one).
	pub fn configured_for(&self, on_ac: bool) -> &str {
		if on_ac {
			&self.ac_profile
		} else {
			&self.bat_profile
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn parse_info_picks_family_and_board() {
		let out = "Distro: ARCH\n\
Kernel version: 6.17\n\
CPU: something\n\
Product family: ASUS TUF Gaming F16\n\
Board name: FX608JPR\n";
		assert_eq!(parse_info(out), ("ASUS TUF Gaming F16".into(), "FX608JPR".into()));
	}

	#[test]
	fn parse_info_tolerates_missing_lines() {
		assert_eq!(parse_info("no useful lines here"), (String::new(), String::new()));
	}

	#[test]
	fn model_combines_family_and_board() {
		let mut state = PowerState::empty();
		assert_eq!(state.model(), "");
		state.product = "ASUS TUF Gaming F16".into();
		state.board = "FX608JPR".into();
		assert_eq!(state.model(), "ASUS TUF Gaming F16 (FX608JPR)");
		state.product = String::new();
		assert_eq!(state.model(), "FX608JPR");
	}

	#[test]
	fn parse_charge_limit_picks_the_percent_line() {
		assert_eq!(
			parse_charge_limit("Current battery charge limit: 80%"),
			Some(80)
		);
		assert_eq!(parse_charge_limit("no useful lines here"), None);
		assert_eq!(parse_charge_limit("Current battery charge limit:"), None);
		assert_eq!(parse_charge_limit("Current battery charge limit: 101%"), None);
	}

	#[test]
	fn configured_for_picks_the_right_source() {
		let mut state = PowerState::empty();
		state.ac_profile = "Performance".into();
		state.bat_profile = "Quiet".into();
		assert_eq!(state.configured_for(true), "Performance");
		assert_eq!(state.configured_for(false), "Quiet");
	}
}
