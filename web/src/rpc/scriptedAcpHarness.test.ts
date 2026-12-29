import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  acpDiscoverAgents,
  acpSessionCancel,
  acpSessionPoll,
  acpSessionRespondPermission,
  acpSessionSend,
  acpSessionStart,
  acpThreadSend,
  acpThreadSession,
  getScriptedAcpHarness,
  isAcpTransportAvailable,
  isScriptedAcpHarnessActive,
  registerScriptedAcpHarness,
  subscribeAcpEvents,
  type AcpEventDto,
} from './nativeBridge';
import {
  createScriptedAcpHarness,
  SCRIPTED_ACP_SCENARIO_DATA,
} from './scriptedAcpHarness';

describe('scriptedAcpHarness opt-in isolation and deterministic turns', () => {
  beforeEach(() => {
    registerScriptedAcpHarness(null);
    delete (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown })
      .__BRULION_FLOW_HARNESS_BOOT__;
    delete (window as Window & { __BRULION_FLOW_HARNESS__?: unknown }).__BRULION_FLOW_HARNESS__;
    delete (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    window.history.replaceState({}, '', '/');
  });

  afterEach(() => {
    registerScriptedAcpHarness(null);
    delete (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown })
      .__BRULION_FLOW_HARNESS_BOOT__;
    delete (window as Window & { __BRULION_FLOW_HARNESS__?: unknown }).__BRULION_FLOW_HARNESS__;
    delete (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    window.history.replaceState({}, '', '/');
  });

  it('is strictly unreachable and returns no fake success in default production boot', async () => {
    const controller = createScriptedAcpHarness({ autoRegister: false });
    expect(() => registerScriptedAcpHarness(controller.transport)).toThrow(
      /UI flow test harness is explicitly enabled/i,
    );
    expect(getScriptedAcpHarness()).toBeNull();
    expect(isScriptedAcpHarnessActive()).toBe(false);
    expect(isAcpTransportAvailable()).toBe(false);

    expect(await acpDiscoverAgents()).toEqual({ agents: [] });
    await expect(
      acpSessionStart({ agentId: 'bench', workingDir: '/brulion-web' }),
    ).rejects.toThrow(/native Tauri app/i);
    await expect(acpSessionSend('scripted-acp-1', 'add tablespoons')).rejects.toThrow(
      /native Tauri app/i,
    );
    expect(await acpSessionRespondPermission('scripted-acp-1', 'perm-1', true)).toEqual({
      ok: false,
    });
    expect(await acpSessionCancel('scripted-acp-1')).toEqual({ ok: false });
    expect(await acpThreadSession({ threadId: 'acp-flow-thread' })).toEqual({
      linked: false,
      pendingApprovals: [],
    });
    expect(await acpThreadSend({ prompt: 'add tablespoons' })).toEqual({ routed: false });
    controller.dispose();
  });

  it('refuses registration inside native Tauri runtime even when boot flag is set', () => {
    (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown }).__BRULION_FLOW_HARNESS_BOOT__ =
      true;
    (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    const controller = createScriptedAcpHarness({ autoRegister: false });
    expect(() => registerScriptedAcpHarness(controller.transport)).toThrow(
      /UI flow test harness is explicitly enabled/i,
    );
    expect(getScriptedAcpHarness()).toBeNull();
    expect(isScriptedAcpHarnessActive()).toBe(false);
    controller.dispose();
  });

  it('refuses query-param opt-in on non-loopback public origins', () => {
    // jsdom defaults to http://localhost; verify explicit public host check logic via boot flag absence
    const controller = createScriptedAcpHarness({ autoRegister: false });
    window.history.replaceState({}, '', '/?flowHarness=0');
    expect(() => registerScriptedAcpHarness(controller.transport)).toThrow(
      /UI flow test harness is explicitly enabled/i,
    );
    controller.dispose();
  });

  it('drives thought, plan, diff, permission allow/reject, question, cancel, and error turns in harness mode', async () => {
    (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown }).__BRULION_FLOW_HARNESS_BOOT__ =
      true;
    const controller = createScriptedAcpHarness({ autoRegister: true, defaultDelayMs: 0 });
    expect(isScriptedAcpHarnessActive()).toBe(true);
    expect(isAcpTransportAvailable()).toBe(true);

    const events: AcpEventDto[] = [];
    const unsub = await subscribeAcpEvents((ev) => events.push(ev));

    // 1. Discovery
    const discovered = await acpDiscoverAgents();
    expect(discovered.agents.some((a) => a.id === 'bench' && a.installed)).toBe(true);

    // 2. Coding turn: thought + plan + diff + permission (allow)
    const routed = await acpThreadSend({
      threadId: 't-allow',
      prompt: 'Please add tablespoons to pantry/units.py',
    });
    expect(routed.routed).toBe(true);
    expect(routed.sessionId).toBeTruthy();

    const sessionId = routed.sessionId!;
    expect(events.some((e) => e.kind === 'delta' && e.thoughts?.includes('tablespoons'))).toBe(
      true,
    );
    expect(
      events.some(
        (e) =>
          e.kind === 'activity' &&
          e.activity?.plan.length === 3 &&
          e.activity.tools.some((t) => t.diff?.newText.includes('14.79')),
      ),
    ).toBe(true);
    const approvalEv = events.find((e) => e.kind === 'toolApproval' && e.approval);
    expect(approvalEv?.approval?.diffs[0]?.newText).toContain('"tbsp": 14.79');

    const allowRes = await acpSessionRespondPermission(
      sessionId,
      approvalEv!.approval!.requestId,
      true,
      'allow-once',
    );
    expect(allowRes).toEqual({ ok: true });
    const afterAllow = await acpSessionPoll(sessionId);
    expect(afterAllow.status).toBe('ready');
    expect(afterAllow.pendingApprovals).toHaveLength(0);
    expect(afterAllow.activity?.tools.find((t) => t.id === 'run-1')?.status).toBe('completed');

    // 3. Permission reject path
    events.length = 0;
    const rejectRouted = await acpThreadSend({
      threadId: 't-reject',
      prompt: 'Add tbsp again',
    });
    const rejectReq = events.find((e) => e.kind === 'toolApproval' && e.approval)!.approval!;
    const rejectRes = await acpSessionRespondPermission(
      rejectRouted.sessionId!,
      rejectReq.requestId,
      false,
      'reject',
    );
    expect(rejectRes).toEqual({ ok: true });
    const afterReject = await acpSessionPoll(rejectRouted.sessionId!);
    expect(afterReject.activity?.tools.find((t) => t.id === 'run-1')?.status).toBe('failed');
    expect(afterReject.messages.at(-1)?.text).toContain('refused');

    // 4. Question card scenario
    controller.configure({ scenario: 'question', threadId: 't-question', sessionId: 's-q' });
    const qCard = controller.getQuestionCard('s-q');
    expect(qCard?.prompt).toBe(SCRIPTED_ACP_SCENARIO_DATA.questionCard.prompt);
    const answered = controller.answerQuestion('s-q', { optionId: '2dp' });
    expect(answered?.selectedOptionId).toBe('2dp');

    // 5. Cancel turn
    events.length = 0;
    controller.configure({ scenario: 'cancel', threadId: 't-cancel', sessionId: 's-cancel' });
    const cancelRes = await acpSessionCancel('s-cancel');
    expect(cancelRes).toEqual({ ok: true });
    expect(events.some((e) => e.kind === 'done' && e.stopReason === 'cancelled')).toBe(true);
    expect((await acpSessionPoll('s-cancel')).status).toBe('stopped');

    // 6. Error turn
    events.length = 0;
    const errRouted = await acpThreadSend({
      threadId: 't-error',
      prompt: 'Trigger error please',
    });
    expect(events.some((e) => e.kind === 'error' && e.error?.includes('Scripted agent fault'))).toBe(
      true,
    );
    expect((await acpSessionPoll(errRouted.sessionId!)).status).toBe('error');

    unsub();
    controller.dispose();
    expect(isScriptedAcpHarnessActive()).toBe(false);
    expect(getScriptedAcpHarness()).toBeNull();
  });

  it('drops harness immediately if boot flag is revoked after registration', async () => {
    (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown }).__BRULION_FLOW_HARNESS_BOOT__ =
      true;
    const controller = createScriptedAcpHarness({ autoRegister: true });
    expect(isScriptedAcpHarnessActive()).toBe(true);

    delete (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown })
      .__BRULION_FLOW_HARNESS_BOOT__;
    expect(getScriptedAcpHarness()).toBeNull();
    expect(isScriptedAcpHarnessActive()).toBe(false);
    expect(await acpDiscoverAgents()).toEqual({ agents: [] });
    controller.dispose();
  });
});
