import { RpcCallError, type RpcTransport } from '../client';
import type { RpcMethodName, RpcParams, RpcResult } from '../protocol';
import { createAgentsExtensionsHandlers } from './mock/handlers/agentsExtensions';
import { createAppThemeVaultHandlers } from './mock/handlers/appThemeVault';
import { createCanvasBasesIoHandlers } from './mock/handlers/canvasBasesIo';
import { createEditorHandlers } from './mock/handlers/editor';
import { createPagesHandlers } from './mock/handlers/pages';
import { createStudyGymHandlers } from './mock/handlers/studyGym';
import { createSyncSecurityHandlers } from './mock/handlers/syncSecurity';
import { createTasksSearchHandlers } from './mock/handlers/tasksSearch';
import { createMockContext } from './mock/state';
import { ANSWERED_WHILE_LOCKED } from './mock/theme';
import type { MockHandlerMap, MockTransportOptions } from './mock/types';

export { blockChanges } from './mock/blocks';
export {
  computeMockCssVars,
  mockAppSettings,
  NOCNY2_CSS_VARS,
  PAPIER2_CSS_VARS,
} from './mock/theme';
export type { MockTransportOptions } from './mock/types';

export function createMockTransport(options: MockTransportOptions = {}): RpcTransport {
  let handlers!: MockHandlerMap;

  const call = async <M extends RpcMethodName>(
    method: M,
    params: RpcParams<M>,
  ): Promise<RpcResult<M>> => {
    const lockedWidgets =
      method === 'widgets.snapshot' && (params as RpcParams<'widgets.snapshot'>).locked === true;
    if (ctx.isLocked && !lockedWidgets && !ANSWERED_WHILE_LOCKED.has(method)) {
      throw new RpcCallError(
        'Application is locked. Unlock before accessing vault data or changing settings.',
        'locked',
      );
    }
    const handler = handlers[method];
    if (!handler) {
      throw new Error(`Unsupported RPC method: ${String(method)}`);
    }
    return handler(params);
  };

  const ctx = createMockContext(options, call);
  handlers = {
    ...createAppThemeVaultHandlers(ctx),
    ...createPagesHandlers(ctx),
    ...createEditorHandlers(ctx),
    ...createTasksSearchHandlers(ctx),
    ...createSyncSecurityHandlers(ctx),
    ...createAgentsExtensionsHandlers(ctx),
    ...createStudyGymHandlers(ctx),
    ...createCanvasBasesIoHandlers(ctx),
  };

  return {
    kind: 'mock',
    call,
    subscribe: ctx.subscribe,
    dispose: ctx.dispose,
  };
}
