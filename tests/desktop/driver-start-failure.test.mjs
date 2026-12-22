// SPDX-License-Identifier: MIT
//
// The driver itself (lib/app.mjs): an app that starts and listens, but whose window never answers,
// fails its test and is ended. Left running, it kept the test process alive: one such start held
// the whole suite until CI's time limit, without a word about why.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { App, Profile, usesPort } from './lib/app.mjs';

/** Listens as the app does, answers every request without a window, and ignores SIGTERM. */
const STUCK_APP = `#!${process.execPath}
const net = require('node:net');
process.on('SIGTERM', () => console.log('nie zamknę się: żółw'));
net.createServer((socket) => {
  socket.setEncoding('utf8');
  socket.on('error', () => {});
  socket.on('data', (chunk) => {
    for (const line of chunk.split('\\n').filter(Boolean)) {
      socket.write(JSON.stringify({ id: JSON.parse(line).id, ok: true, result: {} }) + '\\n');
    }
  });
}).listen(process.env.BRULION_APP_INSTANCE + '-control', () => console.log('pid ' + process.pid));
`;

test(
  'an app whose window never answers is ended, and its output is in the error',
  { skip: usesPort && 'the stand-in for the app listens on a socket', timeout: 60_000 },
  async () => {
    const profile = new Profile();
    const real = process.env.BRULION_APP;
    try {
      const stuck = path.join(profile.base, 'stuck-app.cjs');
      fs.writeFileSync(stuck, STUCK_APP, { mode: 0o755 });
      process.env.BRULION_APP = stuck;
      const error = await App.start(profile, [], { answersWithin: 500 }).then(
        () => assert.fail('the start was reported as good'),
        (err) => err,
      );
      assert.match(error.message, /the window answers: not within 500 ms/);
      const pid = Number(/^pid (\d+)$/m.exec(error.message)?.[1]);
      assert.ok(pid > 0, `the app's output is in the error:\n${error.message}`);
      assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' }, 'the app is gone');
    } finally {
      if (real === undefined) {
        delete process.env.BRULION_APP;
      } else {
        process.env.BRULION_APP = real;
      }
      profile.remove();
    }
  },
);
