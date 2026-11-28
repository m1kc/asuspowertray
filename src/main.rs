mod asusctl;
mod nvidia;
mod power;

use std::process::{Command, Stdio};
use std::time::Duration;

use ksni::TrayMethods;
use ksni::menu::*;

use asusctl::PowerState;

struct AsusPowerTray {
	state: PowerState,
}

impl AsusPowerTray {
	/// Fire while the battery is footing the GPU's bill; the regular icon
	/// otherwise (including on AC, where the premise "your battery is
	/// being drained by a dev job" is void).
	fn current_icon(&self) -> &str {
		if !self.state.supply.on_ac && self.state.supply.gpu_awake {
			ICON_FIRE
		} else {
			ICON
		}
	}

	fn refresh(&mut self) {
		self.state.refresh();
	}

	/// Show a plain About dialog with whatever dialog tool the desktop
	/// offers: zenity (GTK), kdialog (KDE), notify-send as the last
	/// resort — one of them is virtually always present. Spawned, not
	/// waited on: the menu stays responsive (ksni menus hate being
	/// blocked) and the dialog can outlive the click.
	fn show_about(&self) {
		let text = format!(
			"asuspowertray {}\n\
			 Tray power-profile control for ASUS laptops with asusctl.",
			env!("CARGO_PKG_VERSION")
		);
		let spawn_one = |program: &str, args: &[&str]| {
			Command::new(program)
				.args(args)
				.stdout(Stdio::null())
				.stderr(Stdio::null())
				.spawn()
				.is_ok()
		};
		let _ = spawn_one("zenity", &["--info", &format!("--text={text}")])
			|| spawn_one("kdialog", &["--msgbox", &text])
			|| spawn_one(
				"notify-send",
				&["asuspowertray", &text.replace('\n', "  —  ")],
			);
	}

	fn set_profile(&mut self, profile: &str, on_ac: bool) {
		self.state.set_profile(profile, on_ac);
	}

	/// Set the battery charge limit (`asusctl -c`), mirroring
	/// [`AsusPowerTray::set_profile`]: the value in effect afterwards is
	/// whatever `refresh()` reads back from `asusctl battery info`, and
	/// a rejected call lands in the shared "Warning: …" menu item.
	fn set_charge_limit(&mut self, percent: u8) {
		self.state.set_charge_limit(percent);
	}

	/// "AC · 23.4 W" / "BAT · 14.9 W" — the power source plus the battery's
	/// live throughput (charge rate on AC, discharge rate on battery).
	fn source_text(&self) -> String {
		let source = if self.state.supply.on_ac { "AC" } else { "BAT" };
		match self.state.supply.watts {
			Some(watts) => format!("{source} · {watts:.1} W"),
			None => source.to_string(),
		}
	}

	/// "14.9 W (Discharging)"-style line for tooltip/menu, with fallbacks
	/// when the kernel doesn't give us usable numbers.
	fn rate_text(&self) -> String {
		match self.state.supply.watts {
			Some(watts) if !self.state.supply.battery_status.is_empty() => {
				format!("{watts:.1} W ({})", self.state.supply.battery_status)
			}
			Some(watts) => format!("{watts:.1} W"),
			None => "n/a".to_string(),
		}
	}

	/// "awake"/"asleep" for the GPU state line, or `None` on machines
	/// without an NVIDIA dGPU (where the line would be noise).
	fn gpu_state_text(&self) -> Option<&'static str> {
		if !self.state.supply.gpu_present {
			None
		} else if self.state.supply.gpu_awake {
			Some("awake")
		} else {
			Some("asleep")
		}
	}

	/// The dGPU's model name (`nvidia_gpu_model`), empty when there's none.
	fn gpu_model_text(&self) -> Option<&str> {
		let model = &self.state.supply.gpu_model;
		(!model.is_empty()).then_some(model.as_str())
	}
}

/// Our own icon (an ROG "eye" artwork, installed into the hicolor icon theme
/// by `make install`, see the Makefile).
const ICON: &str = env!("CARGO_PKG_NAME");

/// Fire icon, meaning "on battery AND the dGPU is awake". Same artwork
/// source as the emoji, installed alongside the regular icon.
const ICON_FIRE: &str = concat!(env!("CARGO_PKG_NAME"), "-fire");

impl ksni::Tray for AsusPowerTray {
	fn id(&self) -> String {
		env!("CARGO_PKG_NAME").into()
	}

