// A secret copied in the app — here the key of the notebook's URI links — is on the clipboard
// with the platform's word that it is one, so that clipboard managers do not keep it
// (src-tauri/src/secret_clipboard.rs). What is not a secret is copied the ordinary way.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { after, afterEach, test } from 'node:test';
import { until, useApp, usesPort } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true });

function run(command, args) {
  const done = spawnSync(command, args, { encoding: 'utf8', timeout: 20_000 });
  if (done.error || done.status !== 0) {
    throw new Error(`${command} ${args.join(' ')}: ${done.error?.message ?? done.stderr}`);
  }
  return done.stdout;
}

/** Why this platform's clipboard cannot be read here, or false when it can. */
function noClipboardReader() {
  if (process.platform === 'linux') {
    const found = spawnSync('xclip', ['-version'], { encoding: 'utf8' });
    if (found.error) {
      // In CI the tool is installed: its absence there is a broken lane, not a reason to skip.
      return process.env.CI ? false : 'no xclip on PATH (nix develop has it)';
    }
  }
  return false;
}

/** The clipboard's text and whether it carries the platform's mark of a secret. */
function clipboard() {
  if (process.platform === 'linux') {
    const read = (target) => run('xclip', ['-o', '-selection', 'clipboard', '-t', target]);
    const targets = read('TARGETS').split('\n');
    return {
      text: read('UTF8_STRING'),
      secret:
        targets.includes('x-kde-passwordManagerHint') &&
        read('x-kde-passwordManagerHint') === 'secret',
      kinds: targets,
    };
  }
  if (process.platform === 'darwin') {
    const kinds = run('osascript', [
      '-l',
      'JavaScript',
      '-e',
      'ObjC.import("AppKit"); ObjC.deepUnwrap($.NSPasteboard.generalPasteboard.types).join("\\n")',
    ])
      .trim()
      .split('\n');
    return {
      text: run('pbpaste', []),
      secret: kinds.includes('org.nspasteboard.ConcealedType'),
      kinds,
    };
  }
  const shell = ['-NoProfile', '-NonInteractive', '-STA', '-Command'];
  const kinds = run('powershell', [
    ...shell,
    'Add-Type -AssemblyName System.Windows.Forms; ' +
      '[System.Windows.Forms.Clipboard]::GetDataObject().GetFormats($false) -join "`n"',
  ])
    .trim()
    .split(/\r?\n/);
  return {
    text: run('powershell', [...shell, '[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Raw']).replace(/\r?\n$/, ''),
    secret: kinds.includes('ExcludeClipboardContentFromMonitorProcessing'),
    kinds,
  };
}

// (`false`, not `null`: the test runner runs a test with `skip: null` and reports it skipped.)
const skip = noClipboardReader();

test('the key of the URI links is copied as a secret, an ordinary text is not', { skip }, async () => {
  const app = await session.app();
  await app.control.call('navigate', { route: 'settings' });
  await app.waitFor({ route: 'settings' });
  await app.click({ objectName: 'settings-nav-automation' });
  await app.waitFor({ objectName: 'uri-link-key-create' });
  await app.click({ objectName: 'uri-link-key-create' });
  await app.waitFor({ objectName: 'uri-link-key-copy' });

  // The key as the app shows it once it is revealed.
  await app.click({ objectName: 'uri-link-key-reveal' });
  const key = await until(async () => {
    const [pill] = await app.find({ objectName: 'uri-link-key' });
    return pill && /^[a-z0-9]{16,}$/.test(pill.text) ? pill.text : null;
  }, 'the key is shown');

  await app.click({ objectName: 'uri-link-key-copy' });
  const copied = await until(() => {
    const now = clipboard();
    return now.text === key ? now : null;
  }, 'the key is on the clipboard');
  assert.equal(copied.secret, true, `the clipboard holds: ${copied.kinds.join(', ')}`);

  // The remote control's own address is nobody's secret: an ordinary copy, with no such mark.
  // (Windows has no control socket to show.)
  if (!usesPort) {
    await app.click({ objectName: 'settings-nav-system' });
    const [copy] = await until(async () => {
      const found = await app.find({ objectName: 'settings-remote-socket-copy' });
      return found.length > 0 ? found : null;
    }, 'the remote control card shows its socket');
    await app.click({ handle: copy.handle });
    const plain = await until(() => {
      const now = clipboard();
      return now.text !== key && now.text.endsWith('-control') ? now : null;
    }, 'the socket\'s path is on the clipboard');
    assert.equal(plain.secret, false, `the clipboard holds: ${plain.kinds.join(', ')}`);
  }
  await app.control.call('navigate', { route: 'journal' });
});
