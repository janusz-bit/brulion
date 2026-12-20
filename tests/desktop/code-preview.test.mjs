// End-to-end verification of Code mode script `previewUrl` in-app Tauri desktop windows:
// 1. Loads `previewUrl` from both `.brulion/scripts.json` and `t3.json` in the real desktop app.
// 2. Opens the preview URL in a dedicated in-app Tauri `WebviewWindow` (confirmed by a live HTTP
//    request hitting our local loopback server).
// 3. Verifies IPC isolation at runtime inside the opened preview window: `window.__TAURI__` is
//    undefined and both app (`default_vault_dir`) and plugin (`plugin:os|platform`) IPC commands
//    are rejected.
// 4. Verifies re-opening another path on the same origin navigates the existing preview window.
// 5. Verifies unsafe schemes (`javascript:alert(1)`) are rejected cleanly in the Scripts modal.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { App, Profile, until } from './lib/app.mjs';

const IDENTIFIER = 'io.github.januszbit.brulion';

function configDir(profile) {
  switch (process.platform) {
    case 'win32':
      return path.join(process.env.APPDATA ?? '', IDENTIFIER);
    case 'darwin':
      return path.join(profile.home, 'Library', 'Application Support', IDENTIFIER);
    default:
      return path.join(profile.home, '.config', IDENTIFIER);
  }
}

function previewProbeHtml() {
  return `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Brulion Code Preview Probe</title></head>
<body>
  <h1 id="status">Preview Loaded</h1>
  <script>
    (async () => {
      const report = {
        hasGlobalTauri: typeof window.__TAURI__ !== 'undefined',
        hasInternals: typeof window.__TAURI_INTERNALS__ !== 'undefined',
        appCommandDenied: false,
        appCommandResult: null,
        appCommandError: null,
        pluginCommandDenied: false,
        pluginCommandResult: null,
        pluginCommandError: null,
      };
      const invoke = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
      if (typeof invoke === 'function') {
        try {
          report.appCommandResult = await invoke('default_vault_dir', {});
        } catch (err) {
          report.appCommandDenied = true;
          report.appCommandError = String(err);
        }
        try {
          report.pluginCommandResult = await invoke('plugin:os|platform', {});
        } catch (err) {
          report.pluginCommandDenied = true;
          report.pluginCommandError = String(err);
        }
      } else {
        report.appCommandDenied = true;
        report.pluginCommandDenied = true;
      }
      await fetch('/ipc-probe', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify(report),
      });
    })();
  </script>
</body>
</html>`;
}

let server;
let profile;
let app;

afterEach(async (t) => {
  const folder = process.env.BRULION_E2E_ARTIFACTS;
  if (!folder || t.passed !== false || !app) {
    return;
  }
  fs.mkdirSync(folder, { recursive: true });
  const name = `code-preview-${t.name}`.replace(/[^\p{L}\p{N}]+/gu, '-');
  fs.writeFileSync(path.join(folder, `${name}.log`), app.log());
  try {
    fs.writeFileSync(
      path.join(folder, `${name}.state.json`),
      JSON.stringify(await app.state(), null, 2),
    );
    await app.screenshot(path.join(path.resolve(folder), `${name}.png`));
  } catch {
    // Ignore screenshot failures if the app exited.
  }
});

after(async () => {
  await app?.stop();
  await new Promise((resolve) => {
    if (!server) {
      resolve();
      return;
    }
    server.close(() => resolve());
  });
  profile?.remove();
});