	fn icon_name(&self) -> String {
		self.current_icon().into()
	}

	fn title(&self) -> String {
		format!("ASUS: {} ({})", self.state.active, self.source_text())
	}

	fn tool_tip(&self) -> ksni::ToolTip {
		let mut lines = Vec::new();
		let model = self.state.model();
		if !model.is_empty() {
			lines.push(model);
		}
		lines.extend([
			format!("Now: {}", self.rate_text()),
			format!("Active: {}", self.state.active),
		]);
		if let Some(model) = self.gpu_model_text() {
			lines.push(format!("dGPU: {model}"));
		}
		if let Some(state) = self.gpu_state_text() {
			lines.push(format!("GPU state: {state}"));
		}
		lines.extend([
			format!("AC: {}", self.state.ac_profile),
			format!("Battery: {}", self.state.bat_profile),
		]);
		if let Some(limit) = self.state.charge_limit {
			lines.push(format!("Charge limit: {limit}%"));
		}
		ksni::ToolTip {
			icon_name: self.icon_name(),
			title: self.title(),
			description: lines.join("\n"),
			..Default::default()
		}
	}

	fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
		let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();

		if let Some(err) = &self.state.error {
			items.push(
				StandardItem {
					label: format!("Warning: {err}"),
					icon_name: "dialog-warning-symbolic".into(),
					enabled: false,
					..Default::default()
				}
				.into(),
			);
		}

		let model = self.state.model();
		if !model.is_empty() {
			items.push(
				StandardItem {
					label: model,
					// "computer" rather than our brand raster: symbolic,
					// near-universal across themes (Adwaita lacks
					// laptop-symbolic; the eye belongs in the tray slot).
					icon_name: "computer-symbolic".into(),
					enabled: false,
					..Default::default()
				}
				.into(),
			);
		}

		items.push(MenuItem::Separator);

		items.extend([
			MenuItem::Standard(
				StandardItem {
					label: format!("Active platform profile: {}", self.state.active),
					icon_name: profile_icon(&self.state.active).into(),
					enabled: false,
					..Default::default()
				},
			),
		]);

		// Both power sources are always configurable, regardless of whether
		// we're currently on AC or battery.
		items.push(Self::set_source_submenu(
			self,
			"AC profile",
			"ac-adapter-symbolic",
			true,
		));
		items.push(Self::set_source_submenu(
			self,
			"Battery profile",
			"battery-full-symbolic",
			false,
		));

		items.push(MenuItem::Separator);

		items.extend([
			MenuItem::Standard(
				StandardItem {
					label: format!("Power source: {}", self.source_text()),
					icon_name: if self.state.supply.on_ac {
						"ac-adapter-symbolic"
					} else {
						"battery-full-symbolic"
					}
					.into(),
					enabled: false,
					..Default::default()
				},
			),
		]);

		// The charge limit is a setting like the profiles, not a status
		// readout, so it lives with them — the label carries the current
		// value, so it reads as a status line without opening anything.
		items.push(Self::charge_limit_submenu(self));

		// The dGPU gets its own two-line section: what it is, then how
		// it's feeling.
		if self.state.supply.gpu_present {
			items.push(MenuItem::Separator);
			if let Some(state) = self.gpu_state_text() {
				items.push(
					StandardItem {
						label: format!("dGPU state: {state}"),
						icon_name: gpu_state_icon(self.state.supply.gpu_awake).into(),
						enabled: false,
						..Default::default()
					}
					.into(),
				);
			}
			if let Some(model) = self.gpu_model_text() {
				items.push(
					StandardItem {
						label: model.to_string(),
						// Static identity; the state line above carries the
						// dynamic awake/asleep glyph.
						icon_name: "video-display-symbolic".into(),
						enabled: false,
						..Default::default()
					}
					.into(),
				);
			}
		}

		items.push(MenuItem::Separator);
		items.push(
			StandardItem {
				label: "Refresh".into(),
				icon_name: "view-refresh-symbolic".into(),
				activate: Box::new(|this: &mut Self| this.refresh()),
				..Default::default()
			}
			.into(),
		);
		items.push(
			StandardItem {
				label: "About asuspowertray".into(),
				icon_name: "help-about-symbolic".into(),
				activate: Box::new(|this: &mut Self| this.show_about()),
				..Default::default()
			}
			.into(),
		);
		items.push(
			StandardItem {
				label: "Quit".into(),
				icon_name: "application-exit-symbolic".into(),
				activate: Box::new(|_this: &mut Self| std::process::exit(0)),
				..Default::default()
			}
			.into(),
		);

