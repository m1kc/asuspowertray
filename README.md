# asuspowertray

A small system-tray utility for ASUS Linux laptops.

![Screenshot](screenshot.png)

## Features

- Switching platform profiles, separate for AC and battery. Platform profiles control things like CPU/GPU power limit and fan curve;
- Battery charge limit;
- The tray icon flips to 🔥 while on battery *and* the NVIDIA dGPU is awake — so you know your battery is being drained;
- Live battery rate, e.g. `Power source: BAT · 14.9 W` — discharge rate on battery, charge rate on AC;
- All the items auto-refresh periodically. If you make changes via `asusctl` directly, the app will pick those up;
- Installs as a single binary, less than 2 MB in size.

## Requirements

- An ASUS laptop with [asusctl](https://gitlab.com/asus-linux/asusctl) installed and running (i.e. `asusctl profile get` should work in your terminal)
- A desktop environment with SNI tray support: KDE Plasma, XFCE, etc.
- [Rust compiler](https://rustup.rs)

## Installation

```sh
make install          # installs to /usr/local; the Makefile will request sudo
```

This compiles and installs the binary, the tray icons, and the `.desktop` entry.

### Autostart

```sh
make autostart        # start the tray automatically at login
make unautostart      # stop autostarting
```

## Usage

Start `asuspowertray` from your launcher or a terminal; the tray icon appears right away.

One extra subcommand:

```sh
asuspowertray discharge-rate
```

prints the battery's live power rate in whole watts (e.g. `15 W`) and exits — handy for waybar modules or checking over SSH.

## Uninstall

```sh
make unautostart      # if autostart was enabled
make uninstall
```

## License and trademarks

MIT License

---------

ASUS and ROG Trademark is either a US registered trademark or trademark of ASUSTeK Computer Inc. in the United States and/or other countries.

Reference to any ASUS products, services, processes, or other information and/or use of ASUS Trademarks does not constitute or imply endorsement, sponsorship, or recommendation thereof by ASUS.

The use of ROG and ASUS trademarks within this website and associated tools and libraries is only to provide a recognisable identifier to users to enable them to associate that these tools will work with ASUS ROG laptops.
