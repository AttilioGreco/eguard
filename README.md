# eguard

`eguard` is a Polkit authentication agent for Linux desktop sessions with an egui/eframe UI, forked from iguard. It displays an authentication prompt when an application requests authorization and returns the response to Polkit.

The eguard source code is licensed under the MIT License; see [LICENSE](LICENSE). The release binary links [`zbus-polkit-agent`](https://crates.io/crates/zbus-polkit-agent), which is licensed under GPL-3.0-or-later, so binary distributions are GPL-3.0-or-later.

## Status

eguard is an early-stage project. It registers itself with Polkit when started inside a graphical user session. The release workflow builds glibc x86_64 and aarch64 archives when a version tag is pushed; downloads are available after that workflow publishes the release. Fedora packaging is also in progress. Do not run eguard alongside another Polkit authentication agent.

## Requirements

- Linux with Polkit and a working system D-Bus
- An active graphical desktop session with a session D-Bus
- Rust and Cargo (edition 2024) when building from source
- [`just`](https://github.com/casey/just) is optional and provides shortcuts for common development commands
- The native libraries required by eframe on your distribution; these depend on whether your desktop uses Wayland, X11, or both

## Install

The installer downloads a prebuilt release archive from GitHub Releases and installs it for the current user:

```sh
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | bash
```

It installs the binary to `~/.local/bin/eguard` and an autostart entry to `~/.config/autostart/eguard.desktop`. To install system-wide instead:

```sh
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | sudo bash -s -- --system
```

Run the installer with `--uninstall` to remove the binary and autostart entry for the current scope; configuration files are left untouched. The installer verifies the release archive against the SHA-256 checksum published with the release. Checksums detect corrupt downloads, not a compromised release.

Release binaries target x86_64 and aarch64 glibc systems. musl systems must build from source. The release workflow builds on Ubuntu 22.04 to target glibc 2.35 or newer.

### Arch Linux

```sh
yay -S eguard-bin          # prebuilt release binary
# or build the git version: makepkg -si in packaging/arch
```

### Nix / NixOS

```sh
nix run github:AttilioGreco/eguard
nix profile install github:AttilioGreco/eguard
```

The flake exposes `packages.<system>.eguard` and `overlays.default`; the package ships the user unit at `lib/systemd/user/eguard.service`. On NixOS (or with Home Manager) enable it with:

```nix
systemd.user.services.eguard = {
  description = "eguard Polkit authentication agent";
  partOf = [ "graphical-session.target" ];
  after = [ "graphical-session.target" ];
  wantedBy = [ "graphical-session.target" ];
  serviceConfig = {
    ExecStart = "${pkgs.eguard}/bin/eguard";
    Restart = "on-failure";
    RestartSec = 2;
  };
};
```

On non-NixOS systems the Nix build needs the host GPU drivers (e.g. through nixGL), like any Nix OpenGL application.

### Releasing

```sh
just release-all 0.2.0   # bump, verify, tag and push, wait for the GitHub release, publish eguard-bin to the AUR
```

`just release` and `just aur` run the two halves separately. The workflow publishes `eguard-v<version>-<target>.tar.gz` archives plus `SHA256SUMS`; the Pages workflow deploys the documentation site and installer script on pushes to `main`. The Nix flake needs no release step.

## Build and run

```sh
cargo build --release
./target/release/eguard
```

Keep the process running in your desktop session. Starting it from a terminal is useful while evaluating the project because startup and registration errors are printed there.

## Configuration

On first launch, eguard creates a TOML file at:

```text
$XDG_CONFIG_HOME/eguard/config.toml
```

If `XDG_CONFIG_HOME` is unset or relative, the fallback is `~/.config/eguard/config.toml`. Changes are reloaded automatically after saving the file.

The file has sections for:

- `[appearance]` defaults to `theme = "system"`, which uses the desktop’s light or dark preference and accent color from the XDG Desktop Portal. Built-in themes and optional hex color overrides are also available.
- `[window]`: dimensions, placement, decorations, resizability, stacking, and window controls
- `[behavior]`: focus, Escape/Enter behavior, authentication attempt limit, and optional action details
- `[text]`: prompt labels and status messages
- `[typography]`: font family, weight, sizes, spacing, and padding

The generated configuration includes defaults and comments with accepted theme, font, and placement values. Window dimensions and authentication attempts are bounded by the application.

## Distribution

Fedora is the first distribution target. The RPM installs the executable and a desktop autostart entry, with runtime shared-library requirements detected from the binary. A distro package fits the agent's need to register with Polkit over the system bus from the user's active session. AppImage can be evaluated later, but it does not by itself solve autostart or system integration.

The Fedora RPM spec and desktop autostart entry are in `packaging/fedora/`. On Fedora with RPM and Cargo packaging tools installed, `just fedora-rpm` builds binary and source RPMs from the current checkout. The result is written under `target/rpm/`. Packaging must not install a Polkit policy that grants privileges; eguard is the authentication UI, while authorization policy remains the responsibility of the system and the requesting applications.


## Running with systemd (user)

The packaged user unit can be enabled with:

```sh
systemctl --user enable --now eguard.service
```

To switch agents using a generic unit, write `~/.config/systemd/user/polkit-agent.service`:

```ini
[Unit]
Description=Polkit Authentication Agent
PartOf=graphical-session.target
After=graphical-session.target

[Service]
Type=simple
ExecStart=/usr/bin/eguard
Restart=on-failure
RestartSec=2

[Install]
WantedBy=graphical-session.target
```

After saving it, reload units, disable the old agent, and enable the generic unit:

```sh
systemctl --user daemon-reload
systemctl --user disable --now <old agent unit>
systemctl --user enable --now polkit-agent.service
journalctl --user -u polkit-agent -f
```

Only one Polkit agent can run per session. In sway, make the transparent eguard window floating without a border; only the card is drawn:

```text
for_window [app_id="eguard"] floating enable, border none
```

## Credits

eguard is a fork of [iguard](https://github.com/Dantescur/iguard) by Dantescur. The Polkit agent logic, configuration format, and themes come from iguard. The UI was rewritten with egui, and the agent's D-Bus interface was reimplemented so that `CancelAuthentication` is not blocked by a pending `BeginAuthentication`. It is licensed under the same terms (MIT source).


## Development

```sh
just verify
just build
just run
```

The equivalent Cargo commands are `cargo fmt --check`, `cargo check --locked`, `cargo test --locked`, `cargo build --release --locked`, and `cargo run --locked`.
