# netmon

A small internet connection monitor for Windows, written in Rust. It lives in the notification area, pings your router, your ISP and the internet every few seconds, records outages with a likely cause, runs periodic speed tests and builds an HTML report with charts of the last 30 days.

The point is to have evidence when the connection misbehaves: when it dropped, for how long, whether the problem was inside the house or at the provider, and whether the speed you pay for is the speed you get.

- Single executable, no runtime required (an installer is provided for convenience).
- About 2 to 4 MB of private memory while idle, around 6 MB after a speed test.
- No administrator rights needed. ICMP goes through the Windows IP Helper API and HTTPS through WinHTTP.
- History is kept as plain CSV files that open in Excel or any spreadsheet.
- Interface and report in English or Brazilian Portuguese, chosen automatically from the Windows display language.

## Contents

- [Requirements](#requirements)
- [Installation](#installation)
- [Usage](#usage)
- [What is measured](#what-is-measured)
- [Outages and diagnosis](#outages-and-diagnosis)
- [Speed tests](#speed-tests)
- [Report](#report)
- [Data files](#data-files)
- [Settings](#settings)
- [Network traffic and privacy](#network-traffic-and-privacy)
- [Building from source](#building-from-source)
- [Project layout](#project-layout)
- [License](#license)

## Requirements

- Windows 10 version 1703 or later, or Windows 11, 64-bit.
- IPv4 connectivity. The monitored targets are IPv4 addresses.
- A modern browser to view the report (it is a self-contained HTML file).

## Installation

Download the latest release from the [Releases page](https://github.com/leandrocorneo/Netmon/releases/latest). Two packages are published for each version:

| File | What it is |
|------|------------|
| `netmon-<version>-setup.exe` | Installer. Installs for the current user only, under `%LOCALAPPDATA%\Programs\netmon`, and does not ask for administrator rights. Adds a Start menu shortcut, an uninstaller (Settings > Apps), the "start with Windows" entry (on by default) and, optionally, a desktop shortcut. |
| `netmon-<version>-portable.zip` | The executable alone. Extract it anywhere and run `netmon.exe`. |

`SHA256SUMS.txt` in the same release lists the checksums of both files.

The executables are not code-signed. The first time you run the installer, Windows SmartScreen may show "Windows protected your PC"; click **More info** and then **Run anyway**. If you would rather not trust a prebuilt binary, [building from source](#building-from-source) takes a couple of minutes.

Running the installer again over an existing installation upgrades it in place. It closes a running netmon first and keeps your settings and history.

After installing, open the settings window once and enter your plan speed in Mbps. Until you do, speed tests still run and are recorded, but there is no "low speed" alert because netmon has nothing to compare against.

### Uninstalling

Use **Settings > Apps > Installed apps > netmon > Uninstall**, or run `uninstall.exe` from the installation folder. The uninstaller asks whether to delete your settings and measurement history as well. If you used the portable package, delete the executable and, if you want, the `%APPDATA%\netmon` folder.

## Usage

netmon has no main window. Everything happens through its tray icon, which shows the application icon with a colored status dot:

| Dot | Meaning |
|-----|---------|
| Green | Internet is up and healthy |
| Yellow | Up, but with high latency, packet loss above the threshold, or the last speed test below the alert level |
| Red | Internet is down |
| Grey | Starting, or monitoring paused |

Hovering the icon shows the current status, the average ping and loss over the last minute, and the result of the last speed test.

| Action | How |
|--------|-----|
| Open the report | Double-click the tray icon, or tray menu > **Open report** |
| Run a speed test now | Tray menu > **Run speed test now** |
| Open the CSV folder | Tray menu > **Open data folder** |
| Pause and resume monitoring | Tray menu > **Pause monitoring** |
| Start with Windows | Tray menu > **Start with Windows** |
| Change settings | Tray menu > **Settings...**, or start `netmon.exe` again while it is already running |

Notifications are shown when the connection drops and when it comes back (with the duration and the likely cause), when a speed test comes in below the alert level, and with the result of a speed test you started by hand.

To generate and open the report without starting the monitor, for example from a shortcut, run:

```
netmon.exe --report
```

## What is measured

Every cycle (5 seconds by default) netmon sends one ICMP echo to each of:

| Target | How it is found |
|--------|-----------------|
| Router | The gateway Windows uses to reach the first internet target (`GetBestRoute`) |
| ISP first hop | The first hop past your local network, found by sending echoes with TTL 2 to 4 toward the internet target. Addresses in `192.168.0.0/16` are skipped so cascaded home routers are not mistaken for the ISP. Re-checked every 5 minutes. |
| Internet | Every address in the target list (1.1.1.1 and 8.8.8.8 by default). The internet counts as up if any of them replies, and the fastest reply is used as the latency. |

The connection type (cable or Wi-Fi) is read from the interface that carries the route.

Each minute is summarised into one row: average and maximum internet latency, internet packet loss, router and ISP latency and loss, and jitter (the mean difference between consecutive internet replies). The tray status uses a rolling one-minute window of the same samples.

## Outages and diagnosis

An outage starts after a number of consecutive cycles without any internet reply (3 by default, so 15 seconds with the default interval). Its start time is backdated to the first failed cycle. Nothing is reported during the first 20 seconds after netmon starts, or during the first minute after the PC resumes from sleep, to give the network time to reconnect.

When an outage starts, netmon looks at which targets still answered in that cycle and records a likely cause:

| Diagnosis | Condition |
|-----------|-----------|
| No local connection | Windows has no route at all (cable unplugged, Wi-Fi disconnected) |
| Router/cable or Wi-Fi/router | The router itself does not answer |
| Modem/ONT or ISP | The router answers but the ISP's first hop does not |
| ISP (upstream route) | Both the router and the ISP hop answer, but the internet targets do not |

Every outage is written to `outages.csv` when it ends, and also when netmon exits while one is in progress.

## Speed tests

Speed tests use Cloudflare's public test endpoints at `speed.cloudflare.com` over HTTPS:

- Several parallel connections (4 by default) download 25 MB chunks from `/__down` and upload to `/__up`.
- The first second of each phase is discarded as warm-up; throughput is measured over the following 6 seconds of download and 4 seconds of upload.
- By default a test runs every 3 hours, the first one 2 minutes after netmon starts. Automatic tests are postponed by 10 minutes while a game or another app is in full screen, and skipped while the internet is down.

The data used by each test is roughly `speed in Mbps x test seconds / 8` megabytes, plus the upload part. With a plan speed configured, the settings window shows an estimate for your values. On a fast connection that adds up, so lower the frequency or the duration if you are on a metered plan, or turn automatic tests off.

If you enter your plan speed, netmon alerts when a download result falls below a percentage of it (50% by default). By default this only applies on a wired connection, since Wi-Fi results mostly reflect the signal.

## Report

The report is a single HTML file, `%APPDATA%\netmon\report.html`, generated on demand from the CSV files and opened in your default browser. All drawing happens in the browser; netmon only writes the data and frees the memory.

It covers the last 30 days and can be switched between 24 hours, 7 days and 30 days:

- Summary tiles: last download and upload, average latency, packet loss, availability and number of outages.
- Speed chart with the plan and alert lines.
- Internet latency chart, with outages shaded.
- Packet loss chart.
- Outage list with start, end, duration and diagnosis.

Each chart has a hover tooltip (or arrow keys when focused) and a table view with the underlying numbers. The page follows the system light or dark theme.

## Data files

Everything lives under `%APPDATA%\netmon`:

```
config.toml               settings
report.html               last generated report
data/
  latency-YYYY-MM.csv     one row per minute
  speed.csv               one row per speed test
  outages.csv             one row per outage
```

Columns:

| File | Columns |
|------|---------|
| `latency-YYYY-MM.csv` | `unix, time, internet_ms, internet_max_ms, internet_loss_pct, router_ms, router_loss_pct, isp_ms, isp_loss_pct, jitter_ms` |
| `speed.csv` | `unix, time, download_mbps, upload_mbps, link` |
| `outages.csv` | `unix_start, unix_end, start, end, duration_s, diagnosis` |

Times are written both as Unix timestamps and as local time. Empty cells mean there was no reply. Monthly latency files older than the configured retention (6 months by default) are deleted at startup; speed tests and outages are kept.

## Settings

All options are available in the settings window. Changes take effect when you click **Save**. They are stored in `%APPDATA%\netmon\config.toml`, which is commented and re-read automatically when it changes, so editing it by hand also works. Delete it to go back to the defaults.

```toml
[monitor]
ping_interval_secs = 5            # 2 to 60
targets = ["1.1.1.1", "8.8.8.8"]  # IPv4 addresses
high_latency_ms = 80.0            # yellow icon above this average latency
loss_warn_pct = 2.0               # yellow icon above this packet loss
outage_after_failures = 3         # cycles without reply before an outage, 1 to 60

[speedtest]
enabled = true                    # automatic tests
every_minutes = 180               # 15 to 1440
download_secs = 6                 # 2 to 30
upload_secs = 4                   # 0 to 30, 0 skips the upload
connections = 4                   # 1 to 16
skip_when_fullscreen = true
plan_mbps = 0.0                   # your plan's download speed, 0 = not set (no alert)
alert_below_pct = 50.0            # alert when a result is below this share of the plan
alert_only_on_cable = true

[general]
language = "auto"                 # auto (follows Windows) | pt | en
notify_outages = true
keep_months = 6                   # 1 to 120
```

## Network traffic and privacy

netmon sends nothing anywhere except the measurements themselves: ICMP echo requests to your router, your ISP's first hop and the configured targets, and HTTPS requests to `speed.cloudflare.com` during speed tests. There is no telemetry, no account and no update check. All data stays in `%APPDATA%\netmon`.

WinHTTP is used with its default proxy setting (the one configured with `netsh winhttp`) and without automatic proxy discovery (WPAD), which on some home networks can stall a connection for minutes.

## Building from source

netmon is cross-compiled for the `x86_64-pc-windows-gnu` target with [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), which uses Zig as the linker and also compiles the resource file (icon and application manifest). The same commands work on Windows, Linux, WSL and macOS.

1. Install Rust from <https://rustup.rs> and add the target:

   ```
   rustup target add x86_64-pc-windows-gnu
   ```

2. Install [Zig](https://ziglang.org/download/) (0.14 is what the CI uses) and make sure `zig` is on your `PATH`. On Windows, `winget install zig.zig` works.

3. Install cargo-zigbuild:

   ```
   cargo install --locked cargo-zigbuild
   ```

4. Build:

   ```
   cargo zigbuild --release --target x86_64-pc-windows-gnu
   ```

   The executable is written to `target/x86_64-pc-windows-gnu/release/netmon.exe`.

A plain `cargo build` also compiles, but prints a warning and produces an executable without the icon and the manifest (which enables the modern common controls and per-monitor DPI awareness), so the zigbuild route is the supported one.

### Building the installer

The installer is an [NSIS](https://nsis.sourceforge.io/) script. With `makensis` installed (`apt install nsis` on Debian and Ubuntu, or the Windows build from the NSIS site):

```
makensis -DVERSION=0.1.0 installer/netmon.nsi
```

The output, `netmon-0.1.0-setup.exe`, is written next to the script.

### Releases

The workflow in `.github/workflows/build.yml` runs clippy, builds the executable and the installer on every push and pull request, and uploads them as a build artifact. Pushing a tag that matches the version in `Cargo.toml` (for example `v0.1.0`) also publishes a GitHub release with the installer, the portable zip and `SHA256SUMS.txt`.

## Project layout

```
src/
  main.rs       tray icon, menu, main loop, autostart, command line
  monitor.rs    monitoring thread: ping cycle, minute summaries, outages, speed test schedule
  probe.rs      ICMP echo, route lookup and ISP hop discovery
  speed.rs      WinHTTP speed test against speed.cloudflare.com
  store.rs      CSV files, retention and migration of older file names
  report.rs     builds report.html from the CSV files
  report.html   report template (charts and tables, plain JavaScript)
  config.rs     settings model and config.toml reading and writing
  settings.rs   settings window
  ui.rs         small helper for native Win32 controls
  tray.rs       tray icon with the status dot, and balloons
  i18n.rs       language detection and string selection
  util.rs       UTF-16 strings, time formatting, IPv4 helpers
assets/         icon, resource script and application manifest
installer/      NSIS installer script
```

## License

MIT. See [LICENSE](LICENSE).
