# Brulion remote MCP server implementation (options declared in nix/modules/options.nix):
# hardened systemd service (`brulion-cli mcp serve`) and `brulion-mcp` admin wrapper.
_: {
  flake.modules.nixos.mcp =
    {
      config,
      lib,
      pkgs,
      utils,
      ...
    }:
    let
      inherit (lib) mkIf optionalString;
      cfg = config.services.brulion-mcp;

      stateDir = "/var/lib/brulion-mcp";
      # A path in a systemd list setting (BindPaths=, ReadWritePaths=): quoted, or systemd splits a
      # notebook such as "/srv/Moje notatki" at the space (and the unit fails at NAMESPACE), with
      # backslashes and quotes escaped and % doubled (a specifier otherwise).
      unitPath = p: ''"${lib.replaceStrings [ "\\" "\"" "%" ] [ "\\\\" "\\\"" "%%" ] p}"'';
      authFile = "${stateDir}/mcp-remote.json";
      loopback = lib.elem cfg.listenAddress [
        "127.0.0.1"
        "::1"
        "localhost"
      ];

      # The notebook's device state (history, lock, index cache) and the server's state file live in
      # the state directory, whoever's notebook it serves.
      commonArgs = [
        (lib.getExe' cfg.package "brulion-cli")
        "--vault"
        cfg.vault
        "--state-dir"
        "${stateDir}/device"
      ];
      serveArgs =
        commonArgs
        ++ [
          "mcp"
          "serve"
          "--listen"
          cfg.listenAddress
          "--port"
          (toString cfg.port)
          "--auth-file"
          authFile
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
        ++ lib.optionals (cfg.allowedOrigins != [ ]) [
          "--allowed-origin"
          (lib.concatStringsSep "," cfg.allowedOrigins)
        ]
        ++ lib.optionals (cfg.allowedHosts != [ ]) [
          "--allowed-host"
          (lib.concatStringsSep "," cfg.allowedHosts)
        ]
        ++ lib.optional cfg.readOnly "--read-only"
        ++ lib.optional cfg.allowDestructive "--allow-destructive"
        ++ cfg.extraArgs;

      # `sudo brulion-mcp password | clients | revoke …`: the server's commands as its user, on its
      # notebook and state file.
      adminCmd = pkgs.writeShellApplication {
        name = "brulion-mcp";
        runtimeInputs = [ pkgs.util-linux ];
        text = ''
          case "''${1:-}" in
            password | clients | revoke) ;;
            *)
              echo "usage: brulion-mcp password [--print-hash] | clients | revoke <connection> | revoke --all" >&2
              echo "(the remote MCP server's commands, run as its user; docs/NIXOS.md \"Remote MCP server\")" >&2
              exit 2
              ;;
          esac
          if [ "$(id -u)" != 0 ]; then
            echo "brulion-mcp: run it as root: sudo brulion-mcp $*" >&2
            exit 1
          fi
          command=$1
          shift
          cd ${stateDir}
          exec runuser -u ${lib.escapeShellArg cfg.user} -- env HOME=${stateDir} \
            ${lib.escapeShellArgs commonArgs} mcp "$command" --auth-file ${authFile} "$@"
        '';
      };
    in
    {
      key = "brulion:nixos:mcp";

      config = mkIf cfg.enable {
        assertions = [
          {
            assertion = loopback || cfg.publicUrl != null;
            message = "services.brulion-mcp: listening on ${cfg.listenAddress} needs publicUrl (the address the apps reach).";
          }
          {
            assertion = !(cfg.allowDestructive && cfg.readOnly);
            message = "services.brulion-mcp: allowDestructive needs readOnly = false.";
          }
          {
            assertion = cfg.passwordFile == null || !lib.hasPrefix builtins.storeDir cfg.passwordFile;
            message = "services.brulion-mcp: passwordFile must not be in the Nix store (everybody can read it).";
          }
        ];

        environment.systemPackages = [ adminCmd ];

        # The state folder from boot on, not only once the service first started: the admin
        # command works in it (`brulion-mcp password` comes before the first start, or after a
        # failed one).
        systemd.tmpfiles.settings."10-brulion-mcp".${stateDir}.d = {
          inherit (cfg) user group;
          mode = "0700";
        };

        users = {
          users = mkIf (cfg.user == "brulion-mcp") {
            brulion-mcp = {
              isSystemUser = true;
              inherit (cfg) group;
              home = stateDir;
              description = "Brulion remote MCP server";
            };
          };
          groups = mkIf (cfg.group == "brulion-mcp") { brulion-mcp = { }; };
        };

        systemd.services.brulion-mcp = {
          description = "Brulion remote MCP server (claude.ai and ChatGPT connectors)";
          documentation = [ "https://github.com/janusz-bit/brulion/blob/main/docs/NIXOS.md" ];
          wantedBy = [ "multi-user.target" ];
          # Client ID metadata documents are fetched over the network after a sign-in.
          wants = [ "network-online.target" ];
          after = [ "network-online.target" ];
          environment = {
            HOME = stateDir;
            XDG_CONFIG_HOME = "${stateDir}/config";
            XDG_DATA_HOME = "${stateDir}/data";
            XDG_CACHE_HOME = "/var/cache/brulion-mcp";
            LANG = "C.UTF-8";
          };
          serviceConfig = {
            ExecStart =
              utils.escapeSystemdExecArgs serveArgs
              + optionalString (cfg.passwordFile != null) " --password-file %d/password";
            LoadCredential = lib.optional (cfg.passwordFile != null) "password:${cfg.passwordFile}";
            User = cfg.user;
            Group = cfg.group;
            StateDirectory = "brulion-mcp";
            StateDirectoryMode = "0700";
            CacheDirectory = "brulion-mcp";
            WorkingDirectory = stateDir;
            Restart = "on-failure";
            RestartSec = 5;
            UMask = "0027";

            # Hardening: the notebook is the only path it sees outside its own directories (read
            # only unless readOnly is off), no privileges, network sockets only.
            ProtectSystem = "strict";
            ProtectHome = "tmpfs";
            BindPaths = lib.optional (!cfg.readOnly) (unitPath cfg.vault);
            BindReadOnlyPaths = map unitPath (
              lib.optional cfg.readOnly cfg.vault
              ++ lib.optionals (cfg.tls != null) [
                (dirOf cfg.tls.certFile)
                (dirOf cfg.tls.keyFile)
              ]
            );
            ReadWritePaths = lib.optional (!cfg.readOnly) (unitPath cfg.vault);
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
            ProcSubset = "pid";
            RestrictAddressFamilies = [
              "AF_INET"
              "AF_INET6"
              "AF_UNIX"
              "AF_NETLINK"
            ];
            RestrictNamespaces = true;
            RestrictRealtime = true;
            RestrictSUIDSGID = true;
            LockPersonality = true;
            MemoryDenyWriteExecute = true;
            RemoveIPC = true;
            KeyringMode = "private";
            SystemCallArchitectures = "native";
            SystemCallFilter = [
              "@system-service"
              "~@privileged"
            ];
            SystemCallErrorNumber = "EPERM";
            CapabilityBoundingSet = if cfg.port < 1024 then [ "CAP_NET_BIND_SERVICE" ] else [ "" ];
            AmbientCapabilities = lib.optional (cfg.port < 1024) "CAP_NET_BIND_SERVICE";
          };
        };

        networking.firewall.allowedTCPPorts = mkIf cfg.openFirewall [ cfg.port ];
      };
    };
}
