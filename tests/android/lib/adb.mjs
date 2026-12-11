// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Thin `adb` wrapper for the Android end-to-end lane (docs/TAURI.md "Android end-to-end tests").
// Every call names its device (`adb -s <serial>`): the lane never touches the default device, so a
// phone plugged in over USB next to the emulator is left alone.

import { execFile } from 'node:child_process';

export const PACKAGE = 'io.github.januszbit.brulion';

const ADB = process.env.ADB || 'adb';

function execAdb(args, { timeoutMs = 120_000, binary = false, input } = {}) {
  return new Promise((resolve, reject) => {
    const child = execFile(
      ADB,
      args,
      {
        timeout: timeoutMs,
        maxBuffer: 256 * 1024 * 1024,
        encoding: binary ? 'buffer' : 'utf8',
      },
      (err, stdout, stderr) => {
        if (err) {
          const detail = binary ? '' : String(stdout ?? '');
          err.message = `adb ${args.join(' ')} failed: ${err.message}\n${detail}${stderr ?? ''}`;
          reject(err);
          return;
        }
        resolve(stdout);
      },
    );
    if (input !== undefined) {
      child.stdin.end(input);
    }
  });
}

/**
 * The device to drive: `BRULION_E2E_SERIAL` (or `ANDROID_SERIAL`), else the only running
 * emulator. A physical device is used only when its serial is named explicitly.
 */
export async function resolveSerial() {
  const named = process.env.BRULION_E2E_SERIAL || process.env.ANDROID_SERIAL;
  if (named) return named;
  const out = await execAdb(['devices']);
  const emulators = out
    .split('\n')
    .slice(1)
    .map((line) => line.trim().split(/\s+/))
    .filter(([serial, state]) => serial?.startsWith('emulator-') && state === 'device')
    .map(([serial]) => serial);
  if (emulators.length === 1) return emulators[0];
  throw new Error(
    emulators.length === 0
      ? 'no running emulator: start one or set BRULION_E2E_SERIAL'
      : `several emulators (${emulators.join(', ')}): set BRULION_E2E_SERIAL`,
  );
}

export class Adb {
  constructor(serial) {
    if (!serial) throw new Error('Adb needs a device serial');
    this.serial = serial;
  }

  /** Runs `adb -s <serial> <args…>` and returns stdout (a Buffer with `binary: true`). */
  run(args, options) {
    return execAdb(['-s', this.serial, ...args], options);
  }

  /** Runs one command line in the device shell and returns its stdout. */
  shell(command, options) {
    return this.run(['shell', command], options);
  }

  async waitForBoot(timeoutMs = 300_000) {
    await this.run(['wait-for-device'], { timeoutMs });
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const booted = (await this.shell('getprop sys.boot_completed').catch(() => '')).trim();
      if (booted === '1') return;
      await sleep(1000);
    }
    throw new Error(`${this.serial} did not finish booting in ${timeoutMs / 1000} s`);
  }

  /** The pid of the app's main process, or null when it is not running. */
  async pidOf(pkg = PACKAGE) {
    const out = await this.shell(`pidof ${pkg}`).catch(() => '');
    const pid = Number.parseInt(out.trim().split(/\s+/)[0] ?? '', 10);
    return Number.isFinite(pid) ? pid : null;
  }

  async forward(localPort, remote) {
    await this.run(['forward', `tcp:${localPort}`, remote]);
  }

  async removeForward(localPort) {
    await this.run(['forward', '--remove', `tcp:${localPort}`]).catch(() => {});
  }

  /** The whole screen (system bars included) as PNG bytes. */
  screencap() {
    return this.run(['exec-out', 'screencap', '-p'], { binary: true, timeoutMs: 30_000 });
  }

  /**
   * Locks the screen rotation (0 portrait, 1 landscape). `cmd window user-rotation` (Android
   * 12+) also works where the AOSP images ignore the `user_rotation` setting alone.
   */
  async setRotation(rotation) {
    await this.shell('settings put system accelerometer_rotation 0').catch(() => {});
    await this.shell(`settings put system user_rotation ${rotation}`).catch(() => {});
    await this.shell(`cmd window user-rotation lock ${rotation}`).catch(() => {});
  }

  logcat() {
    return this.run(['logcat', '-d', '-v', 'threadtime'], { timeoutMs: 60_000 });
  }

  clearLogcat() {
    return this.run(['logcat', '-c']).catch(() => {});
  }

  /** The component (package/activity) that currently has the resumed top activity. */
  async resumedActivity() {
    const out = await this.shell('dumpsys activity activities');
    const match =
      /topResumedActivity=ActivityRecord\{[^}]*\s(\S+\/\S+)/.exec(out) ??
      /mResumedActivity: ActivityRecord\{[^}]*\s(\S+\/\S+)/.exec(out) ??
      /ResumedActivity: ActivityRecord\{[^}]*\s(\S+\/\S+)/.exec(out);
    return match ? match[1] : '';
  }
}

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
