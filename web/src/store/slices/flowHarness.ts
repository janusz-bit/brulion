import { getGlobalWasmBridge, setWasmFixedClock, setWasmPersistenceHarnessBypass } from '@/rpc';
import {
  assertFlowHarnessActive,
  configureScriptedAcpForFlowHarness,
  type FlowHarnessBootConfig,
  type FlowHarnessHandle,
  getFixedDateMirror,
  installFlowHarnessHandle,
  isFlowHarnessActive,
  isFlowMotionSuppressed,
  resetScriptedAcpForFlowHarness,
  setFlowFixedClock,
  setFlowHarnessActive,
  setFlowMotionSuppressed,
  teardownFlowHarnessRuntime,
} from '@/shell/flowHarness';
import { getJsErrorSnapshot } from '@/shell/jsErrorLog';
import { getQaCoverageSnapshot } from '@/shell/qaCoverage';
import { getBoundStore } from './shared';

/**
 * Installs the frozen opt-in `window.__BRULION_FLOW_HARNESS__` controller bound to `useAppStore`.
 * Never called on default/production browser boot.
 */
export function installStoreFlowHarness(config?: FlowHarnessBootConfig): FlowHarnessHandle {
  setFlowHarnessActive(true);
  setWasmPersistenceHarnessBypass(true);
  if (config?.motionSuppressed !== undefined) {
    setFlowMotionSuppressed(config.motionSuppressed);
  }

  return installFlowHarnessHandle({
    version: 1,
    isActive: () => isFlowHarnessActive(),
    resetForFlow: (snapshotJson, opts) => getBoundStore().getState().resetForFlow(snapshotJson, opts),
    setFixedClock: (utcMs, timeZone = null) => setFlowFixedClock(utcMs, timeZone),
    getFixedClock: () => getFixedDateMirror(),
    setMotionSuppressed: (suppressed) => setFlowMotionSuppressed(suppressed),
    isMotionSuppressed: () => isFlowMotionSuppressed(),
    exportSnapshot: () => {
      assertFlowHarnessActive('exportSnapshot');
      const bridge = getGlobalWasmBridge();
      if (!bridge || typeof bridge.exportSnapshot !== 'function') {
        throw new Error('brulion-wasm bridge does not support exportSnapshot');
      }
      return bridge.exportSnapshot();
    },
    getStateSummary: () => {
      const s = getBoundStore().getState();
      return {
        ready: s.ready,
        vaultPath: s.vaultPath,
        language: s.language,
        dark: s.dark,
        activeDestination: s.activeDestination,
        activePageId: s.activePageId,
        tabsCount: s.tabs.length,
        toastsCount: s.toasts.length,
        activeTimersCount: s.activeTimers.length,
        jsErrorsCount: getJsErrorSnapshot().count,
        qaCoverageDestinations: getQaCoverageSnapshot().destinations.length,
        flowResetEpoch: s.flowResetEpoch,
      };
    },
    configureScriptedAcp: (scenario) => configureScriptedAcpForFlowHarness(scenario),
    resetScriptedAcp: () => resetScriptedAcpForFlowHarness(),
    dispose: () => {
      teardownFlowHarnessRuntime();
    },
  });
}

/**
 * Post-runtime harness hook called from `main.tsx` ONLY when opt-in flow harness boot was
 * explicitly requested. Synchronizes any pre-boot fixed clock onto the initialized WASM bridge
 * before `App` runs its initial `bootstrap`, then registers `window.__BRULION_FLOW_HARNESS__`.
 */
export function finalizeFlowHarnessBoot(config: FlowHarnessBootConfig): FlowHarnessHandle {
  if (typeof config.fixedClockUtcMs === 'number') {
    setWasmFixedClock(config.fixedClockUtcMs, config.fixedClockTimeZone ?? null);
  }
  return installStoreFlowHarness(config);
}
