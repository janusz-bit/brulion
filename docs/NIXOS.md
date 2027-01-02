# Brulion on NixOS

The repository is a Nix flake. It provides:

| Output | What it is |
|---|---|
| `packages.<system>.brulion` (= `default`, alias `brulion-tauri`) | the Tauri v2 desktop app (React 19 + Vite frontend over the pure-Rust `brulion-app-shell`, zero Qt): `bin/brulion`, `.desktop` entry, hicolor icons (`nix/packages/tauri.nix`; skips Rust unit tests on install — `checks.<system>.brulion` enables them) |
| `packages.<system>.brulion-cli` (alias `brulion-cli-rs`) | standalone pure-Rust command line (`nix/packages/cli-rs.nix`, zero Qt): `bin/brulion-cli`, compatibility symlink `bin/brulion-cli-rs`, agent skills (`share/brulion/agent-skills/{brulion,brulion-extensions}/`), and Web Clipper native messaging host manifests |
| `packages.<system>.brulion-gtk4` (alias `brulion-native`) | native Linux GTK4 / Libadwaita desktop shell (`nix/packages/native-gtk4.nix`) over `libbrulion_blood` + audited Rust `libbrulion_platform_ffi`, shipped side by side with Tauri v2 (`docs/NATIVE-UI.md`) |
| `packages.<system>.blood-toolchain` | pinned `anomalyco/blood` `v0.0.30` offline compiler toolchain (`nix/packages/blood-toolchain.nix`) |
| `packages.<system>.brulion-android-sign` | runtime Android APK/AAB signing helper (`nix/packages/android-sign.nix`) for builds from `scripts/tauri-android-build.sh` |
| `packages.<system>.rust-toolchain` | pinned Rust toolchain from `rust/rust-toolchain.toml` (via `rust-overlay`) with Linux, Android, Windows, and `wasm32-unknown-unknown` targets |
| `nixosModules.default` (alias `nixosModules.brulion`) | NixOS module (`modules.nixos.{options,desktop,web,mcp,acp}`): `programs.brulion` (the desktop app, `brulion-cli`, Web Clipper manifests, autostart in the tray), `services.brulion-web` (the Rust+WASM browser edition through nginx), `services.brulion-mcp` (the remote MCP server for claude.ai and ChatGPT), and `services.brulion-acp` (AI agents of this machine for the app on a phone) |
| `overlays.default` | adds `pkgs.brulion`, `pkgs.brulion-tauri`, `pkgs.brulion-gtk4`, `pkgs.brulion-native`, `pkgs.brulion-cli`, and `pkgs.brulion-cli-rs` (built with the nixpkgs of whoever uses the overlay) |
| `devShells.<system>.default` | developer environment (pinned Rust toolchain with all targets, `cargo-deny`, `nodejs_22`, `pkg-config`, Linux Tauri/WebKitGTK/GTK3 libraries from `nix/packages/tauri.nix`, and `git-hooks-nix` pre-commit hooks: `gitleaks`, `nixfmt`, `statix`, `deadnix`) |
| `checks.<system>.*` | `brulion` (Tauri v2 desktop package + Rust workspace tests + `.desktop` validation), `brulion-cli` (CLI package + end-to-end `installCheckPhase`), `nixos-module` (module evaluation + nginx/systemd/autostart checks), `pre-commit` (`gitleaks`, `nixfmt`, `statix`, `deadnix`), and `web-vm` and `acp-vm` (x86_64-linux NixOS VM tests) |
| `formatter.<system>` | `nix fmt` (`nixfmt-tree` for all `.nix` files) |

Systems: `x86_64-linux` and `aarch64-linux` (e.g. Raspberry Pi). `nixpkgs` is pinned in
`flake.lock` to the same version as the developer's system — we do not update it in passing; the
Rust toolchain comes from `rust-overlay` matching `rust/rust-toolchain.toml`. Brulion does not have
its own binary cache (yet): the first build compiles the Rust crates and frontend locally, while
GTK3, WebKitGTK, Node.js, and the other dependencies come prebuilt from `cache.nixos.org`.

## Installing on NixOS

### System flake (`/etc/nixos`)