		items
	}
}

impl AsusPowerTray {
	/// Build the per-power-source submenu listing all available profiles
	/// as a radio group; the selected slot marks the currently set profile.
	/// The submenu label carries the current profile too, so the top level
	/// reads "AC profile: Performance" without opening anything.
	/// (Both profile fields may be empty briefly while `asusd` is down;
	/// the trailing "invisible" separator is harmless there.)
	fn set_source_submenu(&self, title: &str, icon: &str, on_ac: bool) -> MenuItem<Self> {
		let current = self.state.configured_for(on_ac).to_string();
		let selected = self
			.state
			.available
			.iter()
			.position(|p| *p == current)
			.unwrap_or(0);

		let options: Vec<RadioItem> = self
			.state
			.available
			.iter()
			.map(|profile| RadioItem {
				label: profile.clone(),
				icon_name: profile_icon(profile).into(),
				..Default::default()
			})
			.collect();

		SubMenu {
			label: format!("{title}: {current}"),
			icon_name: icon.into(),
			submenu: vec![
				RadioGroup {
					selected,
					select: Box::new(move |this: &mut Self, index: usize| {
						if let Some(profile) = this.state.available.get(index).cloned() {
							this.set_profile(&profile, on_ac);
						}
					}),
					options,
				}
				.into(),
			],
			..Default::default()
		}
		.into()
	}

	/// Build the "Battery charge limit: ⟨current⟩" submenu: a radio
	/// group of the battery-health presets (see
	/// [`CHARGE_LIMIT_PRESETS`]), with the live limit spliced in as an
	/// extra option when it isn't a preset (e.g. set via `asusctl -c`),
	/// so the dot always sits on what `asusctl` reports — never on what
	/// a click requested. With the limit unknown (`asusd` down) nothing
	/// is dotted, but the presets stay selectable: a failed read
	/// doesn't have to mean a failed write, and if it does, the error
	/// surfaces in the shared "Warning: …" item like everywhere else.
	fn charge_limit_submenu(&self) -> MenuItem<Self> {
		let current = self.state.charge_limit;
		let (values, selected) = charge_limit_group(current);
		let options: Vec<RadioItem> = values
			.iter()
			.map(|&limit| RadioItem {
				label: charge_limit_label(limit),
				..Default::default()
			})
			.collect();

		SubMenu {
			label: match current {
				Some(limit) => format!("Battery charge limit: {limit}%"),
				None => "Battery charge limit: unknown".into(),
			},
			icon_name: "battery-full-charged-symbolic".into(),
			submenu: vec![
				RadioGroup {
					selected,
					select: Box::new(move |this: &mut Self, index: usize| {
						if let Some(&limit) = values.get(index) {
							this.set_charge_limit(limit);
						}
					}),
					options,
				}
				.into(),
			],
			..Default::default()
		}
		.into()
	}
}

/// Icon theme name for a profile label, by fuzzy match — the common ASUS /
/// `asusctl` profiles map onto the `power-profile-*-symbolic` set that
/// panels that render menu icons can resolve from the theme. `None` → empty
/// string, i.e. no icon (custom profile names get none gracefully).
fn profile_icon(profile: &str) -> &str {
	let name = profile.trim().to_lowercase();
	if ["quiet", "whisper", "silent", "battery saver", "power-saver"]
		.iter()
		.any(|s| name.contains(s))
	{
		"power-profile-power-saver-symbolic"
	} else if name.contains("balanced") || name.contains("standard") {
		"power-profile-balanced-symbolic"
	} else if name.contains("performance") || name.contains("turbo") {
		"power-profile-performance-symbolic"
	} else {
		""
	}
}

/// Icon for the dGPU state line, by awake/asleep — moon or sun, same
/// weather family so the pair reads as a coherent toggle, not two random
/// glyphs. (Asleep = snoozing, awake = up and billing your battery.)
fn gpu_state_icon(awake: bool) -> &'static str {
	if awake {
		"weather-clear-symbolic"
	} else {
		"weather-clear-night-symbolic"
	}
}

