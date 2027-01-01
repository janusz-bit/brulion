// Extension settings in the Extensions view (docs/EXTENSIONS.md "Settings"): a built-in's settings
// dialog offers the rows its WASM manifest declares and saves them to the device state key
// `extensions/settings/<id>` that the plugin's `brulion.setting` reads — never to a file no plugin
// reads —, the gym's view rendered by the desktop VM shows what was chosen, and an extension
// loaded for this run (`brulion-cli app load`) has no Approve button, since nothing of it is in
// the notebook to approve.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

/** The app's data folder (`brulion_ipc::profile::app_data_dir`): `vaults/<id>/store.json`. */
function appDataDir(profile) {
  const env = profile.environment();
  const base =
    env.XDG_DATA_HOME ||
    (process.platform === 'win32'
      ? env.LOCALAPPDATA || env.APPDATA
      : process.platform === 'darwin'
        ? path.join(env.HOME, 'Library', 'Application Support')
        : path.join(env.HOME, '.local', 'share'));
  return path.join(base, 'Brulion', 'Brulion');
}

/** The gym's settings as stored in the notebook's device state, or null. */
function storedGymSettings(profile) {
  const vaults = path.join(appDataDir(profile), 'vaults');
  if (!fs.existsSync(vaults)) {
    return null;
  }
  for (const id of fs.readdirSync(vaults)) {
    const file = path.join(vaults, id, 'store.json');
    if (!fs.existsSync(file)) {
      continue;
    }
    const value = JSON.parse(fs.readFileSync(file, 'utf8'))['extensions/settings/silownia'];
    if (value) {
      return value;
    }
  }
  return null;
}

test("a built-in's settings dialog saves the rows its plugin reads, where it reads them", async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'ext-settings-btn-silownia' }, 30_000);
  await app.click({ objectName: 'ext-settings-btn-silownia' });
  await app.waitFor({ objectName: 'ext-setting-rest' }, 30_000);

  for (const key of ['weightUnit', 'restSeconds', 'trackRpe', 'workoutFolder']) {
    assert.equal(await app.exists({ objectName: `ext-setting-${key}` }), false, key);
  }
  assert.ok(await app.exists({ objectName: 'ext-setting-unit-lb' }));

  await app.click({ objectName: 'ext-setting-unit-lb' });
  const stored = await until(
    async () => storedGymSettings(session.profile()),
    'the gym settings in the device state',
    20_000,
  );
  assert.deepEqual(stored, { unit: 'lb' });
  const vault = await app.vault();
  assert.equal(fs.existsSync(path.join(vault, '.brulion', 'ext-settings.json')), false);

  await app.click({ objectName: 'ext-settings-done' });
  await app.waitFor({ objectName: 'ext-settings-dialog', gone: true });
  await app.assertNoJsErrors();
});

test("the gym's view run by the desktop VM shows the unit chosen in its settings", async () => {
  const app = await session.app();
  // A weigh-in of today, written as another program would: 80 kg is 176.4 lb.
  const journal = path.join(await app.vault(), await app.journalFile());
  fs.writeFileSync(journal, '- 80 kg #waga ąćęłńóśźż\n');
  // The VM already ran the gym's views with the unit stored before (the Extensions view lists
  // them): it reads the setting again for the next one.
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'ext-settings-btn-silownia' }, 30_000);
  await app.click({ objectName: 'ext-settings-btn-silownia' });
  await app.waitFor({ objectName: 'ext-setting-unit-kg' }, 30_000);
  await app.click({ objectName: 'ext-setting-unit-kg' });
  await until(
    async () => storedGymSettings(session.profile())?.unit === 'kg',
    'kg in the device state',
    20_000,
  );
  await app.click({ objectName: 'ext-settings-done' });
  await app.waitFor({ objectName: 'ext-settings-dialog', gone: true });

  const weightView = { view: 'extension', extensionId: 'silownia', viewId: 'weight' };
  await app.control.call('navigate', { route: weightView });
  await app.waitFor({ objectName: 'extension-host-view' }, 30_000);
  await app.waitFor({ text: '80 kg' }, 30_000);
  assert.equal(await app.exists({ text: '176,4 lb' }), false);

  // Chosen in the dialog while the VM keeps the notebook open: the view shows it.
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'ext-settings-btn-silownia' }, 30_000);
  await app.click({ objectName: 'ext-settings-btn-silownia' });
  await app.waitFor({ objectName: 'ext-setting-unit-lb' }, 30_000);
  await app.click({ objectName: 'ext-setting-unit-lb' });
  await until(
    async () => storedGymSettings(session.profile())?.unit === 'lb',
    'lb in the device state',
    20_000,
  );
  await app.click({ objectName: 'ext-settings-done' });
  await app.waitFor({ objectName: 'ext-settings-dialog', gone: true });

  await app.control.call('navigate', { route: weightView });
  await app.waitFor({ objectName: 'extension-host-view' }, 30_000);
  await app.waitFor({ text: '176,4 lb' }, 30_000);
  await app.assertNoJsErrors();
});

test('an extension loaded for this run has no Approve button', async () => {
  const app = await session.app();
  // The Extensions view reads the VM's list when it opens: load first, then open it.
  await app.control.call('navigate', { route: 'journal' });
  await app.waitFor({ route: 'journal' });
  const helloWasm = path.resolve(
    import.meta.dirname,
    '../../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm',
  );
  await app.control.call('load', {
    id: 'qa-live',
    wasmBase64: fs.readFileSync(helloWasm).toString('base64'),
  });
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ text: 'qa-live', exact: true }, 30_000);
  assert.equal(await app.exists({ objectName: 'ext-approve-btn-qa-live' }), false);
  assert.equal(await app.exists({ objectName: 'ext-settings-btn-qa-live' }), false);
  await app.assertNoJsErrors();
});
