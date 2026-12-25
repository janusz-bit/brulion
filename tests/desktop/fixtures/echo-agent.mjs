#!/usr/bin/env node
// An AI agent for the tests (the Agent Client Protocol on stdin and stdout): it answers a message
// with "Odpowiedź: <message>". One that begins with "czekaj" is answered once the file
// `<heard>.go` exists, or when it is stopped.
//
// Usage: echo-agent.mjs <heard>  — every request it gets is added to the file <heard>, a line each.
import { appendFileSync, existsSync } from 'node:fs';
import { createInterface } from 'node:readline';

const heard = process.argv[2];
const say = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
const update = (sessionId, text) =>
  say({
    method: 'session/update',
    params: {
      sessionId,
      update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } },
    },
  });

let sessions = 0;
let waiting = null;

const lines = createInterface({ input: process.stdin });
// (Its server is gone, killed maybe: one still waiting would stay for ever, and keep its folder.)
lines.on('close', () => clearInterval(waiting?.timer));
lines.on('line', (line) => {
  const { id, method, params } = JSON.parse(line);
  appendFileSync(heard, `${JSON.stringify({ method, params })}\n`);
  switch (method) {
    case 'initialize':
      return say({
        id,
        result: {
          protocolVersion: 1,
          agentInfo: { name: 'Próbny', version: '1' },
          agentCapabilities: { loadSession: true },
        },
      });
    case 'session/new':
      sessions += 1;
      return say({ id, result: { sessionId: `sesja-${process.pid}-${sessions}` } });
    case 'session/load':
      return say({ id, result: {} });
    case 'session/cancel':
      clearInterval(waiting?.timer);
      if (waiting) say({ id: waiting.id, result: { stopReason: 'cancelled' } });
      waiting = null;
      return undefined;
    case 'session/prompt': {
      const { text } = params.prompt.at(-1);
      const answer = () => {
        update(params.sessionId, `Odpowiedź: ${text}`);
        say({ id, result: { stopReason: 'end_turn' } });
      };
      if (!text.startsWith('czekaj')) return answer();
      update(params.sessionId, 'Zaczynam. ');
      const timer = setInterval(() => {
        if (!existsSync(`${heard}.go`)) return;
        clearInterval(timer);
        waiting = null;
        answer();
      }, 100);
      waiting = { id, timer };
      return undefined;
    }
    default:
      if (id !== undefined && method) say({ id, error: { code: -32601, message: method } });
      return undefined;
  }
});