In the system configuration's `flake.nix` (the author's: `github:janusz-bit/nixos`, directory `/etc/nixos`)
add the `brulion` input and the module:

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    brulion = {
      url = "github:janusz-bit/brulion";
      # Build Brulion with the same nixpkgs as the system (shared GTK3/WebKitGTK libraries, nothing
      # downloaded twice). Without this line Brulion uses the nixpkgs from its own flake.lock —
      # the version it is tested with.
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, brulion, ... }: {
    nixosConfigurations.moj-komputer = nixpkgs.lib.nixosSystem {
      modules = [
        ./configuration.nix
        brulion.nixosModules.default
        {
          programs.brulion = {
            enable = true;
            # Start with the graphical session, hidden in the tray — reminders work all the time.
            autostart = true;
          };
        }
      ];
    };
  };
}
```

Then as usual:

```sh
sudo nixos-rebuild switch --flake /etc/nixos#moj-komputer
```

Brulion appears in the application menu; from a terminal: `brulion` (and `brulion-cli`).
Updating to the latest version from GitHub: `nix flake update brulion` in `/etc/nixos`, then
`nixos-rebuild switch` again. Pinning to a release: `url = "github:janusz-bit/brulion/v0.39.1";`.

### `programs.brulion` options

| Option | Default | Description |
|---|---|---|
| `enable` | `false` | installs the Brulion desktop app (`package`) and pure-Rust `brulion-cli` (`cliPackage`) in `environment.systemPackages` |
| `package` | `brulion.packages.<system>.default` | the desktop package (`nix/packages/tauri.nix`, or `pkgs.brulion-gtk4` / `pkgs.brulion-native` for the native GTK4/Libadwaita shell), e.g. `pkgs.brulion` from the overlay or your own build |
| `cliPackage` | `brulion.packages.<system>.brulion-cli` | standalone pure-Rust `brulion-cli` package (`nix/packages/cli-rs.nix`), installed alongside the desktop app and used for the Web Clipper's native messaging host manifests |
| `autostart` | `false` | an entry `/etc/xdg/autostart/io.github.januszbit.brulion.desktop` that runs `brulion --hidden` at login: the app starts hidden in the system tray |
| `webClipper` | `true` | connects Chromium, Chrome, Edge, Brave and `programs.firefox` to the Web Clipper extension using the native messaging host manifests from `cliPackage` ([below](#web-clipper-browser-extension)) |

### Without the module

The packages alone (the flake input passed to the modules through `specialArgs = { inherit brulion; };`):

```nix
{ pkgs, brulion, ... }:
{
  environment.systemPackages = [
    brulion.packages.${pkgs.stdenv.hostPlatform.system}.brulion
    brulion.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli
  ];
}
```

or the overlay: `nixpkgs.overlays = [ brulion.overlays.default ];` and `pkgs.brulion` (alias
`pkgs.brulion-tauri`), `pkgs.brulion-gtk4` (alias `pkgs.brulion-native`), or `pkgs.brulion-cli` (alias `pkgs.brulion-cli-rs`).
Trying it out without installing:

```sh
nix run github:janusz-bit/brulion
```

### Tray, autostart, notifications

* Closing the window hides it in the **system tray** (`set_close_to_tray`, enabled by default in
  Settings when a tray is available) so reminders can fire while the window is closed; with
  `autostart = true` Brulion starts hidden (`brulion --hidden`) from login. Each user can turn
  autostart off for themselves in the desktop's autostart settings (KDE: System Settings → Autostart;
  GNOME: Tweaks → Startup Applications) — this creates an entry with `Hidden=true` in
  `~/.config/autostart/`.
* On Linux, the Tauri v2 tray backend loads `libayatana-appindicator3.so.1` at run time;
  `nix/packages/tauri.nix` wraps `bin/brulion` with `wrapGAppsHook3` and adds `libayatana-appindicator` to
  `LD_LIBRARY_PATH` (and `xdg-utils` to `PATH`). If no tray backend is available on the desktop,
  Brulion starts with its window visible and exits cleanly on close.
* KDE Plasma, XFCE, Cinnamon, Budgie, waybar/swaybar: the tray works out of the box. **GNOME** has
  no tray — it needs the AppIndicator extension:

  ```nix
  environment.systemPackages = [ pkgs.gnomeExtensions.appindicator ];
  services.udev.packages = [ pkgs.gnome-settings-daemon ];
  ```

  and turning it on in the "Extensions" app.
* Notifications are shown by the desktop's notification daemon (graphical desktop environments
  always have one; with a bare window manager e.g. `mako` or `dunst`).
* File and folder dialogs are provided natively through GTK3 / `xdg-desktop-portal`
  (`tauri-plugin-dialog`) — no Qt platform theme environment variables are needed.

### Open with

The desktop entry in `packaging/io.github.januszbit.brulion.desktop` intentionally declares no
general text/Markdown MIME types (`MimeType=x-scheme-handler/brulion;` only) so Brulion never
silently hijacks `.md` or `.txt` files on desktops without a configured default editor. If you want
Brulion to open Markdown files on double-click, register it explicitly with `xdg-mime`:

```sh
xdg-mime default io.github.januszbit.brulion.desktop text/markdown
```

For scripting and `brulion://` automation addresses without opening the GUI, use `brulion-cli uri run`
([CLI.md](CLI.md#brulion-addresses)).

### Web Clipper (browser extension)

The Brulion Web Clipper ([CLIPPER.md](CLIPPER.md)) saves web pages into the notebook through
`brulion-cli`, which the browser starts as a native messaging host. With `programs.brulion.enable`
and `programs.brulion.webClipper = true` (the default), the module installs the native messaging
host manifests from `programs.brulion.cliPackage` (`nix/packages/cli-rs.nix`):

* Chromium-family browsers: `${cliPackage}/share/brulion/native-messaging-hosts/io.github.januszbit.brulion.json`
  linked into `/etc/chromium/native-messaging-hosts`, `/etc/opt/chrome/native-messaging-hosts`,
  `/etc/opt/edge/native-messaging-hosts`, and `/etc/opt/brave/native-messaging-hosts`.
* Firefox (`programs.firefox`): `programs.brulion.cliPackage` is added to
  `programs.firefox.nativeMessagingHosts.packages` (providing
  `lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json`, which also works in Home
  Manager).

A Firefox installed outside `programs.firefox` can be connected per user with
`brulion-cli clip install --browser firefox` (the manifest then names
`/run/current-system/sw/bin/brulion-cli`, which survives upgrades); `clip install --system` is
refused on NixOS — the module manages system-wide manifests. The extension itself is loaded from
its package ([CLIPPER.md](CLIPPER.md#installing)).

### Notes and Syncthing

Notes are plain `.md` files in a chosen folder. Sync with a phone and other
computers through Syncthing on NixOS:

```nix
services.syncthing = {
  enable = true;
  user = "janusz";              # your user
  dataDir = "/home/janusz";
  openDefaultPorts = true;
};
```

You add the notes folder in the Syncthing panel (<http://127.0.0.1:8384>). Alternatively Nextcloud
(WebDAV) in Brulion's sync settings — the desktop app needs no system
configuration for that.

### AI agent (Hermes) and the command line

`brulion-cli` is the standalone pure-Rust command line for scripts and AI agents ([CLI.md](CLI.md)):
it reads and changes notes with the same pure-Rust crates as the desktop app, and `brulion-cli mcp`
offers the commands as MCP tools. It is installed automatically alongside the desktop app by
`programs.brulion.enable` (via `programs.brulion.cliPackage`), or standalone on a headless machine
(e.g. a server or Raspberry Pi with an agent) via **`packages.<system>.brulion-cli`** (alias
`brulion-cli-rs`, built from `nix/packages/cli-rs.nix` with zero Qt or GUI dependencies):

```nix
environment.systemPackages = [ brulion.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli ];
```

The package ships `bin/brulion-cli`, a `bin/brulion-cli-rs` compatibility symlink, the agent skills
at `share/brulion/agent-skills/brulion/SKILL.md` (using Brulion) and
`share/brulion/agent-skills/brulion-extensions/SKILL.md` (creating WASM ABI v2 extensions), and the
Web Clipper native messaging host manifests. Or run it without installing:
`nix run github:janusz-bit/brulion#brulion-cli -- --vault ~/Notatki task list`.

An agent on a different computer than the app gets the notes as a **synced folder** —
through Syncthing (recommended) or the Nextcloud client — and works on its local copy. Example:
Hermes as the user `hermes` on a Raspberry Pi, the folder `/var/lib/hermes/Brulion` shared
from the computer through Syncthing, which on the Pi runs as the same user:

```nix
{ pkgs, lib, brulion, ... }:
let
  brulionCli = brulion.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli;
in
{
  services.syncthing = {
    enable = true;
    user = "hermes";                       # the files belong to the agent
    dataDir = "/var/lib/hermes";
    configDir = "/var/lib/hermes/.config/syncthing";
  };

  services.hermes-agent.mcpServers.brulion = {
    command = lib.getExe brulionCli;
    args = [ "mcp" "--vault" "/var/lib/hermes/Brulion" ];   # + "--read-only": read only
    connect_timeout = 60;                  # the first run indexes the notebook
    timeout = 120;
  };
}
```

You add the `Brulion` folder in the Syncthing panel on both computers (on the Pi e.g. through
`ssh -L 8384:127.0.0.1:8384 pi`). The agent gets the tools `brulion_capture`, `brulion_task_add`,
`brulion_task_list`, `brulion_search`, `brulion_query`, `brulion_journal_append` and others; destructive
commands (replacing a whole page, moving, deleting) appear only with
`--allow-destructive`. Every change by the agent goes into the version history with the description
"Replaced from the command line (agent)" — on the device where `brulion-cli` runs (device state in the
agent user's `~/.local/share/Brulion/Brulion/vaults/<id>`). Guides for AI agents (Agent Skills
format) are in the package: `share/brulion/agent-skills/brulion/SKILL.md` (using Brulion) and
`share/brulion/agent-skills/brulion-extensions/SKILL.md` (authoring WASM extensions).

**Reminders** added by the agent ring where the app runs: on the computer (in the
tray, `autostart = true`) and on the phone, once the app sees the change. `brulion-cli` itself
never starts reminders and does not change the app's settings; it syncs only in `acp serve
--nextcloud` (below, "AI agents for the phone").

## Remote MCP server (`services.brulion-mcp`)

`brulion-cli mcp serve` ([CLI.md](CLI.md#remote-mcp-server)) as a hardened system service: the
notebook on this machine — typically the copy Syncthing keeps — becomes a custom connector for
claude.ai, the Claude apps on the phone and the desktop, and ChatGPT. You sign in once per app with
your own password and decide on a consent page whether the app may only read or also write.

```nix
{
  services.brulion-mcp = {
    enable = true;
    vault = "/var/lib/syncthing/Notatki";
    publicUrl = "https://notes.example.com";     # what the apps reach; paste …/mcp into them
    # readOnly = false;                          # let the owner allow writing, app by app
    # user = config.services.syncthing.user;     # to write the files Syncthing keeps
    # passwordFile = config.age.secrets.brulion-mcp.path;   # else: sudo brulion-mcp password
  };

  # HTTPS in front of 127.0.0.1:8780 — Caddy gets the certificate by itself:
  services.caddy = {
    enable = true;
    virtualHosts."notes.example.com".extraConfig = "reverse_proxy 127.0.0.1:8780";
  };
  networking.firewall.allowedTCPPorts = [ 80 443 ];
}
```

Then, once (unless `passwordFile` is set):

```sh
sudo brulion-mcp password        # typed twice; kept as a salted hash in /var/lib/brulion-mcp
sudo brulion-mcp clients         # the apps connected, later
sudo brulion-mcp revoke --all    # end connections (also: revoke <bgr_…>)
```

and add `https://notes.example.com/mcp` in claude.ai (Settings → Connectors → Add custom
connector) or in ChatGPT (developer mode: a new MCP app with OAuth); the step-by-step guide for
both is in [CLI.md](CLI.md#setting-it-up).

**A home machine without a public address**: let a tunnel give it one, the server stays on
`127.0.0.1` — Tailscale Funnel (`services.tailscale.enable = true;`, then once
`sudo tailscale funnel --bg 8780` and `publicUrl = "https://<machine>.<tailnet>.ts.net";`) or a
Cloudflare Tunnel (`services.cloudflared`, ingress `http://127.0.0.1:8780`). With nginx instead of
Caddy: `locations."/".proxyPass = "http://127.0.0.1:8780";` with `proxy_buffering off;` in its
`extraConfig`, on a virtual host with `enableACME` and `forceSSL`.

**HTTPS without a proxy**: `tls = { certFile = …; keyFile = …; };` with `listenAddress =
"0.0.0.0"` and `openFirewall = true` (a port below 1024 gets `CAP_NET_BIND_SERVICE`). With ACME let
the service read the certificate (`security.acme.certs."notes.example.com".group =
"brulion-mcp";`); renewed certificates are taken without a restart.

The service: user `brulion-mcp` (or `user`), its state in `/var/lib/brulion-mcp` (the server's
state file `mcp-remote.json` — the password hash, the registered apps, the connections with
hashes of their tokens — and the notebook's device state: version history, index cache), the
password file handed over as a systemd credential, and hardening: `ProtectSystem=strict`, home
directories hidden (`ProtectHome=tmpfs`) except the notebook bound in (read-only unless `readOnly =
false`), `NoNewPrivileges`, `PrivateTmp`, `PrivateDevices`, `MemoryDenyWriteExecute`, a system
call filter, only IP and local sockets, no capabilities. `brulion-mcp` (the admin command) runs
`brulion-cli mcp password | clients | revoke` as the service's user on its notebook and state file.

### `services.brulion-mcp` options

| Option | Default | Description |
|---|---|---|
| `enable` | `false` | runs `brulion-cli mcp serve` as `brulion-mcp.service` |
| `package` | the flake's pure-Rust `brulion-cli` | a package providing `bin/brulion-cli` |
| `vault` | — | the notebook folder; the service user must read it (and write it unless `readOnly`) |
| `listenAddress` | `"127.0.0.1"` | the address it listens on; another one needs `publicUrl` |
| `port` | `8780` | the port |
| `publicUrl` | `null` | the address the apps reach (`https://…`; the endpoint is this + `/mcp`); `null`: this machine only |
| `passwordFile` | `null` | a file with the password or its hash (`brulion-cli mcp password --print-hash`), outside the Nix store; `null`: `sudo brulion-mcp password` |
| `readOnly` | `true` | no app may change notes |
| `allowDestructive` | `false` | the destructive tools (replace, move, delete pages) for apps allowed to write |
| `tls` | `null` | `{ certFile; keyFile; }` — HTTPS without a proxy |
| `allowedOrigins` | `[ ]` | origins of browser-based MCP clients (CORS), e.g. the MCP Inspector |
| `allowedHosts` | `[ ]` | more `Host` names, for a proxy that rewrites it |
| `user`, `group` | `"brulion-mcp"` | who it runs as (the default user and group are created) |
| `openFirewall` | `false` | open `port` in the firewall (when not listening on loopback) |
| `extraArgs` | `[ ]` | more options of `mcp serve` |

The flake's check `checks.<system>.nixos-module` evaluates the module with the server and builds
its unit and admin command; `checks.x86_64-linux.web-vm` runs it in a virtual machine: sign-in,
consent, tokens, a tool call and `brulion-mcp revoke` against the hardened service.

## AI agents for the phone (`services.brulion-acp`)

The app's AI chat can be answered by an AI agent of your own — Antigravity (`agy acp`), Claude Code, Codex, OpenCode
(docs/UI.md "AI agents (ACP)") — with the subscription its own program signs in to. A phone starts
no programs, so `brulion-cli acp serve` ([CLI.md](CLI.md#ai-agents-for-other-devices)) runs the agent
on a machine of yours instead, in that machine's copy of the notebook, and the app on the phone
talks to it: *Settings → AI → AI agents → Add → An agent on another computer*. The agent's
files, commands and Brulion's MCP tools are that machine's; the phone may sleep while it works.

**Reach it only in your own network.** A paired phone drives an agent that runs commands on the
machine; the service runs as a user of its own with nothing else to lose, and its address should be
one only your devices reach — a tailnet (Tailscale or your own headscale) or a VPN, never the open
internet. On a tailnet with MagicDNS and an ACME certificate (as Nextcloud is served there):

```nix
{ config, lib, pkgs, ... }:
{
  services.brulion-acp = {
    enable = true;
    agents.claude = { name = "Claude Code"; command = lib.getExe pkgs.claude-agent-acp; };
    # agents.antigravity = { name = "Antigravity"; command = "agy acp"; };
    # agents.codex = { name = "Codex"; command = lib.getExe pkgs.codex-acp; };
    path = with pkgs; [ bashInteractive coreutils findutils gnugrep gnused git ripgrep claude-code ];
    publicUrl = "https://agent.example.com";        # what `brulion-acp pair` shows the phone
    # The notebook: its own copy, synced with your Nextcloud as one more device of it
    # (or `vault = "/var/lib/syncthing/Notatki";` for a copy Syncthing keeps).
    nextcloud = {
      url = "https://nextcloud.example.com";
      user = "jan";
      folder = "Brulion";                           # as in the app's sync settings
      passwordFile = config.age.secrets.brulion-acp-nextcloud.path;   # an app password
    };
  };

  # HTTPS in front of 127.0.0.1:8790, on the tailnet address only.
  services.nginx.virtualHosts."agent.example.com" = {
    listenAddresses = [ "100.64.0.1" ];
    forceSSL = true;
    useACMEHost = "agent.example.com";
    locations."/" = {
      proxyPass = "http://127.0.0.1:8790";
      extraConfig = ''
        proxy_buffering off;          # a receive waits up to 30 s for the agent
        proxy_read_timeout 90s;
        client_max_body_size 16m;     # pictures of a prompt
      '';
    };
  };
  networking.firewall.interfaces.tailscale0.allowedTCPPorts = [ 443 ];
}
```

Simpler in a tailnet, without a proxy and without a code for your own devices
(`acp serve --tailscale`, [CLI.md](CLI.md#in-a-tailnet)): it listens on the machine's tailnet
address, gives the phone its MagicDNS name, and a phone of the machine's own tailnet user pairs with
nothing typed — tailscaled vouches for it (plain HTTP: the tailnet encrypts it):

```nix
{
  services.tailscale.enable = true;
  services.brulion-acp = {
    enable = true;
    agents.claude = { name = "Claude Code"; command = lib.getExe pkgs.claude-agent-acp; };
    tailscale = true;              # http://<machine>.<tailnet>.ts.net:8790
    # tailnetUsers = [ "ola@github" ];   # more users whose devices pair without a code
    openFirewall = true;           # port 8790 on tailscale0 only
  };
}
```

On a desktop the app does the same without a service: Settings → AI → AI agents → **Share
agents with the phone** (docs/UI.md "AI agents (ACP)").

Then, once:

```sh
sudo brulion-acp login claude    # the agent's own sign-in as the service's user: /login, a subscription
sudo brulion-acp pair            # a QR code for the phone's camera, and the code (10 minutes, one device)
sudo brulion-acp clients         # the paired devices, later
sudo brulion-acp revoke --all    # unpair (also: revoke <dev_…>): the token stops working at once
```

`brulion-acp login <program> …` runs any program of `path` as the service's user with its home
(`/var/lib/brulion-acp`), where the agents keep their sign-in (Claude Code: `~/.claude`). The agents
are pinned by nixpkgs rather than fetched by `npx` when they start.

The service: user `brulion-acp` (or `user`), its state in `/var/lib/brulion-acp` (the state file
`acp-remote.json` — the paired devices with hashes of their tokens, the code waiting —, the
notebook's device state, the agents' homes, and `notebook/`, the notebook's own copy when `vault`
is not set), a private runtime folder `/run/brulion-acp` (`XDG_RUNTIME_DIR`: the socket through
which the agents' tools reach the app on the phone — its live tools when the phone lets the agent
change the app, [CLI.md](CLI.md#live-changes) — and the screenshots they take of it), the
Nextcloud password as a systemd credential, `KillMode=control-group` (the agents
and their commands end with it), and the hardening an agent leaves room for: `ProtectSystem=strict`,
home directories hidden (`ProtectHome=tmpfs`) except a `vault` bound in, `NoNewPrivileges`,
`PrivateTmp`, `PrivateDevices`, no capabilities — but no `MemoryDenyWriteExecute` (Node.js) and
no system call filter or namespace restriction (the agents run programs and may sandbox them).

### `services.brulion-acp` options

| Option | Default | Description |
|---|---|---|
| `enable` | `false` | runs `brulion-cli acp serve` as `brulion-acp.service` |
| `package` | the flake's pure-Rust `brulion-cli` | a package with `bin/brulion-cli` |
| `agents` | `{ }` | `<id> = { name; command; }` — the agents a device may start, by id |
| `path` | bash, coreutils, findutils, grep, sed, git | programs on the agents' PATH (and of `brulion-acp login`) |
| `vault` | `null` | the notebook folder; `null`: `/var/lib/brulion-acp/notebook`, the service's own copy |
| `nextcloud` | `null` | `{ url; user; folder ? "Brulion"; passwordFile; interval ? 300; deviceName ? null; }` — keep the notebook in sync with Nextcloud |
| `tools` | `true` | sessions get Brulion's MCP server |
| `listenAddress` | `"127.0.0.1"` | the address it listens on; another one needs `publicUrl` (not used with `tailscale`) |
| `tailscale` | `false` | serve in the machine's tailnet (`--tailscale`): its tailnet address and MagicDNS name, its own user's devices paired without a code |
| `tailnetUsers` | `[ ]` | more tailnet logins whose devices pair without a code (with `tailscale`) |
| `port` | `8790` | the port |
| `publicUrl` | `null` | the address the phone reaches (`https://…`) |
| `tls` | `null` | `{ certFile; keyFile; }` — HTTPS without a proxy |
| `allowedHosts` | `[ ]` | more `Host` names, for a proxy that rewrites it |
| `allowedOrigins` | `[ ]` | sites of Brulion in a browser that may use the agents (CORS) |
| `user`, `group` | `"brulion-acp"` | who it runs as (the default user and group are created) |
| `openFirewall` | `false` | open `port` (with `tailscale`: on `tailscale0` only) |
| `extraArgs` | `[ ]` | more options of `acp serve` |

`checks.<system>.nixos-module` evaluates the module with the service and builds its unit and admin
command; `checks.x86_64-linux.acp-vm` runs it in virtual machines with a scripted agent
(`scripts/ux-bench/fake-agent.mjs`): the hardening as configured and in force, `brulion-acp
pair | clients | revoke | login`, a device on another machine pairing and running a turn of the agent,
the Nextcloud app password read from the service's credentials only, and the firewall (`openFirewall`,
with `tailscale` on `tailscale0` only).

## The browser version on your own server (`services.brulion-web`)

The module serves the Rust WebAssembly + React/Vite browser edition through nginx: the correct
MIME type `application/wasm` (streaming compilation), precompressed files (gzip and brotli,
`wasm/brulion_wasm_bg.wasm` about 3× smaller), immutable caching for Vite's hashed `assets/` and
revalidated caching for entrypoints, and optionally a reverse proxy to Nextcloud's WebDAV (no CORS
problems). Details of the browser WASM shell: [WASM.md](WASM.md) and
[RELEASE_TAURI.md](RELEASE_TAURI.md).

### Where to get the files

The browser bundle is packaged outside Nix by `scripts/wasm-web-pack.sh` and attached to every
GitHub release by `.github/workflows/tauri-release.yml`. There are two ways to supply it:

1. **A release from GitHub** (recommended): every release includes
   `brulion-web-wasm-<version>.zip`. The module fetches and unpacks it via `nix/packages/web-release.nix`:

   ```nix
   services.brulion-web.release = {
     version = "0.39.1";
     hash = "";   # the first build fails and prints the right hash: "got: sha256-…"
   };
   ```

   Pre-releases (tag with a suffix) — `release.tag = "v0.39.1-rc.1";` (the archive still carries
   version `0.39.1`).
2. **Your own build** with `scripts/wasm-web-pack.sh` (staged directory `dist-wasm-web/site/`; set
   `BRULION_BASE="./"` or `BRULION_BASE="/notatki/"` when serving under a non-root `basePath`):
   * `services.brulion-web.package = ./dist-wasm-web/site;` — a copy goes into the Nix store (in a
     flake the directory must be tracked by git), with precompressed `.gz`/`.br` files;
   * or an absolute path outside the store as a string, e.g. `package = "/srv/brulion-web";` —
     nginx serves the directory directly (on-the-fly gzip compression), and updating the files
     (`rsync`) does not need `nixos-rebuild`. The directory must be readable by the `nginx` user.

### Example

```nix
{
  services.brulion-web = {
    enable = true;
    release = { version = "0.39.1"; hash = "sha256-…"; };
    hostName = "notatki.example.com";
    nextcloudUrl = "https://cloud.example.com";   # optional, below
    openFirewall = true;
  };

  # TLS and the other host settings — directly in nginx:
  services.nginx.virtualHosts."notatki.example.com" = {
    enableACME = true;
    forceSSL = true;
  };
  security.acme = {
    acceptTerms = true;
    defaults.email = "ja@example.com";
  };
}
```

Browsers allow persistent IndexedDB storage, notifications, and PWA installation only over
**HTTPS** or on `localhost` — on a server, turn on TLS.

### `services.brulion-web` options

| Option | Default | Description |
|---|---|---|
| `enable` | `false` | serves Brulion's Rust+WASM + React/Vite web build through nginx |
| `package` | `null` | directory with the browser build (`index.html`, `wasm/brulion_wasm.js`, `wasm/brulion_wasm_bg.wasm`, `assets/`…): a path/derivation in the store or a string with a path outside the store; takes precedence over `release` |
| `release` | `null` | `{ version; hash; tag ? null; }` — fetches `brulion-web-wasm-<version>.zip` from a GitHub release |
| `hostName` | `"localhost"` | name of the nginx virtual host; TLS, ACME, addresses and ports are set in `services.nginx.virtualHosts.<hostName>` |
| `basePath` | `"/"` | the app's URL path, e.g. `"/notatki/"` (starts and ends with `/`); for a non-root path build with `BRULION_BASE="./"` or `BRULION_BASE="<basePath>"` in `scripts/wasm-web-pack.sh`; `/notatki` redirects `301` to `/notatki/` |
| `nextcloudUrl` | `null` | address of the Nextcloud to which nginx forwards WebDAV (below) |
| `maxUploadSize` | `"512M"` | the largest file uploaded through the WebDAV proxy |
| `precompress` | `true` | `.gz`/`.br` files next to the originals, computed once at build time (`nix/packages/web-site.nix`, store packages only) |
| `brotli` | `true` | also serves brotli (`pkgs.nginxModules.brotli`, about 30% smaller than gzip for `wasm/brulion_wasm_bg.wasm`) |
| `contentSecurityPolicy` | `null` | the `Content-Security-Policy` header; test in the browser console before turning it on (`wasm/brulion_wasm_bg.wasm` needs `'wasm-unsafe-eval'` in `script-src`) |
| `frameAncestors` | `"'self'"` | who may show the app inside a frame: a `Content-Security-Policy: frame-ancestors …` header of its own (and `X-Frame-Options: SAMEORIGIN` for the default), preventing clickjacking; name another origin for a site of your own that embeds Brulion (`"'self' https://cloud.example.com"`), `null` sends neither header |
| `openFirewall` | `false` | opens the host's ports (80, with TLS also 443) |

Headers: Vite's content-hashed files under `assets/` and any URL with `?v=<hash>` receive
`Cache-Control: public, max-age=31536000, immutable`; everything else (`index.html`,
`wasm/brulion_wasm.js`, `wasm/brulion_wasm_bg.wasm`, icons) receives `no-cache`, revalidated on
every use (a `304` response when unchanged — nixpkgs' nginx derives the ETag from the Nix store
path hash, so a new version always gets a new ETag). In addition `X-Content-Type-Options: nosniff`
and `Referrer-Policy: no-referrer`.

### Nextcloud without CORS problems

The browser version connects to WebDAV from the page, and the browser blocks requests to
another server unless that server allows CORS — Nextcloud does not. With `nextcloudUrl` nginx
forwards the path `<Nextcloud path>/remote.php/dav/` of Brulion's host to Nextcloud under the same
path (WebDAV responses with `/…/remote.php/dav/files/…` addresses then match the
addresses the app asked for).

In Brulion (sync settings → Nextcloud) enter **Brulion's address** as the server address
instead of Nextcloud's, e.g. `https://notatki.example.com` instead of
`https://cloud.example.com`. If Nextcloud runs under a subpath
(`nextcloudUrl = "https://example.com/nextcloud"`), append it:
`https://notatki.example.com/nextcloud`. Login: user name and an **app password**
(Nextcloud → Settings → Security). Nextcloud's cookies are not forwarded —
Brulion authenticates every request. Nextcloud's HTTPS certificate is verified (system
CAs).

* nginx resolves Nextcloud's name at startup; if DNS is sometimes unavailable then, set
  `services.nginx.proxyResolveWhileRunning = true;` and `services.nginx.resolver.addresses`.
* Nextcloud on **the same server**: instead of the proxy, give Nextcloud's host as `hostName`
  and a subpath, e.g.
  `services.brulion-web = { hostName = config.services.nextcloud.hostName; basePath = "/brulion/"; };`
  — the app and Nextcloud then have the same origin, `nextcloudUrl` is not needed, and in
  Brulion you enter Nextcloud's usual address.
* The desktop and Android apps are not subject to CORS — there it is always Nextcloud's usual address.

## Working on the code

```sh
nix develop                                   # Rust (Linux/Android/Windows/WASM), cargo-deny, Node 22, nixfmt, GTK3/WebKitGTK
(cd rust && cargo test --workspace)           # pure-Rust core & CLI tests
npm --prefix web ci && npm --prefix web run check   # TypeScript + oxlint + Vitest
(cd src-tauri && cargo test --locked --workspace)   # Tauri v2 shell & IPC contract tests
npm --prefix web run tauri -- dev             # run Tauri desktop shell against Vite dev server
```

Whenever dependencies in `web/package-lock.json` change, refresh the normalized npm dependency
hash in `nix/packages/tauri-npm-deps.nix` and commit both files together:

```sh
scripts/update-nix-npm-hash.sh
```

Routine release version bumps do not require updating `nix/packages/tauri-npm-deps.nix` because both
`nix/packages/tauri-npm-deps.nix` and `nix/packages/tauri.nix` normalize the root version fields in
`web/package-lock.json` to `"0.0.0"` before hashing. Details and rules: `CLAUDE.md`,
[ARCHITECTURE.md](ARCHITECTURE.md), [TAURI.md](TAURI.md), [WASM.md](WASM.md).

Nix commands:

```sh
nix build .#brulion -L                        # Tauri v2 desktop app -> ./result (alias: .#brulion-tauri)
nix build .#brulion-cli -L                    # pure-Rust brulion-cli -> ./result (alias: .#brulion-cli-rs)
nix run .#brulion-android-sign -- dist-android-tauri/brulion-<ver>-tauri.apk   # sign an APK/AAB at run time
nix flake check -L --no-build                 # evaluate every flake output and check
nix flake check -L                            # packages, tests, NixOS module, formatting, VM test (x86_64)
nix build -L .#checks.x86_64-linux.nixos-module   # NixOS module evaluation & nginx/systemd checks only
nix build -L .#checks.x86_64-linux.web-vm     # full NixOS VM test (x86_64 with KVM)
nix build -L .#checks.x86_64-linux.acp-vm     # services.brulion-acp in NixOS VMs (x86_64 with KVM)
nix fmt                                       # format all .nix files (nixfmt)
```

What `nix flake check` checks (also verified in CI by `.github/workflows/nix-rust.yml`; its
`nixos-vm` job runs the VM tests under KVM, on the same paths and nightly):

| Check | What it does |
|---|---|
| `brulion` | builds the Tauri v2 desktop app (`nix/packages/tauri.nix`) with `doCheck = true`, runs `cargo test --workspace` (including IPC checks against `docs/TAURI.md`), and runs `desktop-file-validate` on the installed `.desktop` file |
| `brulion-cli` | builds the pure-Rust CLI (`nix/packages/cli-rs.nix`) and runs `installCheckPhase`: `brulion-cli` / `brulion-cli-rs` version, `init`, natural-date `capture`, `info`, `help`, agent skills (`brulion` and `brulion-extensions`), and Firefox/Chromium Web Clipper native messaging manifests |
| `nixos-module` | evaluates minimal NixOS configurations with `programs.brulion` (+ autostart & Web Clipper), `services.brulion-web` (+ Nextcloud proxy, `basePath`, `release`, `frameAncestors`, missing-package assertion), `services.brulion-mcp`, and `services.brulion-acp`; validates `nginx.conf` (`gixy`), the autostart entry (`desktop-file-validate`), systemd units, and admin wrappers |
| `pre-commit` | runs `git-hooks-nix` hooks: `nixfmt`, `statix`, `deadnix`, and `gitleaks` |
| `web-vm` (x86_64 only, needs KVM) | boots a NixOS VM testing `services.brulion-web` (MIME types, gzip/brotli precompression, cache headers & ETag, `basePath` redirect, Nextcloud WebDAV proxy with Polish paths, cookie stripping, and large `PUT`), `programs.brulion` (`brulion`, `brulion-cli`, desktop/autostart files), and `services.brulion-mcp` (hardened systemd service, password, OAuth sign-in, write tool call, revoke) |
| `acp-vm` (x86_64 only, needs KVM) | boots NixOS VMs testing `services.brulion-acp` with the scripted agent `scripts/ux-bench/fake-agent.mjs`: the unit's hardening (`systemctl show` and `/proc` of the server and its agent), `brulion-acp` (root only, `pair`, `clients`, `revoke`, `login`), pairing a device with a Polish name from another machine, a whole agent turn in a notebook with a Polish name, the pairing kept across a restart and refused once revoked, `KillMode`, the Nextcloud app password from `%d` (sent to a fake Nextcloud, nowhere else), and the firewall (`openFirewall`; with `tailscale`, `tailscale0` only) |

**Constrained dev machines (e.g. Raspberry Pi 4, 3.7 GB RAM) must not run heavy local builds** —
stick to lightweight checks locally (`nix fmt`, `nix flake check --no-build`) and let
`.github/workflows/nix-rust.yml` or a full x86_64 workstation run `nix build` and `nix flake check`.

### Files

| Path | Contents |
|---|---|
| `flake.nix`, `flake.lock` | `flake-parts` + `import-tree ./nix/modules` entrypoint; pinned `nixpkgs`, `flake-parts`, `import-tree`, `git-hooks-nix`, and `rust-overlay` |
| `nix/modules/default.nix` | flake skeleton: systems, `overlays.default`, `nixosModules.{default,brulion}`, per-system `packages`, `apps`, `formatter`, `pre-commit`, `devShells.default`, and `checks` |
| `nix/modules/options.nix` | pure NixOS option declarations (`flake.modules.nixos.options`: `programs.brulion`, `services.brulion-{web,mcp,acp}`) — zero implementation logic |
| `nix/modules/impl/` | pure NixOS implementations (`desktop.nix`, `web.nix`, `mcp.nix`, `acp.nix` — zero `options =` declarations) |
| `nix/packages/default.nix` | repository package set (`local`, `brulion-android-sign`, `rust-toolchain`) and `rustToolchain` helper |
| `nix/packages/tauri.nix` | Tauri v2 desktop app (`packages.<system>.brulion`, `default`, `brulion-tauri`; reads version from `src-tauri/tauri.conf.json`) |
| `nix/packages/tauri-npm-deps.nix` | fixed-output npm dependency cache for `web/package-lock.json` (updated with `scripts/update-nix-npm-hash.sh`) |
| `nix/packages/cli-rs.nix` | standalone pure-Rust `brulion-cli` (`packages.<system>.brulion-cli`, `brulion-cli-rs`; reads version from `rust/Cargo.toml`) |
| `nix/packages/blood-toolchain.nix` | pinned `anomalyco/blood` `v0.0.30` offline compiler toolchain (`packages.<system>.blood-toolchain`) |
| `nix/packages/native-gtk4.nix` | native Linux GTK4 / Libadwaita shell (`packages.<system>.brulion-gtk4`, `brulion-native`) |
| `nix/packages/ci-app.nix`, `ci-app-wrap.nix`, `desktop-runtime-inputs.nix` | CI desktop binary Nix wrapper and shared Linux runtime library list |
| `nix/packages/rust-sources.nix` | filters `rust/` without the superseded `atrament-*` workspace |
| `nix/packages/android-sign.nix` | `packages.<system>.brulion-android-sign`: runtime APK/AAB signing helper (keystores never enter the Nix store) |
| `nix/packages/web-release.nix` | fetches `brulion-web-wasm-<version>.zip` from a GitHub release |
| `nix/packages/web-site.nix` | copies a Rust+WASM browser build with precompressed `.gz`/`.br` files |
| `nix/tests/` | `module-eval.nix`, `web-vm.nix`, `acp-vm.nix`, `fake-web-build.nix` (stand-in Rust+WASM site for tests), `mcp-flow.py`, `acp-flow.py` |
| `packaging/` | `io.github.januszbit.brulion.desktop`, `.metainfo.xml`, 256 px PNG icon, `agent/brulion/` and `agent/brulion-extensions/` (AI agent skills) |

The PNG icon is generated from `assets/logo.svg`; after a logo change:

```sh
nix shell nixpkgs#librsvg nixpkgs#optipng -c sh -c '
  rsvg-convert -w 256 -h 256 assets/logo.svg \
    -o packaging/icons/hicolor/256x256/apps/io.github.januszbit.brulion.png &&
  optipng -o5 -strip all packaging/icons/hicolor/256x256/apps/io.github.januszbit.brulion.png'
```

You can check the desktop files locally without building:

```sh
nix shell nixpkgs#desktop-file-utils nixpkgs#appstream -c sh -c '
  desktop-file-validate packaging/io.github.januszbit.brulion.desktop &&
  appstreamcli validate --no-net packaging/io.github.januszbit.brulion.metainfo.xml'
```

## Troubleshooting

* **No icon in the tray** — see "Tray, autostart, notifications" (GNOME needs the AppIndicator
  extension; `nix/packages/tauri.nix` automatically wraps `libayatana-appindicator` in `LD_LIBRARY_PATH`).
* **Run `brulion`, not `bin/.brulion-wrapped`** — `wrapGAppsHook3` sets the GTK3, WebKitGTK,
  GSettings schema, `libayatana-appindicator`, and `xdg-utils` environment paths.
* **Build fails with `brulion-web-npm-deps` hash mismatch** — `web/package-lock.json` dependencies
  changed without updating `nix/packages/tauri-npm-deps.nix`; run `scripts/update-nix-npm-hash.sh` and commit
  both files together.
* **Browser version: `hash mismatch` with `release`** — a new version has a new
  `brulion-web-wasm-<version>.zip`: enter the hash from the message (`got: sha256-…`).
* **nginx does not start: `host not found in upstream`** — DNS unavailable at startup, see
  `proxyResolveWhileRunning` above.