test('Code mode opens script previewUrl in an IPC-isolated in-app desktop WebviewWindow', async () => {
  const seenPaths = [];
  let ipcProbeReport = null;

  server = http.createServer((req, res) => {
    const reqUrl = req.url ?? '/';
    if (req.method === 'POST' && reqUrl === '/ipc-probe') {
      let body = '';
      req.on('data', (chunk) => {
        body += chunk.toString('utf8');
      });
      req.on('end', () => {
        try {
          ipcProbeReport = JSON.parse(body);
        } catch {
          ipcProbeReport = { parseError: body };
        }
        res.writeHead(204);
        res.end();
      });
      return;
    }
    seenPaths.push(reqUrl);
    if (reqUrl === '/preview') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(previewProbeHtml());
      return;
    }
    if (reqUrl === '/preview-second') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end('<!doctype html><html><body><h1>Second Preview Route</h1></body></html>');
      return;
    }
    res.writeHead(404);
    res.end('not found');
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  assert.ok(address && typeof address === 'object', 'loopback server bound to a port');
  const baseUrl = `http://127.0.0.1:${address.port}`;

  // Prepare isolated profile, temp project with `.brulion/scripts.json` + `t3.json`, and shell-state.json.
  profile = new Profile();
  const projectDir = path.join(profile.base, 'demo-preview-project');
  fs.mkdirSync(path.join(projectDir, '.brulion'), { recursive: true });
  fs.writeFileSync(
    path.join(projectDir, '.brulion', 'scripts.json'),
    JSON.stringify(
      {
        scripts: [
          {
            id: 'dev-preview',
            name: 'Podgląd żółwia',
            command: 'echo preview-ok',
            source: 'project',
            previewUrl: `${baseUrl}/preview`,
            autoOpenPreview: false,
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );
  fs.writeFileSync(
    path.join(projectDir, 't3.json'),
    JSON.stringify(
      {
        scripts: [
          {
            name: 'Docs',
            command: 'echo docs-ok',
            previewUrl: `${baseUrl}/preview-second`,
            autoOpenPreview: false,
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );

  const cfgDir = configDir(profile);
  fs.mkdirSync(cfgDir, { recursive: true });
  fs.writeFileSync(
    path.join(cfgDir, 'shell-state.json'),
    JSON.stringify(
      {
        codeProjects: [
          {
            id: 'proj-preview',
            name: 'Demo Preview',
            rootPath: projectDir,
            addedAt: '2026-12-14 12:00',
          },
        ],
      },
      null,
      2,
    ),
    'utf8',
  );

  app = await App.start(profile);
  await app.finishSetup();

  // Navigate to Code mode / Projects workspace and wait for scripts & dock toolbar preview button.
  await app.control.call('navigate', { route: 'projects' });
  await app.waitFor({ objectName: 'agents-dock-project-toolbar' }, 20_000);
  await app.waitFor({ objectName: 'code-preview-btn' }, 15_000);

  // Open Scripts modal and confirm both `.brulion/scripts.json` and `t3.json` preview actions appear.
  await app.click({ objectName: 'code-scripts-btn' });
  await app.waitFor({ objectName: 'code-scripts-modal' }, 15_000);
  await app.waitFor({ objectName: 'code-script-preview-custom-0' }, 15_000);
  await app.waitFor({ objectName: 'code-script-preview-pkg-0' }, 15_000);

  // Click custom script Preview -> opens in-app Tauri desktop WebviewWindow and loads `/preview`.
  await app.click({ objectName: 'code-script-preview-custom-0' });
  await until(
    () => (seenPaths.includes('/preview') ? true : null),
    `in-app preview window loads ${baseUrl}/preview`,
    20_000,
  );
  await until(
    () => ipcProbeReport,
    'in-app preview window completes IPC isolation probe',
    20_000,
  );

  assert.equal(ipcProbeReport.hasGlobalTauri, false, JSON.stringify(ipcProbeReport));
  assert.equal(ipcProbeReport.appCommandDenied, true, JSON.stringify(ipcProbeReport));
  assert.equal(ipcProbeReport.appCommandResult, null, JSON.stringify(ipcProbeReport));
  assert.equal(ipcProbeReport.pluginCommandDenied, true, JSON.stringify(ipcProbeReport));
  assert.equal(ipcProbeReport.pluginCommandResult, null, JSON.stringify(ipcProbeReport));

  // Click `t3.json` script Preview on the same origin -> reuses & navigates existing preview window.
  await app.click({ objectName: 'code-script-preview-pkg-0' });
  await until(
    () => (seenPaths.includes('/preview-second') ? true : null),
    `existing in-app preview window navigates to ${baseUrl}/preview-second`,
    20_000,
  );

  // Typing an unsafe `javascript:` URL and clicking Preview must be rejected cleanly in the UI.
  await app.click({ objectName: 'code-script-preview-url-0' });
  await app.key('Ctrl+A');
  await app.type('javascript:alert(1)');
  await app.click({ objectName: 'code-script-preview-custom-0' });
  await app.waitFor({ objectName: 'code-scripts-error' }, 10_000);
});