/// Charge-limit presets offered in the menu's radio group: the whole
/// 50..=100 range in 5% steps, with the classic ASUS "battery health"
/// trio (60 = maximum lifespan, 80 = balanced, 100 = full capacity)
/// keeping its place in the ladder. The rest of the 20..=100 range
/// stays reachable through `asusctl -c`; a non-preset limit in force
/// gets its own option in the group anyway (see
/// [`charge_limit_group`]), so it remains adjustable from the menu too.
const CHARGE_LIMIT_PRESETS: [u8; 11] = [50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100];

/// Radio-group contents for the charge limit: the presets, plus the
/// currently-set limit spliced in (sorted) when it isn't one of them, so
/// the dot can always sit on what `asusctl` actually reports. An
/// unknown or out-of-`asusctl`-range limit gets no option of its own;
/// the returned index is then past the last option, which ksni renders
/// as no dot at all.
fn charge_limit_group(current: Option<u8>) -> (Vec<u8>, usize) {
	let mut values = CHARGE_LIMIT_PRESETS.to_vec();
	if let Some(limit) = current.filter(|l| (20..=100).contains(l)) {
		if !values.contains(&limit) {
			values.push(limit);
			values.sort_unstable();
		}
	}
	let selected = current
		.and_then(|limit| values.iter().position(|&v| v == limit))
		.unwrap_or(usize::MAX);
	(values, selected)
}

/// Label for one charge-limit radio option — plain "80%", or "82%
/// (custom)" when the value is only in the list because it's currently
/// set to something other than a preset.
fn charge_limit_label(limit: u8) -> String {
	if CHARGE_LIMIT_PRESETS.contains(&limit) {
		format!("{limit}%")
	} else {
		format!("{limit}% (custom)")
	}
}

/// How often the full state is refreshed: always-changing stuff (AC
/// status, battery watts) comes straight from sysfs, the rest from
/// `asusctl` — calls are cheap enough to just do on every tick, and 3s
/// keeps the panel title's live wattage snappy without the probe toll
/// being noticeable (no process spawns in the sysfs path at all).
const REFRESH_INTERVAL: Duration = Duration::from_secs(3);

#[tokio::main(flavor = "current_thread")]
async fn main() {
	// Tiny CLI shim before the tray: `asuspowertray discharge-rate` prints
	// the battery rate rounded to whole watts and exits. Sysfs only — no
	// asusctl, no tray, the one-liner way to get the same number the
	// panel title shows.
	if let Some(cmd) = std::env::args().nth(1).as_deref() {
		if cmd == "discharge-rate" {
			match crate::power::battery_power() {
				Some((watts, _)) => println!("{} W", watts.round()),
				None => {
					eprintln!("asuspowertray: no battery discharge rate available");
					std::process::exit(1);
				}
			}
			return;
		}
		eprintln!("unknown command: {cmd}; usage: asuspowertray [discharge-rate]");
		std::process::exit(2);
	}

	let tray = AsusPowerTray {
		state: {
			let mut s = PowerState::empty();
			s.refresh();
			s
		},
	};

	let handle = match tray.spawn().await {
		Ok(handle) => handle,
		Err(e) => {
			eprintln!("Failed to spawn tray service: {e}");
			std::process::exit(1);
		}
	};

	// Keep the whole state up to date (sysfs for watts/AC, `asusctl` for
	// profiles), re-rendering the panel properties each tick. `None`
	// return means the service is gone — end the task.
	tokio::spawn({
		let handle = handle.clone();
		async move {
			let mut tick = tokio::time::interval(REFRESH_INTERVAL);
			loop {
				tick.tick().await;
				if handle
					.update(|this: &mut AsusPowerTray| this.refresh())
					.await
					.is_none()
				{
					break;
				}
			}
		}
	});

	// Run until Ctrl-C; the QUIT menu item exits the process directly.
	tokio::signal::ctrl_c().await.unwrap();
	handle.shutdown().await;
}

#[cfg(test)]
mod tests {
	use super::*;
	use ksni::Tray;

	#[test]
	fn profile_icons_match_the_common_names() {
		assert_eq!(profile_icon("Quiet"), "power-profile-power-saver-symbolic");
		assert_eq!(
			profile_icon("Balanced"),
			"power-profile-balanced-symbolic"
		);
		assert_eq!(
			profile_icon("Performance"),
			"power-profile-performance-symbolic"
		);
	}

	#[test]
	fn unknown_profiles_get_no_icon() {
		assert_eq!(profile_icon("Manual"), "");
		assert_eq!(profile_icon(""), "");
	}

