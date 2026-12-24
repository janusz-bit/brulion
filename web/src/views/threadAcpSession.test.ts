import { describe, expect, it } from 'vitest';
import type { AcpApprovalRequestDto, AcpEventDto, AcpThreadSessionDto } from '@/rpc';
import { threadAcpSessionOf } from './threadAcpSession';

const reading = (over: Partial<AcpThreadSessionDto> = {}): AcpThreadSessionDto => ({
  linked: true,
  sessionId: 'acp-1',
  agentName: 'Bench Agent',
  status: 'working',
  streamingText: 'Zażółć',
  pendingApprovals: [],
  ...over,
});
const event = (over: Partial<AcpEventDto>): AcpEventDto => ({
  sessionId: 'acp-1',
  kind: 'delta',
  timestampMs: 1_765_000_000_000,
  ...over,
});
const approval: AcpApprovalRequestDto = {
  requestId: 'pytanie-1',
  title: 'python3 -m unittest -q',
  kind: 'execute',
  details: '',
  plan: '',
  options: [],
  diffs: [],
};
const of = (read: AcpThreadSessionDto, heard: AcpEventDto[]) =>
  threadAcpSessionOf('watek-1', read, heard);

describe('threadAcpSessionOf', () => {
  it('is the reading when nothing was heard meanwhile, and none for a thread without a session', () => {
    expect(of(reading(), [])).toMatchObject({
      threadId: 'watek-1',
      sessionId: 'acp-1',
      agentName: 'Bench Agent',
      status: 'working',
      streamingText: 'Zażółć',
    });
    expect(of(reading({ linked: false }), [event({ text: 'jaźń' })])).toBeNull();
  });

  it('adds the question the agent asked after the reading, once', () => {
    const asked = event({ kind: 'toolApproval', approval });
    expect(of(reading(), [asked])).toMatchObject({
      status: 'waiting_approval',
      pendingApprovals: [approval],
    });
    // The reading knows it already.
    expect(
      of(reading({ status: 'waiting_approval', pendingApprovals: [approval] }), [asked]),
    ).toMatchObject({ status: 'waiting_approval', pendingApprovals: [approval] });
  });

  it('still waits for the answer when the words before the question are heard after the reading', () => {
    const waiting = reading({ status: 'waiting_approval', pendingApprovals: [approval] });
    expect(of(waiting, [event({ text: 'Zażółć gęślą' })])).toMatchObject({
      status: 'waiting_approval',
      streamingText: 'Zażółć gęślą',
      pendingApprovals: [approval],
    });
  });

  it('goes on with the text and ends with the turn that ended meanwhile', () => {
    const more = event({ text: 'Zażółć gęślą' });
    expect(of(reading(), [more])?.streamingText).toBe('Zażółć gęślą');
    expect(of(reading(), [more, event({ kind: 'done', text: 'Zażółć gęślą jaźń.' })])).toMatchObject({
      status: 'ready',
      streamingText: '',
      pendingApprovals: [],
    });
  });

  it('is none once the agent was stopped, and ignores the events of other sessions', () => {
    expect(of(reading(), [event({ kind: 'status', status: 'stopped' })])).toBeNull();
    expect(
      of(reading(), [
        event({ sessionId: 'acp-2', kind: 'toolApproval', approval }),
        event({ sessionId: 'acp-2', text: 'obcy' }),
      ]),
    ).toMatchObject({ status: 'working', streamingText: 'Zażółć', pendingApprovals: [] });
  });
});
