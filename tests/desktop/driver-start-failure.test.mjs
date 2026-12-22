// SPDX-License-Identifier: MIT
//
// The driver itself (lib/app.mjs): an app that starts and listens, but whose window never answers,
// fails its test and is ended. Left running, it kept the test process alive: one such start held
// the whole suite until CI's time limit, without a word about why.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { afterEach, test } from 'node:test';
import { App, Profile, useApp, usesPort } from './lib/app.mjs';

/** Listens as the app does and answers every request without a window. */
const stuckApp = (onSigterm) => `#!${process.execPath}
const net = require('node:net');
process.on('SIGTERM', () => { ${onSigterm} });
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

const options = {
  skip: usesPort && 'the stand-in for the app listens on a socket',
  timeout: 60_000,
};
const realApp = process.env.BRULION_APP;
const profiles = [];

afterEach(() => {
  if (realApp === undefined) {
    delete process.env.BRULION_APP;
  } else {
    process.env.BRULION_APP = realApp;
  }
  profiles.splice(0).forEach((profile) => profile.remove());
});

/** A profile whose app is the stand-in. */
function stuckProfile(onSigterm) {
  const profile = new Profile();
  profiles.push(profile);
  process.env.BRULION_APP = path.join(profile.base, 'stuck-app.cjs');
  fs.writeFileSync(process.env.BRULION_APP, stuckApp(onSigterm), { mode: 0o755 });
  return profile;
}

for (const [app, onSigterm, words] of [
  ['that ignores SIGTERM', "console.log('nie zamknę się: żółw')", /nie zamknę się: żółw/],
  ['that ends on SIGTERM', "console.log('ostatnie słowo: jaźń'); process.exit(0)", /ostatnie słowo: jaźń/],
]) {
  test(`an app without a window ${app} is ended, and all it wrote is in the error`, options, async () => {
    const profile = stuckProfile(onSigterm);
    const error = await App.start(profile, [], { answersWithin: 500 }).then(
      () => assert.fail('the start was reported as good'),
      (err) => err,
    );
    assert.match(error.message, /the window answers: not within 500 ms/);
    assert.match(error.message, words);
    const pid = Number(/^pid (\d+)$/m.exec(error.message)?.[1]);
    assert.ok(pid > 0, `the app's output is in the error:\n${error.message}`);
    assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' }, 'the app is gone');
  });
}

test('a first start that failed is what restart() reports, and nothing is started again', options, async () => {
  const hooks = { after: () => {}, afterEach: () => {} };
  const session = useApp(hooks);
  // A file that is not there: the start fails at once.
  process.env.BRULION_APP = path.join(stuckProfile('').base, 'nie-ma-żółwia');
  await assert.rejects(session.app(), /No app at .*nie-ma-żółwia/);
  profiles.push(session.profile());

  stuckProfile('process.exit(0)');
  await assert.rejects(session.restart(), /No app at .*nie-ma-żółwia/);
});
