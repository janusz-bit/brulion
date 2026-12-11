# Brulion self-hosted browser version implementation (options declared in nix/modules/options.nix):
# static Rust+WASM + React/Vite site behind nginx with gzip/brotli precompression and optional
# Nextcloud WebDAV reverse proxy.
_: {
  flake.modules.nixos.web =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      inherit (lib) mkIf optionalString;
      cfg = config.services.brulion-web;

      webPackage =
        if cfg.package != null then
          cfg.package
        else if cfg.release != null then
          pkgs.callPackage ../../packages/web-release.nix { inherit (cfg.release) version tag hash; }
        else
          null;

      # A directory outside the Nix store (e.g. "/srv/brulion-web", deployed by other means) is
      # served as it is: it cannot be precompressed at build time.
      webInStore =
        webPackage != null
        && (
          lib.isDerivation webPackage
          || builtins.isPath webPackage
          || lib.hasPrefix "${builtins.storeDir}/" (toString webPackage)
        );

      # Copy with .gz (and .br) files next to the originals for gzip_static/brotli_static.
      webRoot =
        if cfg.precompress && webInStore then
          pkgs.callPackage ../../packages/web-site.nix {
            src = webPackage;
            withBrotli = cfg.brotli;
          }
        else
          webPackage;

      inherit (cfg) basePath;

      # nextcloudUrl split into origin and path: https://example.com/nextcloud/ ->
      # { origin = "https://example.com"; path = "/nextcloud"; }.
      nextcloud =
        let
          parts = builtins.match "(https?)://([^/]+)(/.*)?" (lib.removeSuffix "/" cfg.nextcloudUrl);
          path = builtins.elemAt parts 2;
        in
        {
          https = builtins.elemAt parts 0 == "https";
          origin = "${builtins.elemAt parts 0}://${builtins.elemAt parts 1}";
          path = if path == null then "" else path;
        };

      # The proxy keeps Nextcloud's own URL path, so the hrefs in PROPFIND answers
      # (/nextcloud/remote.php/dav/files/...) match the URLs the browser asked for.
      davLocation = "${nextcloud.path}/remote.php/dav/";

      cspValue = lib.escape [ "\"" ] (toString cfg.contentSecurityPolicy);
      frameAncestorsValue = lib.escape [ "\"" ] (toString cfg.frameAncestors);

      # Explicit types: the site's files only (independent of services.nginx.defaultMimeTypes).
      # application/wasm is required for streaming compilation.
      commonConfig = ''
        types {
          text/html html;
          text/javascript js mjs;
          application/wasm wasm;
          application/json json;
          application/manifest+json webmanifest;
          text/css css;
          image/svg+xml svg;
          image/png png;
          image/x-icon ico;
          text/plain txt;
          font/woff2 woff2;
        }
        default_type application/octet-stream;
        charset utf-8;
        charset_types text/plain text/css text/javascript application/json application/manifest+json image/svg+xml;
        gzip_static on;
        gzip_vary on;
        ${optionalString cfg.brotli "brotli_static on;"}
        ${optionalString (!webInStore || !cfg.precompress) ''
          gzip on;
          gzip_types text/javascript application/wasm application/json application/manifest+json text/css image/svg+xml text/plain;
        ''}
        add_header X-Content-Type-Options "nosniff" always;
        add_header Referrer-Policy "no-referrer" always;
        ${optionalString (cfg.frameAncestors != null) ''
          add_header Content-Security-Policy "frame-ancestors ${frameAncestorsValue}" always;
        ''}
        ${optionalString (cfg.frameAncestors == "'self'") ''
          add_header X-Frame-Options "SAMEORIGIN" always;
        ''}
        ${optionalString (cfg.contentSecurityPolicy != null) ''
          add_header Content-Security-Policy "${cspValue}" always;
        ''}
      '';

      # `^~`: regular expression locations of the same host (e.g. Nextcloud's for *.js, *.wasm,
      # *.php) must not take over these paths.
      #
      # Caching: Vite's content-hashed assets under `assets/` (and any URL with `?v=<hash>`) never
      # change and may be cached immutably; everything else (`index.html`, `wasm/brulion_wasm.js`,
      # `wasm/brulion_wasm_bg.wasm`, icons) is revalidated on every use ($brulion_web_cache_control,
      # see commonHttpConfig below). Revalidation works for files in the Nix store too, although they
      # all have the same mtime: nixpkgs' nginx derives their ETag from the store path hash.
      webLocations = {
        "^~ ${basePath}" = {
          alias = "${webRoot}/";
          index = "index.html";
          extraConfig = commonConfig + ''
            add_header Cache-Control $brulion_web_cache_control always;
          '';
        };
        "^~ ${basePath}assets/" = {
          alias = "${webRoot}/assets/";
          extraConfig = commonConfig + ''
            add_header Cache-Control "public, max-age=31536000, immutable" always;
          '';
        };
      }
      // lib.optionalAttrs (basePath != "/") {
        "= ${lib.removeSuffix "/" basePath}".return = "301 ${basePath}";
      }
      // lib.optionalAttrs (cfg.nextcloudUrl != null) {
        "^~ ${davLocation}" = {
          # No URI part: nginx passes the request URI unchanged (as the client encoded it), also
          # with services.nginx.proxyResolveWhileRunning.
          proxyPass = nextcloud.origin;
          # Host must be Nextcloud's ($proxy_host), not this virtual host's; X-Forwarded-Host would
          # make a Nextcloud that trusts this proxy reject the request (untrusted domain).
          recommendedProxySettings = false;
          extraConfig = ''
            proxy_set_header Host $proxy_host;
            proxy_set_header X-Real-IP $remote_addr;
            proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
            proxy_set_header Connection "";
            # Brulion authenticates every request (Basic auth with an app password); Nextcloud's
            # session cookies would trigger its CSRF check ("CSRF check failed").
            proxy_set_header Cookie "";
            proxy_hide_header Set-Cookie;
            proxy_http_version 1.1;
            proxy_request_buffering off;
            proxy_buffering off;
            proxy_connect_timeout 30s;
            proxy_read_timeout 300s;
            proxy_send_timeout 300s;
            client_max_body_size ${cfg.maxUploadSize};
            ${optionalString nextcloud.https ''
              proxy_ssl_server_name on;
              proxy_ssl_verify on;
              proxy_ssl_verify_depth 3;
              proxy_ssl_trusted_certificate ${config.security.pki.caBundle};
            ''}
          '';
        };
      };

      nginxCfg = config.services.nginx;
      vhost = nginxCfg.virtualHosts.${cfg.hostName};
      vhostHasTls = vhost.onlySSL || vhost.addSSL || vhost.forceSSL;
      vhostPorts =
        if vhost.listen != [ ] then
          map (
            l:
            if l.port != null then
              l.port
            else if l.ssl then
              nginxCfg.defaultSSLListenPort
            else
              nginxCfg.defaultHTTPListenPort
          ) vhost.listen
        else
          lib.optional (!vhost.onlySSL) nginxCfg.defaultHTTPListenPort
          ++ lib.optional vhostHasTls nginxCfg.defaultSSLListenPort;
    in
    {
      key = "brulion:nixos:web";

      config = mkIf cfg.enable {
        assertions = [
          {
            assertion = webPackage != null;
            message = ''
              services.brulion-web: set `package` (a directory with the browser build, e.g. from
              scripts/wasm-web-pack.sh) or `release.version` (+ `release.hash`) of a GitHub release.
            '';
          }
        ];

        services.nginx = {
          enable = true;
          additionalModules = lib.optional cfg.brotli pkgs.nginxModules.brotli;
          # Versioned URLs (?v=<hash>) never change; without a version, revalidate.
          commonHttpConfig = ''
            map $arg_v $brulion_web_cache_control {
              "" "no-cache";
              default "public, max-age=31536000, immutable";
            }
          '';
          virtualHosts.${cfg.hostName}.locations = mkIf (webPackage != null) webLocations;
        };

        networking.firewall.allowedTCPPorts = mkIf cfg.openFirewall (lib.unique vhostPorts);
      };
    };
}
