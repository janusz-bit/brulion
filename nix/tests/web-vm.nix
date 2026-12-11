# checks.x86_64-linux.web-vm: services.brulion-web, programs.brulion and services.brulion-mcp in a
# NixOS VM (needs KVM): MIME types, precompressed gzip/brotli files, cache headers, the base-path
# redirect, the Nextcloud WebDAV proxy (against a fake Nextcloud on the same machine), the
# autostart entry, a headless start of the installed app, and the remote MCP server as the
# hardened service — `brulion-mcp password`, the whole sign-in (nix/tests/mcp-flow.py), a tool
# call that writes into the notebook and `brulion-mcp revoke`.
{ pkgs, module }:

let
  fakeWebBuild = pkgs.callPackage ./fake-web-build.nix { };
in
pkgs.testers.runNixOSTest {
  name = "brulion-web";

  nodes.server =
    { config, ... }:
    {
      imports = [ module ];

      virtualisation.memorySize = 1536;
      environment.systemPackages = [
        pkgs.curl
        pkgs.brotli
        pkgs.python3Minimal
      ];
      # The original files, to compare with what nginx sends.
      environment.etc."brulion-web-check".source = fakeWebBuild;

      programs.brulion = {
        enable = true;
        autostart = true;
      };

      services = {
        # Uses the pure-Rust brulion-cli package installed by programs.brulion.cliPackage.
        brulion-mcp = {
          enable = true;
          package = config.programs.brulion.cliPackage;
          vault = "/var/lib/notatki";
          publicUrl = "http://localhost:8780";
          readOnly = false;
        };

        brulion-web = {
          enable = true;
          package = fakeWebBuild;
          basePath = "/notatki/";
          # The fake "Nextcloud" below, installed under /nc like `https://example.com/nc`.
          nextcloudUrl = "http://127.0.0.1:8081/nc";
          openFirewall = true;
        };

        # Echoes what the proxy forwarded, and sets a cookie that must not reach the browser.
        nginx.virtualHosts.fake-nextcloud = {
          listen = [
            {
              addr = "127.0.0.1";
              port = 8081;
            }
          ];
          locations."/nc/remote.php/dav/".extraConfig = ''
            client_max_body_size 100m;
            add_header Set-Cookie "oc_session=secret; Path=/";
            return 207 "method=$request_method uri=$request_uri host=$http_host cookie=[$http_cookie] auth=$http_authorization\n";
          '';
        };
      };
    };

  testScript = ''
    import json

    server.wait_for_unit("nginx.service")
    server.wait_for_open_port(80)

    base = "http://localhost/notatki/"

    def curl(args):
        return server.succeed(f"curl -sS --max-time 20 {args}")

    def headers(args):
        out = curl(f"-D - -o /dev/null {args}")
        return {
            line.split(":", 1)[0].strip().lower(): line.split(":", 1)[1].strip()
            for line in out.splitlines()[1:]
            if ":" in line
        }, out.splitlines()[0]

    with subtest("index.html and wasm/brulion_wasm.js: revalidated, by ETag (store path hash), not by mtime"):
        h, status = headers(base)
        assert " 200" in status, status
        assert h["content-type"] == "text/html; charset=utf-8", h
        assert h["cache-control"] == "no-cache", h
        assert h["x-content-type-options"] == "nosniff", h
        assert "last-modified" not in h, h
        etag = h["etag"]
        _, status = headers(f"-H 'If-None-Match: {etag}' {base}")
        assert " 304" in status, status
        h, status = headers(f"-H 'If-Modified-Since: Thu, 01 Jan 1970 00:00:01 GMT' {base}wasm/brulion_wasm.js")
        assert " 200" in status, status
        assert h["content-type"].startswith("text/javascript"), h
        assert h["cache-control"] == "no-cache", h

    with subtest("base path without the slash redirects"):
        h, status = headers("http://localhost/notatki")
        assert " 301" in status, status
        assert h["location"].endswith("/notatki/"), h

    with subtest("wasm/brulion_wasm_bg.wasm: application/wasm, precompressed, versioned URLs cached for good"):
        h, status = headers(f"{base}wasm/brulion_wasm_bg.wasm?v=abc123")
        assert h["content-type"] == "application/wasm", h
        assert h["cache-control"] == "public, max-age=31536000, immutable", h
        assert "content-encoding" not in h, h
        h, _ = headers(f"-H 'Accept-Encoding: gzip' {base}wasm/brulion_wasm_bg.wasm?v=abc123")
        assert h["content-encoding"] == "gzip", h
        assert h["vary"] == "Accept-Encoding", h
        assert int(h["content-length"]) < 1000000 // 3, h
        h, _ = headers(f"-H 'Accept-Encoding: gzip, deflate, br' {base}wasm/brulion_wasm_bg.wasm?v=abc123")
        assert h["content-encoding"] == "br", h
        assert h["content-type"] == "application/wasm", h
        server.succeed(
            f"curl -sSf -H 'Accept-Encoding: gzip' '{base}wasm/brulion_wasm_bg.wasm?v=abc123' | gunzip"
            " | cmp - /etc/brulion-web-check/wasm/brulion_wasm_bg.wasm"
        )
        server.succeed(
            f"curl -sSf -H 'Accept-Encoding: br' '{base}wasm/brulion_wasm_bg.wasm?v=abc123' | brotli -d"
            " | cmp - /etc/brulion-web-check/wasm/brulion_wasm_bg.wasm"
        )
        h, _ = headers(f"{base}wasm/brulion_wasm_bg.wasm")
        assert h["cache-control"] == "no-cache", h

    with subtest("Vite hashed assets and other files"):
        h, status = headers(f"{base}assets/index-abc123.js")
        assert " 200" in status, status
        assert h["content-type"].startswith("text/javascript"), h
        assert h["cache-control"] == "public, max-age=31536000, immutable", h
        assert h["x-content-type-options"] == "nosniff", h
        h, status = headers(f"{base}assets/index-abc123.css")
        assert " 200" in status, status
        assert h["content-type"].startswith("text/css"), h
        assert h["cache-control"] == "public, max-age=31536000, immutable", h
        h, status = headers(f"{base}wasm/brulion_wasm.js?v=abc123")
        assert " 200" in status, status
        assert h["content-type"].startswith("text/javascript"), h
        assert "immutable" in h["cache-control"], h
        h, _ = headers(f"{base}icons/logo.svg")
        assert h["content-type"].startswith("image/svg+xml"), h
        _, status = headers(f"{base}missing.js")
        assert " 404" in status, status

    with subtest("Nextcloud WebDAV proxy"):
        out = curl(
            "-X PROPFIND -u ala:haslo -H 'Cookie: nc_session=x' -H 'Depth: 1' "
            "'http://localhost/nc/remote.php/dav/files/ala/Notatki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md'"
        )
        assert "method=PROPFIND" in out, out
        assert "uri=/nc/remote.php/dav/files/ala/Notatki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md" in out, out
        assert "host=127.0.0.1:8081" in out, out
        assert "cookie=[]" in out, out
        assert "auth=Basic " in out, out
        h, status = headers("-X PROPFIND http://localhost/nc/remote.php/dav/files/ala/")
        assert " 207" in status, status
        assert "set-cookie" not in h, h
        # Larger than nginx's (1m) and NixOS's (10m) default client_max_body_size.
        server.succeed("head -c 12582912 /dev/zero > /tmp/big")
        out = curl("-X PUT --data-binary @/tmp/big http://localhost/nc/remote.php/dav/files/ala/big.bin")
        assert "method=PUT" in out, out

    with subtest("desktop app and CLI: menu entry, autostart in the tray, brulion-cli"):
        server.succeed("test -x /run/current-system/sw/bin/brulion")
        server.succeed("test -x /run/current-system/sw/bin/brulion-cli")
        server.succeed("brulion-cli version")
        server.succeed("ls /run/current-system/sw/share/applications/*.desktop")
        server.succeed(
            "grep -Ex 'Exec=/nix/store/[^ ]+/bin/brulion --hidden' /etc/xdg/autostart/io.github.januszbit.brulion.desktop"
        )

    with subtest("remote MCP server: password, sign-in, a tool call that writes, revoke"):
        server.succeed(
            "install -d -o brulion-mcp -g brulion-mcp -m 0750 /var/lib/notatki"
            " && printf -- '- żółw błotny\\n' > /var/lib/notatki/Ogród.md"
            " && chown brulion-mcp:brulion-mcp /var/lib/notatki/Ogród.md"
        )
        server.succeed("printf 'Hasło maszyny 123\\n' | brulion-mcp password --stdin")
        server.fail("brulion-mcp serve")
        server.succeed("systemctl restart brulion-mcp.service")
        server.wait_for_open_port(8780)
        out = server.succeed("systemctl show brulion-mcp.service -p User -p ProtectSystem -p NoNewPrivileges")
        assert "User=brulion-mcp" in out and "ProtectSystem=strict" in out and "NoNewPrivileges=yes" in out, out
        token = server.succeed(
            "python3 ${./mcp-flow.py} connect http://localhost:8780 'Hasło maszyny 123'"
        ).strip().splitlines()[-1]
        server.succeed(f"python3 ${./mcp-flow.py} call http://localhost:8780 {token}")
        server.succeed("grep -r 'Zapisane przez łącznik' /var/lib/notatki/journals")
        clients = json.loads(server.succeed("brulion-mcp clients"))
        assert len(clients["result"]["connections"]) == 1, clients
        assert clients["result"]["connections"][0]["write"], clients
        server.succeed("brulion-mcp revoke --all")
        server.succeed(f"python3 ${./mcp-flow.py} refused http://localhost:8780 {token}")
        journal = server.succeed("journalctl -u brulion-mcp.service")
        assert "POST /token 200" in journal, journal
        assert token not in journal and "Hasło maszyny" not in journal, journal
  '';
}
