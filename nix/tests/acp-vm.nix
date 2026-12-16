# checks.x86_64-linux.acp-vm: services.brulion-acp in NixOS VMs (needs KVM), with the scripted
# agent of the UX benchmark (scripts/ux-bench/fake-agent.mjs) and a Nextcloud app password:
# * the unit's hardening, as configured (`systemctl show`) and as in force (/proc of the server and
#   of the agent it starts);
# * the `brulion-acp` admin command: root only, `pair`, `clients`, `revoke`, `login`;
# * a device on another machine pairs with the code (a Polish name), runs one whole turn of the
#   agent in the notebook (a folder with a Polish name and a space), keeps its pairing across a
#   restart of the server and is refused once revoked;
# * the Nextcloud app password: read from the service's credentials (%d) — the server refuses to
#   start once that credential is empty — and nowhere else (not readable by the service user at its
#   source, not in logs, state, the notebook, world-readable files or /proc). (`acp serve` does not
#   reach Nextcloud yet: its sync runner is a no-op, brulion-cli/src/commands/serve.rs.)
# * KillMode: stopping the server ends the agent;
# * the firewall: `openFirewall` opens the port to the network, and with `tailscale` on
#   `tailscale0` only.
{ pkgs, module }:

let
  fakeAgent = ../../scripts/ux-bench/fake-agent.mjs;
  vault = "/srv/Notatki zażółć";
  secret = "/run/keys/brulion-acp-nextcloud";
  acpBase =
    { lib, ... }:
    {
      imports = [ module ];
      services.brulion-acp = {
        enable = true;
        agents.bench = {
          name = "Agent ławkowy";
          command = "${lib.getExe pkgs.nodejs} ${fakeAgent}";
        };
      };
    };
