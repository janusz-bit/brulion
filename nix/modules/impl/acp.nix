# Brulion AI agents server implementation (options declared in nix/modules/options.nix):
# systemd service (`brulion-cli acp serve`), agents registry JSON and `brulion-acp` admin wrapper.
_: {
  flake.modules.nixos.acp =
    {
      config,
      lib,
      pkgs,
      utils,
      ...
    }:
    let
      inherit (lib) mkIf optionalString;
      cfg = config.services.brulion-acp;

      stateDir = "/var/lib/brulion-acp";
      # A path in a systemd list setting (BindPaths=, ReadWritePaths=): quoted, or systemd splits a
      # notebook such as "/srv/Moje notatki" at the space (and the unit fails at NAMESPACE), with
      # backslashes and quotes escaped and % doubled (a specifier otherwise).
      unitPath = p: ''"${lib.replaceStrings [ "\\" "\"" "%" ] [ "\\\\" "\\\"" "%%" ] p}"'';
      stateFile = "${stateDir}/acp-remote.json";
      vault = if cfg.vault != null then cfg.vault else "${stateDir}/notebook";
      ownVault = cfg.vault == null;
      loopback = lib.elem cfg.listenAddress [
        "127.0.0.1"
        "::1"
        "localhost"
      ];
      agentsFile = pkgs.writeText "brulion-acp-agents.json" (
        builtins.toJSON (
          lib.mapAttrsToList (id: a: {
            inherit id;
            inherit (a) name command;
          }) cfg.agents
        )
      );
      commonArgs = [
        (lib.getExe' cfg.package "brulion-cli")
        "--vault"
        vault
        "--state-dir"
        "${stateDir}/device"
      ];
      serveArgs =
        commonArgs
        ++ [
          "acp"
          "serve"
          "--agents"
          agentsFile
        ]
        # (In the tailnet it listens on this machine's tailnet address by itself.)
        ++ lib.optionals (!cfg.tailscale) [
          "--listen"
          cfg.listenAddress
        ]
        ++ [
          "--port"
          (toString cfg.port)
          "--state-file"
          stateFile
        ]
        ++ lib.optional cfg.tailscale "--tailscale"
        ++ lib.optionals (cfg.tailscale && cfg.tailnetUsers != [ ]) [
          "--tailnet-user"
          (lib.concatStringsSep "," cfg.tailnetUsers)
        ]
        ++ lib.optionals (cfg.publicUrl != null) [
          "--public-url"
          cfg.publicUrl
        ]
        ++ lib.optionals (cfg.tls != null) [
          "--tls-cert"
          cfg.tls.certFile
          "--tls-key"
          cfg.tls.keyFile
        ]
        ++ lib.optionals (cfg.allowedHosts != [ ]) [
          "--allowed-host"
          (lib.concatStringsSep "," cfg.allowedHosts)
        ]
        ++ lib.optionals (cfg.allowedOrigins != [ ]) [
          "--allowed-origin"
          (lib.concatStringsSep "," cfg.allowedOrigins)
        ]
        ++ lib.optional (!cfg.tools) "--no-tools"
        ++ lib.optionals (cfg.nextcloud != null) [
          "--nextcloud"
          cfg.nextcloud.url
          "--nextcloud-user"
          cfg.nextcloud.user
          "--nextcloud-folder"
          cfg.nextcloud.folder
          "--sync-interval"
          (toString cfg.nextcloud.interval)
        ]
        ++ lib.optionals (cfg.nextcloud != null && cfg.nextcloud.deviceName != null) [
          "--device-name"
          cfg.nextcloud.deviceName
        ]
        ++ cfg.extraArgs;

      # `sudo brulion-acp pair | clients | revoke …` (the server's commands as its user, on its
      # state file) and `sudo brulion-acp login <program> …` (an agent's own sign-in, e.g. `claude`,
      # as that user with its home: the subscription the agent then uses).
      adminCmd = pkgs.writeShellApplication {
        name = "brulion-acp";
        runtimeInputs = [ pkgs.util-linux ];
        text = ''
          case "''${1:-}" in
            pair | clients | revoke | login) ;;
            *)
              echo "usage: brulion-acp pair | clients | revoke <device> | revoke --all | login <program> [args…]" >&2
              echo "(the AI agents server's commands, run as its user; docs/NIXOS.md \"AI agents for the phone\")" >&2
              exit 2
              ;;
          esac
          if [ "$(id -u)" != 0 ]; then
            echo "brulion-acp: run it as root: sudo brulion-acp $*" >&2
            exit 1
          fi
          command=$1
          shift
          cd ${stateDir}
          if [ "$command" = login ]; then
            if [ $# -eq 0 ]; then
              echo "usage: brulion-acp login <program> [args…] (e.g. brulion-acp login claude)" >&2
              exit 2
            fi
            # (the service's own environment: an agent keeps its sign-in under HOME or XDG_*)
            exec runuser -u ${lib.escapeShellArg cfg.user} -- env HOME=${stateDir} \
              XDG_CONFIG_HOME=${stateDir}/config XDG_DATA_HOME=${stateDir}/data \
              XDG_CACHE_HOME=/var/cache/brulion-acp PATH=${lib.makeBinPath cfg.path}:"$PATH" "$@"
          fi
          # (text for a person: `pair` shows its link as a QR code for the phone's camera)
          exec runuser -u ${lib.escapeShellArg cfg.user} -- env HOME=${stateDir} \
            ${lib.escapeShellArgs commonArgs} --format text acp "$command" --state-file ${stateFile} "$@"
        '';
      };
    in
    {
      key = "brulion:nixos:acp";

      config = mkIf cfg.enable {
        assertions = [
          {
            assertion = cfg.agents != { };
            message = "services.brulion-acp: name at least one agent in `agents`.";
          }
          {
            assertion = loopback || cfg.tailscale || cfg.publicUrl != null;
            message = "services.brulion-acp: listening on ${cfg.listenAddress} needs publicUrl (the address the devices reach).";
          }
          {
            assertion = cfg.nextcloud == null || !lib.hasPrefix builtins.storeDir cfg.nextcloud.passwordFile;
            message = "services.brulion-acp: nextcloud.passwordFile must not be in the Nix store (everybody can read it).";
          }
        ];

        environment.systemPackages = [ adminCmd ];

        # The state folder from boot on, not only once the service first started: the admin
        # command works in it (`brulion-acp pair` comes before the first start, or after a
        # failed one).
        systemd.tmpfiles.settings."10-brulion-acp".${stateDir}.d = {
          inherit (cfg) user group;
          mode = "0700";
        };

        users = {
          users = mkIf (cfg.user == "brulion-acp") {
            brulion-acp = {
              isSystemUser = true;
              inherit (cfg) group;
              home = stateDir;
              # (`brulion-acp login` runs the agent's own program as this user)
              shell = pkgs.bashInteractive;
              description = "Brulion AI agents for other devices";
            };
          };
          groups = mkIf (cfg.group == "brulion-acp") { brulion-acp = { }; };
        };

        systemd.services.brulion-acp = {
          description = "Brulion AI agents for other devices (brulion-cli acp serve)";
          documentation = [ "https://github.com/janusz-bit/brulion/blob/main/docs/NIXOS.md" ];
          wantedBy = [ "multi-user.target" ];
          # The agents talk to their providers, the sync to Nextcloud.
          wants = [ "network-online.target" ];
          after = [ "network-online.target" ];
          inherit (cfg) path;
          environment = {
            HOME = stateDir;
            XDG_CONFIG_HOME = "${stateDir}/config";
            XDG_DATA_HOME = "${stateDir}/data";
            XDG_CACHE_HOME = "/var/cache/brulion-acp";
            # The tunnel of the agents' tools to the app on a device (its socket, the screenshots it
            # writes): a private runtime folder of the service's own (docs/CLI.md "Live changes").
            XDG_RUNTIME_DIR = "/run/brulion-acp";
            LANG = "C.UTF-8";
          };
          serviceConfig = {
            ExecStart =
              utils.escapeSystemdExecArgs serveArgs
              + optionalString (cfg.nextcloud != null) " --nextcloud-password-file %d/nextcloud-password";
            LoadCredential = lib.optional (
              cfg.nextcloud != null
            ) "nextcloud-password:${cfg.nextcloud.passwordFile}";
            User = cfg.user;
            Group = cfg.group;
            StateDirectory = [ "brulion-acp" ] ++ lib.optional ownVault "brulion-acp/notebook";
            StateDirectoryMode = "0700";
            CacheDirectory = "brulion-acp";
            RuntimeDirectory = "brulion-acp";
            RuntimeDirectoryMode = "0700";
            WorkingDirectory = stateDir;
            Restart = "on-failure";
            RestartSec = 5;
            UMask = "0077";
            # The agents and their commands end with the server.
            KillMode = "control-group";

            # Hardening that leaves the agents able to work: they run Node.js (a JIT: no
            # MemoryDenyWriteExecute), any program of `path`, and may sandbox their own commands
            # (namespaces). Nothing outside their own directories and the notebook is writable.
            ProtectSystem = "strict";
            ProtectHome = "tmpfs";
            BindPaths = lib.optional (!ownVault) (unitPath vault);
            BindReadOnlyPaths = map unitPath (
              lib.optionals (cfg.tls != null) [
                (dirOf cfg.tls.certFile)
                (dirOf cfg.tls.keyFile)
              ]
            );
            ReadWritePaths = lib.optional (!ownVault) (unitPath vault);
            PrivateTmp = true;
            PrivateDevices = true;
            NoNewPrivileges = true;
            ProtectKernelTunables = true;
            ProtectKernelModules = true;
            ProtectKernelLogs = true;
            ProtectControlGroups = true;
            ProtectClock = true;
            ProtectHostname = true;
            ProtectProc = "invisible";
            RestrictRealtime = true;
            RestrictSUIDSGID = true;
            LockPersonality = true;
            RemoveIPC = true;
            KeyringMode = "private";
            SystemCallArchitectures = "native";
            CapabilityBoundingSet = if cfg.port < 1024 then [ "CAP_NET_BIND_SERVICE" ] else [ "" ];
            AmbientCapabilities = lib.optional (cfg.port < 1024) "CAP_NET_BIND_SERVICE";
          };
        };

        networking.firewall = {
          allowedTCPPorts = mkIf (cfg.openFirewall && !cfg.tailscale) [ cfg.port ];
          # (In the tailnet: there only.)
          interfaces.tailscale0.allowedTCPPorts = mkIf (cfg.openFirewall && cfg.tailscale) [ cfg.port ];
        };
      };
    };
}