	#[test]
	fn gpu_icon_swaps_with_awake_state() {
		assert_eq!(gpu_state_icon(true), "weather-clear-symbolic");
		assert_eq!(gpu_state_icon(false), "weather-clear-night-symbolic");
	}

	/// The preset ladder `charge_limit_group` should offer as-is.
	fn ladder() -> Vec<u8> {
		vec![50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100]
	}

	#[test]
	fn charge_limit_group_dots_the_preset_in_force() {
		assert_eq!(charge_limit_group(Some(50)), (ladder(), 0));
		assert_eq!(charge_limit_group(Some(80)), (ladder(), 6));
		assert_eq!(charge_limit_group(Some(100)), (ladder(), 10));
	}

	#[test]
	fn charge_limit_group_splices_in_custom_limits() {
		// A limit off the 5% ladder (e.g. `asusctl -c 82`) keeps its own
		// option, sorted into place and dotted — below the ladder as
		// well as inside a gap.
		assert_eq!(
			charge_limit_group(Some(20)),
			(vec![20, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100], 0)
		);
		assert_eq!(
			charge_limit_group(Some(82)),
			(vec![50, 55, 60, 65, 70, 75, 80, 82, 85, 90, 95, 100], 7)
		);
		assert_eq!(
			charge_limit_group(Some(97)),
			(vec![50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 97, 100], 10)
		);
	}

	#[test]
	fn charge_limit_group_without_a_usable_limit_dots_nothing() {
		// Unknown (asusd down) or below `asusctl`'s accepted range:
		// ladder only, index past the list = no radio dot rendered.
		assert_eq!(charge_limit_group(None), (ladder(), usize::MAX));
		assert_eq!(charge_limit_group(Some(10)), (ladder(), usize::MAX));
	}

	#[test]
	fn charge_limit_labels_flag_non_preset_values() {
		assert_eq!(charge_limit_label(50), "50%");
		assert_eq!(charge_limit_label(75), "75%");
		assert_eq!(charge_limit_label(100), "100%");
		assert_eq!(charge_limit_label(82), "82% (custom)");
	}

	/// The charge-limit submenu as [`AsusPowerTray::menu`] builds it.
	fn charge_limit_item(tray: &AsusPowerTray) -> Option<SubMenu<AsusPowerTray>> {
		tray.menu().into_iter().find_map(|item| match item {
			MenuItem::SubMenu(sub) if sub.label.starts_with("Battery charge limit:") => Some(sub),
			_ => None,
		})
	}

	/// The radio group inside that submenu.
	fn charge_limit_menu_group(sub: SubMenu<AsusPowerTray>) -> RadioGroup<AsusPowerTray> {
		match sub.submenu.into_iter().next() {
			Some(MenuItem::RadioGroup(group)) => group,
			_ => panic!("charge-limit submenu should hold a radio group"),
		}
	}

	#[test]
	fn menu_offers_a_charge_limit_submenu_with_the_live_limit() {
		let mut tray = AsusPowerTray {
			state: PowerState::empty(),
		};
		tray.state.charge_limit = Some(82);

		let sub = charge_limit_item(&tray).expect("charge-limit submenu in the menu");
		assert_eq!(sub.label, "Battery charge limit: 82%");

		// A non-preset limit keeps its own option, dotted.
		let group = charge_limit_menu_group(sub);
		let labels: Vec<&str> = group.options.iter().map(|o| o.label.as_str()).collect();
		assert_eq!(
			labels,
			[
				"50%", "55%", "60%", "65%", "70%", "75%", "80%",
				"82% (custom)", "85%", "90%", "95%", "100%",
			]
		);
		assert_eq!(group.selected, 7);
	}

	#[test]
	fn menu_keeps_the_charge_limit_offered_while_unknown() {
		// asusd down: the control stays reachable, nothing is dotted.
		let tray = AsusPowerTray {
			state: PowerState::empty(),
		};
		let sub = charge_limit_item(&tray).expect("charge-limit submenu in the menu");
		assert_eq!(sub.label, "Battery charge limit: unknown");

		let group = charge_limit_menu_group(sub);
		let labels: Vec<&str> = group.options.iter().map(|o| o.label.as_str()).collect();
		assert_eq!(
			labels,
			[
				"50%", "55%", "60%", "65%", "70%", "75%", "80%",
				"85%", "90%", "95%", "100%",
			]
		);
		assert_eq!(group.selected, usize::MAX);
	}
}