in
pkgs.testers.runNixOSTest {
  name = "brulion-acp";

  nodes = {
    server =
      { lib, ... }:
      {
        imports = [ acpBase ];
        virtualisation.memorySize = 1536;

        services.brulion-acp = {
          inherit vault;
          listenAddress = "0.0.0.0";
          publicUrl = "http://server:8790";
          openFirewall = true;
          # A test network without certificates (the server refuses plain http:// otherwise).
          extraArgs = [ "--allow-http" ];
          nextcloud = {
            url = "http://127.0.0.1:8081";
            user = "jan";
            folder = "Notatki gęślą";
            passwordFile = secret;
            deviceName = "Serwer ąćęłńóśźż";
            interval = 30;
          };
        };

        # The notebook: a folder of the service user's, with a Polish name and a space.
        systemd.tmpfiles.rules = [ ''d "${vault}" 0700 brulion-acp brulion-acp -'' ];

        # The app password, as a secret manager leaves it: made at boot (never in the store),
        # readable by root only.
        systemd.services.brulion-acp-test-secret = {
          wantedBy = [ "brulion-acp.service" ];
          before = [ "brulion-acp.service" ];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
          };
          script = ''
            install -d -m 0700 /run/keys
            umask 0377
            ${lib.getExe' pkgs.coreutils "head"} -c 24 /dev/urandom \
              | ${lib.getExe' pkgs.coreutils "base64"} > ${secret}
          '';
        };
      };

    # A machine of the tailnet: the port is open on tailscale0 only. The server itself stays
    # stopped (no tailscaled here); a plain listener stands in for it on its port.
    tailnet =
      { lib, ... }:
      {
        imports = [ acpBase ];
        environment.systemPackages = [ pkgs.python3Minimal ];
        services.brulion-acp = {
          tailscale = true;
          openFirewall = true;
        };
        systemd.services.brulion-acp.wantedBy = lib.mkForce [ ];
      };

    # The phone.
    client = {
      environment.systemPackages = [
        pkgs.curl
        pkgs.python3Minimal
      ];
    };
  };

  testScript = ''
    import json
    import re

    start_all()
    server.wait_for_unit("brulion-acp.service")
    server.wait_for_open_port(8790)
    client.wait_for_unit("multi-user.target")
    password = server.succeed("cat ${secret}").strip()
    assert len(password) == 32, password

    def show(unit, *props):
        out = server.succeed(f"systemctl show {unit} " + " ".join(f"-p {p}" for p in props))
        return dict(line.split("=", 1) for line in out.splitlines())

    def proc_status(pid):
        return dict(
            line.split(":", 1) for line in server.succeed(f"cat /proc/{pid}/status").splitlines()
        )

    with subtest("hardening as configured (nix/modules/impl/acp.nix)"):
        expected = {
            "User": "brulion-acp",
            "Group": "brulion-acp",
            "NoNewPrivileges": "yes",
            "PrivateTmp": "yes",
            "PrivateDevices": "yes",
            "ProtectSystem": "strict",
            "ProtectHome": "tmpfs",
            "ProtectKernelTunables": "yes",
            "ProtectKernelModules": "yes",
            "ProtectKernelLogs": "yes",
            "ProtectControlGroups": "yes",
            "ProtectClock": "yes",
            "ProtectHostname": "yes",
            "ProtectProc": "invisible",
            "RestrictRealtime": "yes",
            "RestrictSUIDSGID": "yes",
            "LockPersonality": "yes",
            "RemoveIPC": "yes",
            "KeyringMode": "private",
            "SystemCallArchitectures": "native",
            "KillMode": "control-group",
            "Restart": "on-failure",
            "UMask": "0077",
            "RuntimeDirectory": "brulion-acp",
            "RuntimeDirectoryMode": "0700",
            "StateDirectory": "brulion-acp",
            "StateDirectoryMode": "0700",
            "CacheDirectory": "brulion-acp",
            "WorkingDirectory": "/var/lib/brulion-acp",
            "CapabilityBoundingSet": "",
            "AmbientCapabilities": "",
            # Agents run Node.js, a JIT.
            "MemoryDenyWriteExecute": "no",
        }
        props = show("brulion-acp.service", *expected)
        wrong = {k: (props.get(k), v) for k, v in expected.items() if props.get(k) != v}
        assert not wrong, f"unexpected (got, wanted): {wrong}"
        paths = show("brulion-acp.service", "BindPaths", "ReadWritePaths")
        assert "${vault}" in paths["BindPaths"], paths
        assert "${vault}" in paths["ReadWritePaths"], paths

    with subtest("hardening in force: the server's process"):
        pid = show("brulion-acp.service", "MainPID")["MainPID"]
        status = proc_status(pid)
        assert status["NoNewPrivs"].strip() == "1", status
        assert int(status["CapEff"], 16) == 0 and int(status["CapBnd"], 16) == 0, status
        uid = server.succeed("id -u brulion-acp").strip()
        assert status["Uid"].split()[0] == uid, status
        # A /tmp of its own; nothing writable outside its folders and the notebook, even for root
        # in its mount namespace.
        server.succeed("touch /tmp/host-marker")
        server.succeed(f"nsenter -t {pid} -m -- sh -c '! test -e /tmp/host-marker'")
        server.succeed(f"nsenter -t {pid} -m -- sh -c '! touch /etc/brulion-acp-escaped'")
        server.succeed(f"nsenter -t {pid} -m -- sh -c '! touch /var/lib/brulion-acp-escaped'")
        server.succeed(f"nsenter -t {pid} -m -- sh -c '! touch /root/brulion-acp-escaped'")
        server.succeed(f"nsenter -t {pid} -m -- touch '${vault}/.w' /var/lib/brulion-acp/.w /run/brulion-acp/.w")
        server.succeed("rm '${vault}/.w' /var/lib/brulion-acp/.w /run/brulion-acp/.w")
        server.succeed("test \"$(stat -c '%a %U' /run/brulion-acp)\" = '700 brulion-acp'")
        server.succeed("test \"$(stat -c '%a %U' /var/lib/brulion-acp)\" = '700 brulion-acp'")

    with subtest("the Nextcloud app password: read from %d, nowhere else"):
        cmdline = server.succeed(f"tr '\\0' ' ' < /proc/{pid}/cmdline")
        assert "--nextcloud-password-file /run/credentials/brulion-acp.service/nextcloud-password" in cmdline, cmdline
        assert password not in cmdline, cmdline
        # The service user cannot read the source: it can only have it from its credentials.
        server.fail("runuser -u brulion-acp -- cat ${secret}")
        server.fail("runuser -u nobody -- cat /run/credentials/brulion-acp.service/nextcloud-password")
        # What the server read is that credential: emptied, the server refuses to start.
        server.succeed("cp -p ${secret} /run/keys/saved && : > ${secret}")
        server.succeed("systemctl restart brulion-acp.service || true")
        server.wait_until_succeeds(
            "journalctl -u brulion-acp.service --no-pager | grep -q 'needs an app password'", timeout=60
        )
        server.succeed("mv /run/keys/saved ${secret} && systemctl restart brulion-acp.service")
        server.wait_for_open_port(8790)
        pid = show("brulion-acp.service", "MainPID")["MainPID"]
        assert password not in server.succeed(f"tr '\\0' '\\n' < /proc/{pid}/environ")
        assert password not in server.succeed("journalctl -b --no-pager")
        leaked = server.succeed(
            f"runuser -u nobody -- grep -rlsF -- '{password}' /etc /var /run /tmp /srv /home || true"
        )
        assert leaked.strip() == "", leaked
        leaked = server.succeed(f"grep -rlsF -- '{password}' /var/lib/brulion-acp '${vault}' || true")
        assert leaked.strip() == "", leaked

    with subtest("brulion-acp: root only, its commands, login as the service user"):
        out = server.fail("runuser -u nobody -- brulion-acp clients 2>&1")
        assert "run it as root" in out, out
        server.fail("brulion-acp serve")
        out = server.succeed("brulion-acp login sh -c 'echo $(id -un) $HOME $PWD'").split()
        assert out == ["brulion-acp", "/var/lib/brulion-acp", "/var/lib/brulion-acp"], out
        assert "No devices are paired" in server.succeed("brulion-acp clients")

    flow = "python3 ${./acp-flow.py}"
    base = "http://server:8790"
    name = "Telefon Zażółć gęślą jaźń ąćęłńóśźż"

    with subtest("pairing a device on another machine"):
        out = server.succeed("brulion-acp pair")
        assert "Address: http://server:8790" in out, out
        found = re.search(r"Pairing code: ([A-Z0-9]{4}-[A-Z0-9]{4})", out)
        assert found, out
        code = found.group(1)
        paired = json.loads(client.succeed(f"{flow} pair {base} {code} '{name}'"))
        token, device = paired["token"], paired["id"]
        # A code works once.
        client.fail(f"{flow} pair {base} {code} 'Drugi telefon'")
        clients = server.succeed("brulion-acp clients")
        assert device in clients and name in clients, clients
        state = json.loads(server.succeed("cat /var/lib/brulion-acp/acp-remote.json"))
        assert [d["name"] for d in state["devices"]] == [name], state
        assert token not in json.dumps(state), state
        server.succeed("test \"$(stat -c '%a %U' /var/lib/brulion-acp/acp-remote.json)\" = '600 brulion-acp'")
        info = json.loads(client.succeed(f"{flow} info {base} {token}"))
        assert [(a["id"], a["name"]) for a in info["agents"]] == [("bench", "Agent ławkowy")], info
        assert info["sync"]["enabled"], info

    with subtest("a turn of the agent, in the notebook, under the server's hardening"):
        answer = client.succeed(f"{flow} turn {base} {token} bench")
        assert "explain the converter" in answer, answer
        agent = server.succeed("pgrep -u brulion-acp -f fake-agent.mjs").split()[0]
        server.succeed(f"test \"$(readlink /proc/{agent}/cwd)\" = '${vault}'")
        status = proc_status(agent)
        assert status["NoNewPrivs"].strip() == "1", status
        assert int(status["CapEff"], 16) == 0, status
        server.succeed(f"grep -q '/system.slice/brulion-acp.service' /proc/{agent}/cgroup")
        assert token not in server.succeed("journalctl -u brulion-acp.service --no-pager")

    with subtest("KillMode=control-group: the agent ends with the server"):
        server.succeed("systemctl stop brulion-acp.service")
        server.fail("pgrep -u brulion-acp -f fake-agent.mjs")
        server.succeed("systemctl start brulion-acp.service")
        server.wait_for_open_port(8790)

    with subtest("the pairing outlives a restart; revoke removes it"):
        client.succeed(f"{flow} info {base} {token}")
        server.succeed(f"brulion-acp revoke {device}")
        state = json.loads(server.succeed("cat /var/lib/brulion-acp/acp-remote.json"))
        assert state["devices"] == [], state
        assert "No devices are paired" in server.succeed("brulion-acp clients")
        client.succeed(f"{flow} refused {base} {token}")
        server.succeed("systemctl restart brulion-acp.service")
        server.wait_for_open_port(8790)
        client.succeed(f"{flow} refused {base} {token}")

    with subtest("brulion-acp before the server ever started (its state folder from boot)"):
        tailnet.wait_for_unit("multi-user.target")
        tailnet.succeed("test \"$(stat -c '%a %U' /var/lib/brulion-acp)\" = '700 brulion-acp'")
        assert "No devices are paired" in tailnet.succeed("brulion-acp clients")
        assert "Pairing code: " in tailnet.succeed("brulion-acp pair")

    with subtest("firewall: tailscale = true opens the port on tailscale0 only"):
        tailnet.succeed("systemd-run --unit stand-in python3 -m http.server --bind 0.0.0.0 8790")
        tailnet.wait_for_open_port(8790)
        # Not from the LAN (eth1) …
        client.fail("curl -sSf --max-time 5 http://tailnet:8790/")
        # … but once that interface is the tailnet's, yes.
        tailnet.succeed(
            "ip link set eth1 down && ip link set eth1 name tailscale0 && ip link set tailscale0 up"
        )
        tailnet.wait_until_succeeds("ip -4 addr show dev tailscale0 | grep -q inet")
        client.wait_until_succeeds("curl -sSf --max-time 5 http://tailnet:8790/", timeout=60)
  '';
}
