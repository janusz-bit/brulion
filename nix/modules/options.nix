# Pure NixOS option declarations for Brulion (`programs.brulion`, `services.brulion-web`,
# `services.brulion-mcp`, `services.brulion-acp`), separated from implementations
# (`nix/modules/impl/`). Zero implementation logic lives here.
{ self, ... }:
{
  flake.modules.nixos.options =
    { lib, pkgs, ... }:
    let
      inherit (lib)
        literalExpression
        mkEnableOption
        mkOption
        types
        ;

      appId = "io.github.januszbit.brulion";
      inherit (pkgs.stdenv.hostPlatform) system;

      fallbackRustToolchain = pkgs.symlinkJoin {
        name = "brulion-rust-toolchain";
        paths = [
          pkgs.cargo
          pkgs.rustc
        ];
      };
      defaultPackage =
        if self.packages ? ${system} then
          self.packages.${system}.default
        else
          pkgs.callPackage ../packages/tauri.nix { rustToolchain = fallbackRustToolchain; };
      defaultCliPackage =
        if self.packages ? ${system} then
          self.packages.${system}.brulion-cli
        else
          pkgs.callPackage ../packages/cli-rs.nix { rustToolchain = fallbackRustToolchain; };
    in
    {
      key = "brulion:nixos:options";

      options = {
        programs.brulion = {
          enable = mkEnableOption "Brulion, an offline-first Markdown notes app (desktop version)";

          package = mkOption {
            type = types.package;
            default = defaultPackage;
            defaultText = literalExpression "brulion.packages.\${pkgs.stdenv.hostPlatform.system}.default";
            description = ''
              The Brulion desktop package. Defaults to this flake's Tauri v2 package (`brulion`),
              built with the nixpkgs the flake input uses (`inputs.brulion.inputs.nixpkgs.follows = "nixpkgs"`
              builds it with the system's nixpkgs). Set to `pkgs.brulion-gtk4` (or `pkgs.brulion-native`
              via `overlays.default`, or `brulion.packages.''${system}.brulion-gtk4`) to use the native
              Linux GTK4 / Libadwaita shell.
            '';
          };

          cliPackage = mkOption {
            type = types.package;
            default = defaultCliPackage;
            defaultText = literalExpression "brulion.packages.\${pkgs.stdenv.hostPlatform.system}.brulion-cli";
            description = ''
              The standalone pure-Rust `brulion-cli` package installed alongside the desktop app and
              used for the Web Clipper's native messaging host manifests.
            '';
          };

          autostart = mkOption {
            type = types.bool;
            default = false;
            description = ''
              Start Brulion hidden in the system tray when a graphical session starts, so that
              reminders and alarms fire while its window is closed: an XDG autostart entry
              {file}`/etc/xdg/autostart/${appId}.desktop` running `brulion --hidden`. Users can
              turn it off for themselves in their desktop's autostart settings. Needs a desktop with
              a system tray (StatusNotifierItem); on GNOME install the AppIndicator extension.
            '';
          };

          webClipper = mkOption {
            type = types.bool;
            default = true;
            description = ''
              Connect the browsers to the Brulion Web Clipper extension (docs/CLIPPER.md): the native
              messaging host manifest naming the package's brulion-cli in
              {file}`/etc/chromium/native-messaging-hosts`, {file}`/etc/opt/chrome/native-messaging-hosts`,
              {file}`/etc/opt/edge/native-messaging-hosts` and {file}`/etc/opt/brave/native-messaging-hosts`,
              and the package in `programs.firefox.nativeMessagingHosts.packages` (Firefox of
              `programs.firefox`). A Firefox installed otherwise is connected per user with
              `brulion-cli clip install --browser firefox`.
            '';
          };
        };

        services = {
          brulion-web = {
            enable = mkEnableOption "the Brulion browser version (Rust WebAssembly + React/Vite), served by nginx";

            package = mkOption {
              type = types.nullOr types.path;
              default = null;
              example = literalExpression ''
                pkgs.fetchzip {
                  url = "https://github.com/janusz-bit/brulion/releases/download/v0.39.1/brulion-web-wasm-0.39.1.zip";
                  hash = "sha256-…";
                  stripRoot = false;
                }
              '';
              description = ''
                The static browser build: a directory with `index.html`, `wasm/brulion_wasm.js`,
                `wasm/brulion_wasm_bg.wasm`, `assets/`… — `dist-wasm-web/site/` made by
                `scripts/wasm-web-pack.sh`, or the unpacked `brulion-web-wasm-<version>.zip` of a GitHub
                release. A store path (a derivation or a path literal such as `./dist-wasm-web/site`) is
                copied with precompressed files ({option}`services.brulion-web.precompress`); an absolute
                path outside the store as a string (e.g. `"/srv/brulion-web"`) is served as it is and may
                be replaced at any time (nginx must be able to read it). Takes precedence over
                {option}`services.brulion-web.release`.
              '';
            };

            release = mkOption {
              type = types.nullOr (
                types.submodule {
                  options = {
                    version = mkOption {
                      type = types.strMatching "[0-9]+\\.[0-9]+\\.[0-9]+";
                      example = "0.39.1";
                      description = "Version of the GitHub release (`brulion-web-wasm-<version>.zip`).";
                    };
                    tag = mkOption {
                      type = types.nullOr types.str;
                      default = null;
                      example = "v0.39.1-rc.1";
                      description = "Release tag, if not `v<version>` (pre-releases).";
                    };
                    hash = mkOption {
                      type = types.str;
                      default = "";
                      example = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
                      description = ''
                        Hash of the unpacked zip (`fetchzip`). Leave it empty once: the build fails
                        and prints the right value (`got: sha256-…`).
                      '';
                    };
                  };
                }
              );
              default = null;
              example = {
                version = "0.39.1";
                hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
              };
              description = ''
                Serve the browser build of a GitHub release of Brulion
                (`https://github.com/janusz-bit/brulion/releases`), fetched at build time.
              '';
            };

            hostName = mkOption {
              type = types.str;
              default = "localhost";
              example = "notatki.example.com";
              description = ''
                Name of the nginx virtual host that serves Brulion. TLS, ACME, listen addresses and
                other settings belong to that host:
                {option}`services.nginx.virtualHosts.<hostName>` (e.g. `enableACME` and `forceSSL`).
                Browsers allow service workers, and so offline use and installing the app, only over
                HTTPS or on `localhost`. It can be an existing host, e.g. Nextcloud's
                ({option}`services.nextcloud.hostName`) with a {option}`services.brulion-web.basePath`
                such as `/brulion/`: the web app and Nextcloud are then the same origin and no proxy
                ({option}`services.brulion-web.nextcloudUrl`) is needed.
              '';
            };

            basePath = mkOption {
              type = types.strMatching "/([A-Za-z0-9._~-]+/)*";
              default = "/";
              example = "/notatki/";
              description = ''
                URL path under which Brulion is served; starts and ends with `/`. For a non-root path,
                build the bundle with `BRULION_BASE="./"` (relative URLs) or `BRULION_BASE="<basePath>"`
                in `scripts/wasm-web-pack.sh`.
              '';
            };

            nextcloudUrl = mkOption {
              type = types.nullOr (types.strMatching "https?://[A-Za-z0-9.:_-]+(/[A-Za-z0-9._~%/-]*)?");
              default = null;
              example = "https://cloud.example.com";
              description = ''
                Address of a Nextcloud server to reach through this host. Browsers block WebDAV
                requests from the web app to another server unless that server allows CORS, which
                Nextcloud does not. When set, nginx forwards `<path>/remote.php/dav/` of this host to
                the same path on Nextcloud (`<path>` is the path part of this URL, usually empty), so
                in the web app you enter this host's address (plus `<path>`) as the Nextcloud server,
                e.g. `https://notatki.example.com` instead of `https://cloud.example.com`. Cookies are
                not passed through: Brulion authenticates every request (use an app password). HTTPS
                certificates of Nextcloud are verified against the system's CA bundle.
              '';
            };

            maxUploadSize = mkOption {
              type = types.str;
              default = "512M";
              description = "Largest file the WebDAV proxy accepts in one request (nginx `client_max_body_size`).";
            };

            precompress = mkOption {
              type = types.bool;
              default = true;
              description = ''
                Store gzip (and with {option}`services.brulion-web.brotli` brotli) compressed copies of
                the text and WebAssembly files next to them at build time, served by nginx's
                `gzip_static`/`brotli_static` (`wasm/brulion_wasm_bg.wasm` shrinks about 3x, compressing
                once at the highest level instead of on every request). Only for packages in the Nix
                store; otherwise nginx compresses on the fly (gzip).
              '';
            };

            brotli = mkOption {
              type = types.bool;
              default = true;
              description = ''
                Also serve brotli (about 30 % smaller than gzip for `wasm/brulion_wasm_bg.wasm`). Adds
                `pkgs.nginxModules.brotli` to {option}`services.nginx.additionalModules`, as
                {option}`services.nginx.recommendedBrotliSettings` does (the default nginx with that
                module is in the NixOS binary cache).
              '';
            };

            contentSecurityPolicy = mkOption {
              type = types.nullOr types.str;
              default = null;
              example = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self' https:; img-src 'self' data: blob: https:; style-src 'self' 'unsafe-inline'; font-src 'self' data:; object-src 'none'; base-uri 'self'; frame-ancestors 'self'";
              description = ''
                `Content-Security-Policy` header for the app, or `null` for none. Test a policy in the
                browser's console before using it: `wasm/brulion_wasm_bg.wasm` needs
                `'wasm-unsafe-eval'` in `script-src`.
              '';
            };

            frameAncestors = mkOption {
              type = types.nullOr types.str;
              default = "'self'";
              example = "'self' https://cloud.example.com";
              description = ''
                Who may show the app inside a frame: the sources of the `frame-ancestors` directive, sent
                as a `Content-Security-Policy` header of its own next to
                {option}`services.brulion-web.contentSecurityPolicy` (a browser applies both), and as
                `X-Frame-Options: SAMEORIGIN` when it is the default `'self'`. A page of another site
                that frames the app can lead the user's clicks into it (clickjacking): name another
                origin only for a site of your own that embeds Brulion (Nextcloud's "External sites"
                on another host). `null` sends neither header.
              '';
            };

            openFirewall = mkOption {
              type = types.bool;
              default = false;
              description = "Open the ports the virtual host listens on (80, and 443 with TLS) in the firewall.";
            };
          };

          brulion-mcp = {
            enable = mkEnableOption ''
              the remote MCP server of a Brulion notebook (`brulion-cli mcp serve`): the notebook's tools
              for claude.ai, the Claude apps and ChatGPT, added there as a custom connector, with OAuth
              sign-in by the owner's password'';

            package = mkOption {
              type = types.package;
              default = defaultCliPackage;
              defaultText = literalExpression "brulion.packages.\${pkgs.stdenv.hostPlatform.system}.brulion-cli";
              description = ''
                The pure-Rust package providing `bin/brulion-cli`.
              '';
            };

            vault = mkOption {
              type = types.str;
              example = "/var/lib/syncthing/Notatki";
              description = ''
                The notebook folder, e.g. the copy Syncthing keeps on this machine. The service user
                ({option}`services.brulion-mcp.user`) must be able to read it, and to write it unless
                {option}`services.brulion-mcp.readOnly`.
              '';
            };

            listenAddress = mkOption {
              type = types.str;
              default = "127.0.0.1";
              example = "0.0.0.0";
              description = ''
                The address to listen on. Keep the default behind a reverse proxy or a tunnel (Caddy,
                nginx, Tailscale Funnel, Cloudflare Tunnel) that adds HTTPS; another address needs
                {option}`services.brulion-mcp.publicUrl`, and HTTPS of its own
                ({option}`services.brulion-mcp.tls`) or a proxy in a trusted network.
              '';
            };

            port = mkOption {
              type = types.port;
              default = 8780;
              description = "The port to listen on.";
            };

            publicUrl = mkOption {
              type = types.nullOr (types.strMatching "https?://[^ ]+");
              default = null;
              example = "https://notes.example.com";
              description = ''
                The address the apps reach the server at (the proxy's or tunnel's): the OAuth issuer and,
                with `/mcp` added, the URL to paste into claude.ai or ChatGPT. It must be `https://`
                (`http://` only for this machine). `null`: `http://<listenAddress>:<port>`, which only
                works on this machine.
              '';
            };

            passwordFile = mkOption {
              type = types.nullOr types.str;
              default = null;
              example = "/run/secrets/brulion-mcp-password";
              description = ''
                A file with the owner's password, or its hash from `brulion-cli mcp password
                --print-hash` (a secret manager's file such as agenix's or sops-nix's; not a path in the
                Nix store, which everybody can read). systemd hands it to the service as a credential.
                `null`: the password set with `sudo brulion-mcp password`, kept as a salted hash in the
                state file.
              '';
            };

            readOnly = mkOption {
              type = types.bool;
              default = true;
              description = ''
                No app may change notes: the consent page offers reading only. Turn it off to let the
                owner allow writing (journal, tasks, reminders, edits) app by app.
              '';
            };

            allowDestructive = mkOption {
              type = types.bool;
              default = false;
              description = ''
                Also offer the destructive tools (replace, move and delete pages; deleted pages go to the
                trash) to apps allowed to write. Needs {option}`services.brulion-mcp.readOnly` off.
              '';
            };

            tls = mkOption {
              type = types.nullOr (
                types.submodule {
                  options = {
                    certFile = mkOption {
                      type = types.str;
                      example = "/var/lib/acme/notes.example.com/fullchain.pem";
                      description = "The certificate chain (PEM), reloaded when it changes.";
                    };
                    keyFile = mkOption {
                      type = types.str;
                      example = "/var/lib/acme/notes.example.com/key.pem";
                      description = "Its private key (PEM, RSA or EC, without a passphrase).";
                    };
                  };
                }
              );
              default = null;
              description = ''
                Serve HTTPS itself (no proxy). The service user must be able to read both files: with
                ACME, e.g. `security.acme.certs."notes.example.com".group = "brulion-mcp";`. Renewed
                certificates are taken without a restart.
              '';
            };

            allowedOrigins = mkOption {
              type = types.listOf types.str;
              default = [ ];
              example = [ "http://localhost:6274" ];
              description = "Origins of browser-based MCP clients (e.g. the MCP Inspector) allowed to call it (CORS).";
            };

            allowedHosts = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = ''
                More `Host` values it answers to, for a proxy that rewrites `Host` to something else than
                the public name or `127.0.0.1:<port>` (requests for other names are refused: DNS rebinding).
              '';
            };

            user = mkOption {
              type = types.str;
              default = "brulion-mcp";
              example = "syncthing";
              description = ''
                The user the server runs as. The default system user is created; to write notes that
                Syncthing keeps, name Syncthing's user ({option}`services.syncthing.user`).
              '';
            };

            group = mkOption {
              type = types.str;
              default = "brulion-mcp";
              description = "The service's group (created when it is the default).";
            };

            openFirewall = mkOption {
              type = types.bool;
              default = false;
              description = "Open the port in the firewall (only when it listens on another address than loopback).";
            };

            extraArgs = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = "More options of `brulion-cli mcp serve`.";
            };
          };

          brulion-acp = {
            enable = mkEnableOption ''
              AI agents of this machine for Brulion on other devices (`brulion-cli acp serve`): the app on
              a phone, which starts no programs, pairs with this server and talks to an agent here (Claude
              Code, Codex …) over the Agent Client Protocol; the agent works in this machine's copy of the
              notebook and runs its commands here'';

            package = mkOption {
              type = types.package;
              default = defaultCliPackage;
              defaultText = literalExpression "brulion.packages.\${pkgs.stdenv.hostPlatform.system}.brulion-cli";
              description = "The package with `bin/brulion-cli`.";
            };

            agents = mkOption {
              type = types.attrsOf (
                types.submodule (
                  { name, ... }:
                  {
                    options = {
                      name = mkOption {
                        type = types.str;
                        default = name;
                        example = "Claude Code";
                        description = "The agent's name, as the chat shows it.";
                      };
                      command = mkOption {
                        type = types.str;
                        example = literalExpression "lib.getExe pkgs.claude-agent-acp";
                        description = ''
                          The program and its arguments (split as a shell would). Prefer a program from
                          nixpkgs to `npx -y …`, which fetches unpinned code when it starts.
                        '';
                      };
                    };
                  }
                )
              );
              default = { };
              example = literalExpression ''
                {
                  claude = { name = "Claude Code"; command = lib.getExe pkgs.claude-agent-acp; };
                  codex = { name = "Codex"; command = lib.getExe pkgs.codex-acp; };
                }
              '';
              description = ''
                The agents a device may start, by id (letters, digits, `-`, `_`): a device asks for one by
                its id, never for a program. Each signs in by itself as the service's user
                (`sudo brulion-acp login claude`, then `/login`).
              '';
            };

            path = mkOption {
              type = types.listOf types.package;
              default = with pkgs; [
                bashInteractive
                coreutils
                findutils
                gnugrep
                gnused
                git
              ];
              defaultText = literalExpression "with pkgs; [ bashInteractive coreutils findutils gnugrep gnused git ]";
              example = literalExpression "with pkgs; [ bashInteractive coreutils git claude-code ripgrep ]";
              description = ''
                Programs on the PATH of the agents and of the commands they run (and of
                `brulion-acp login`: add the agent's own program to sign in with, e.g. `pkgs.claude-code`).
              '';
            };

            vault = mkOption {
              type = types.nullOr types.str;
              default = null;
              example = "/var/lib/syncthing/Notatki";
              description = ''
                The notebook folder the agents work in. `null`: {file}`/var/lib/brulion-acp/notebook`, the
                server's own copy — kept with {option}`services.brulion-acp.nextcloud`. Another folder (a
                copy Syncthing keeps) must be readable and writable by the service user.
              '';
            };

            nextcloud = mkOption {
              type = types.nullOr (
                types.submodule {
                  options = {
                    url = mkOption {
                      type = types.str;
                      example = "https://cloud.example.com";
                      description = "Nextcloud's address (as in the app's sync settings), or the notebook folder's WebDAV URL.";
                    };
                    user = mkOption {
                      type = types.str;
                      description = "The Nextcloud user.";
                    };
                    folder = mkOption {
                      type = types.str;
                      default = "Brulion";
                      description = "The notebook's folder in that user's files (as in the app's sync settings).";
                    };
                    passwordFile = mkOption {
                      type = types.str;
                      example = "/run/agenix/brulion-acp-nextcloud";
                      description = ''
                        A file with a Nextcloud app password (Settings → Security → Devices & sessions), from a
                        secret manager — not a path in the Nix store. Handed to the service as a credential.
                      '';
                    };
                    interval = mkOption {
                      type = types.ints.positive;
                      default = 300;
                      description = "Seconds between sync runs (a run also comes before and after every turn).";
                    };
                    deviceName = mkOption {
                      type = types.nullOr types.str;
                      default = null;
                      description = "This machine's name in conflict copies (`null`: its host name).";
                    };
                  };
                }
              );
              default = null;
              description = ''
                Keep the notebook in sync with Nextcloud with Brulion's own sync engine, as one more
                device of the notebook: the agents see the notes just written on the phone, and the phone
                sees what they changed.
              '';
            };

            tools = mkOption {
              type = types.bool;
              default = true;
              description = "Give the agents' sessions Brulion's MCP server (`brulion-cli mcp`: search, queries, tasks, journals).";
            };

            listenAddress = mkOption {
              type = types.str;
              default = "127.0.0.1";
              description = ''
                The address to listen on: keep the default behind a reverse proxy that adds HTTPS and is
                reachable only in your own network (a tailnet, a VPN) — the agents run commands here.
                Not used with {option}`services.brulion-acp.tailscale`.
              '';
            };

            tailscale = mkOption {
              type = types.bool;
              default = false;
              description = ''
                Serve in this machine's tailnet (`acp serve --tailscale`, needs `services.tailscale`):
                listen on its tailnet address, give the devices its MagicDNS name (unless
                {option}`services.brulion-acp.publicUrl`), and pair the devices of the machine's own
                tailnet user without a code — tailscaled vouches for them. Plain HTTP: the tailnet
                encrypts it. Open the port on `tailscale0` with
                {option}`services.brulion-acp.openFirewall`.
              '';
            };

            tailnetUsers = mkOption {
              type = types.listOf types.str;
              default = [ ];
              example = [ "ola@github" ];
              description = "More tailnet logins whose devices pair without a code (with `tailscale`).";
            };

            port = mkOption {
              type = types.port;
              default = 8790;
              description = "The port to listen on.";
            };

            publicUrl = mkOption {
              type = types.nullOr (types.strMatching "https?://[^ ]+");
              default = null;
              example = "https://agent.example.com";
              description = ''
                The address the devices reach the server at (the proxy's): what `brulion-acp pair` shows
                and what the app is given. `https://` (`http://` only for this machine).
              '';
            };

            tls = mkOption {
              type = types.nullOr (
                types.submodule {
                  options = {
                    certFile = mkOption {
                      type = types.str;
                      description = "The certificate chain (PEM), reloaded when it changes.";
                    };
                    keyFile = mkOption {
                      type = types.str;
                      description = "Its private key (PEM, RSA or EC, without a passphrase).";
                    };
                  };
                }
              );
              default = null;
              description = "Serve HTTPS itself (no proxy); the service user must be able to read both files.";
            };

            allowedHosts = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = "More `Host` values it answers to (a proxy that rewrites `Host`).";
            };

            allowedOrigins = mkOption {
              type = types.listOf types.str;
              default = [ ];
              example = [ "https://notes.example.com" ];
              description = "Sites of Brulion in a browser that may use the agents (CORS).";
            };

            user = mkOption {
              type = types.str;
              default = "brulion-acp";
              description = ''
                The user the server and its agents run as: a system user of its own by default, with no
                groups and nothing of anyone else's to read or change.
              '';
            };

            group = mkOption {
              type = types.str;
              default = "brulion-acp";
              description = "The service's group (created when it is the default).";
            };

            openFirewall = mkOption {
              type = types.bool;
              default = false;
              description = ''
                Open the port in the firewall (only when it listens on another address than loopback;
                with {option}`services.brulion-acp.tailscale` on `tailscale0` only).
              '';
            };

            extraArgs = mkOption {
              type = types.listOf types.str;
              default = [ ];
              description = "More options of `brulion-cli acp serve`.";
            };
          };
        };
      };
    };
}
