# Brulion desktop app implementation (options declared in nix/modules/options.nix):
# packages, XDG autostart entry in the system tray, and Web Clipper native messaging manifests.
_: {
  flake.modules.nixos.desktop =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      appId = "io.github.januszbit.brulion";
      cfg = config.programs.brulion;
      autostartArgs = cfg.package.passthru.autostartArgs or [ "--hidden" ];
      autostartExec = lib.concatStringsSep " " ([ (lib.getExe cfg.package) ] ++ autostartArgs);

      # XDG autostart entry: Tauri starts hidden in the system tray (`--hidden`), while packages
      # that override `passthru.autostartArgs` (such as brulion-gtk4) launch with their own flags.
      autostartEntry =
        pkgs.runCommand "${appId}-autostart.desktop"
          {
            nativeBuildInputs = [ pkgs.desktop-file-utils ];
            text = ''
              [Desktop Entry]
              Type=Application
              Name=Brulion
              Comment=Brulion in the system tray: reminders and alarms
              Comment[pl]=Brulion w zasobniku systemowym: przypomnienia i alarmy
              Exec=${autostartExec}
              Icon=${appId}
              Terminal=false
              X-GNOME-Autostart-enabled=true
              X-KDE-autostart-phase=2
            '';
            passAsFile = [ "text" ];
          }
          ''
            cp "$textPath" "$out"
            desktop-file-validate "$out"
          '';
    in
    {
      key = "brulion:nixos:desktop";

      config = lib.mkIf cfg.enable {
        environment = {
          systemPackages = [
            cfg.package
            cfg.cliPackage
          ];
          etc = lib.mkMerge [
            (lib.mkIf cfg.autostart {
              "xdg/autostart/${appId}.desktop".source = autostartEntry;
            })
            (lib.mkIf cfg.webClipper (
              lib.genAttrs
                (map (dir: "${dir}/native-messaging-hosts/${appId}.json") [
                  "chromium"
                  "opt/chrome"
                  "opt/edge"
                  "opt/brave"
                ])
                (_: {
                  source = "${cfg.cliPackage}/share/brulion/native-messaging-hosts/${appId}.json";
                })
            ))
          ];
        };

        programs.firefox.nativeMessagingHosts.packages = lib.mkIf cfg.webClipper [ cfg.cliPackage ];
      };
    };
}
