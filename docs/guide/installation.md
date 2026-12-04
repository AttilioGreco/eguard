# Installation

eguard is a graphical Polkit authentication agent for Linux desktop sessions. It serves an authentication agent object at `/org/eguard/PolicyKit1/AuthenticationAgent` on the system bus and renders prompts with egui instead of the toolkit your desktop ships with.

## Arch Linux (AUR)

Install the prebuilt release binary with any AUR helper, for example:

```bash
yay -S eguard-bin
```

To build the git package from `packaging/arch`:

```bash
cd packaging/arch
makepkg -si
```

The package installs `/usr/bin/eguard` and the user unit `/usr/lib/systemd/user/eguard.service`. The unit is not enabled automatically.

## Nix / NixOS

```sh
nix run github:AttilioGreco/eguard
nix profile install github:AttilioGreco/eguard
```

To pin a version, use a ref such as `github:AttilioGreco/eguard/v0.2.0`.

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

## Quick install

The installer downloads a prebuilt release archive from GitHub Releases and installs it for the current user:

```bash
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | bash
```

It writes `~/.local/bin/eguard` and `~/.config/autostart/eguard.desktop`. The autostart entry starts eguard with your next desktop session; run `eguard` now to start it immediately.

For a system-wide install:

```bash
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | sudo bash -s -- --system
```

Release archives target x86_64 and aarch64 glibc systems, built on Ubuntu 22.04 for glibc 2.35 or newer. On musl, build from source. Archives become available after the release workflow completes for a version tag.

::: tip Checksum verification
The installer verifies the archive against the `SHA256SUMS` published with the release. That catches corrupt downloads, not a compromised release. If you want to audit the script first, download it and read it before running it.
:::

### Installer options

| Option | Effect |
| --- | --- |
| `--system` | Install to `/usr/local/bin` and `/etc/xdg/autostart` (requires root). |
| `--user` | Install for the current user (default). |
| `--version TAG` | Pin a release tag, for example `v0.1.0`. |
| `--repo OWNER/REPO` | Install from a fork or mirror. |
| `--prefix DIR` (alias `--dir DIR`) | Install the binary into a custom directory. |
| `--no-autostart` | Skip the desktop autostart entry. |
| `--no-verify` | Skip SHA-256 checksum verification. |
| `--uninstall` | Remove the binary and autostart entry for the current scope. |

The installer requires bash. Run it with `--help` for the full option and environment-variable list:

```bash
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | bash -s -- --help
```

## Requirements

- A Linux desktop session with a running Polkit daemon (`polkitd`)
- A graphical session (X11 or Wayland) — eguard opens a window, so it needs a display
- **Rust 1.95+** if building from source with eframe 0.37
- A session bus and a system bus (standard on any systemd or elogind setup)

eguard does **not** need to run as root. Polkit handles privilege escalation; the agent only collects credentials.

## Build from source

Use this if you need a musl build or want to run an unreleased revision.

```bash
git clone https://github.com/AttilioGreco/eguard
cd eguard
cargo build --release
```

The binary ends up at `target/release/eguard`.

Install it somewhere on your `PATH`:

```bash
install -Dm755 target/release/eguard ~/.local/bin/eguard
```

## Running eguard

Start it inside your graphical session:

```bash
eguard
```

On first run it writes a default configuration to:

```
$XDG_CONFIG_HOME/eguard/config.toml    # usually ~/.config/eguard/config.toml
```

See [Configuration](/guide/configuration) for every available key.

## Autostart

Polkit keeps one agent per session. If your desktop already runs one (`polkit-gnome`, `polkit-kde`, `lxpolkit`, etc.), stop it before starting eguard, or eguard will fail to register.

The installer creates an XDG autostart entry automatically. If you installed manually, create it yourself:

```ini
# ~/.config/autostart/eguard.desktop
[Desktop Entry]
Type=Application
Name=eguard Polkit Authentication Agent
Comment=Authenticate requests for system authorization
Exec=/home/you/.local/bin/eguard
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
```

Replace `/home/you` with your home directory, or use `Exec=eguard` if `~/.local/bin` is on your session `PATH`.

### Wayland compositors

If your compositor launches programs from its own config, add eguard there instead of relying on XDG autostart. Use the absolute path (`/home/you/.local/bin/eguard` or `/usr/local/bin/eguard`) if the compositor does not inherit your shell `PATH`.

```
# ~/.config/sway/config
exec eguard
```

```conf
for_window [app_id="eguard"] floating enable, border none
```

eguard's window is transparent; only the card is drawn.

```
# ~/.config/hypr/hyprland.conf
exec-once = eguard
```

```
// ~/.config/niri/config.kdl
spawn-at-startup "eguard"
```

### systemd user service

Packaged installs ship the user unit. Enable it with:

```bash
systemctl --user enable --now eguard.service
```

The packaged unit is:

```ini
[Unit]
Description=eguard Polkit authentication agent
PartOf=graphical-session.target
After=graphical-session.target

[Service]
Type=simple
ExecStart=/usr/bin/eguard
Restart=on-failure
RestartSec=2
LimitCORE=0

[Install]
WantedBy=graphical-session.target
```

To use a generic unit when switching from another agent, write `~/.config/systemd/user/polkit-agent.service`:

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

Then reload units, disable the old agent, and enable the generic unit:

```bash
systemctl --user daemon-reload
systemctl --user disable --now <old agent unit>
systemctl --user enable --now polkit-agent.service
```

eguard exits non-zero if it cannot register, for example because another agent already owns the session. `Restart=on-failure` retries; the log then reads “An authentication agent already exists for the given subject”. Stop the other agent.

For an `install.sh` user install, replace the packaged `ExecStart` path with `%h/.local/bin/eguard`.

> **Note:** `graphical-session.target` is only reliable on systemd setups where your compositor/DE imports the environment. On minimal WMs you may need a `systemd --user` environment import (`dbus-update-activation-environment --systemd WAYLAND_DISPLAY DISPLAY`) or you're better off using XDG autostart.

## Uninstall

Run the installer with `--uninstall` for the scope you installed:

```bash
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | bash -s -- --uninstall
```

For a system-wide install:

```bash
curl -fsSL https://attiliogreco.github.io/eguard/install.sh | sudo bash -s -- --uninstall --system
```

This removes the binary and autostart entry. Configuration files are left untouched. If you installed with a custom `--prefix` or `--dir`, pass the same path to the uninstall command.

## Verifying registration

There is no read-only "list agents" call in the Polkit authority API. Check the process and then trigger a prompt:

```bash
pgrep -x eguard
pkexec true
```

If eguard is running and registered, its window appears for the `pkexec` request. Cancel the dialog to avoid running the command.

You can also watch the agent's log output:

```bash
journalctl --user -u eguard.service -f   # if using systemd
# or just watch the terminal where you ran `eguard`
```

## Troubleshooting

| Symptom | Likely cause |
|---------|--------------|
| No window appears on `pkexec` | Another agent is already registered for the session, or eguard was started outside the graphical session (no `DISPLAY`/`WAYLAND_DISPLAY`). |
| `could not register the polkit agent` in stderr | The system bus is unreachable, or another agent holds the name. |
| “An authentication agent already exists for the given subject” | Another agent owns the session. An old agent process may still run after its package is removed; check with `pgrep -a guard` or `systemctl --user status`, then stop it. |
| Dialog stays open after the requesting process dies | Fixed in every eguard release: the dialog closes when polkit cancels the request. If it persists, check that the running agent is eguard (`pgrep -a guard`). |
| Installer reports a missing release asset | The requested tag does not have an archive for your architecture yet, or the release is still publishing. Check the release assets. |
| Config changes not applied | eguard polls the file every second; make sure you're editing the path from `eguard`'s `XDG_CONFIG_HOME`, not a root-owned copy. |
| Theme looks wrong | If your theme name is unknown, eguard falls back to `dark`. Check `appearance.theme` spelling against the supported list. |
