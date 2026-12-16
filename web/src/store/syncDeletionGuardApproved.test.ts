import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  BrulionClient,
  createMockTransport,
  type SyncDeletionItemDto,
  type SyncRunResult,
} from "@/rpc";
import type { useAppStore as Store } from "./appStore";

/**
 * "Allow" in the deletion guard sends the list the user approved, so the backend deletes nothing
 * when a fresh pass would delete anything else; a changed list reopens the guard with a warning.
 */

const mocks = vi.hoisted(() => ({
  syncResolveDeletionGuard: vi.fn(),
}));

vi.mock("@/rpc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/rpc")>();
  return {
    ...actual,
    syncResolveDeletionGuard: mocks.syncResolveDeletionGuard,
  };
});

vi.mock("@/rpc/nativeBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/rpc/nativeBridge")>();
  return {
    ...actual,
    syncResolveDeletionGuard: mocks.syncResolveDeletionGuard,
  };
});

const APPROVED: SyncDeletionItemDto[] = [
  { path: "Archiwum/Zażółć-ąćęłńóśźż-1.md", direction: "local" },
  { path: "Archiwum/Zażółć-ąćęłńóśźż-2.md", direction: "local" },
];

function result(over: Partial<SyncRunResult>): SyncRunResult {
  return {
    ok: true,
    state: "synced",
    provider: "Folder",
    lastSyncedAt: "12:00",
    uploaded: 0,
    downloaded: 0,
    deleted: 0,
    merged: 0,
    conflicts: 0,
    message: "",
    encrypted: false,
    needsConfirmation: false,
    pendingDeletions: [],
    ...over,
  };
}

describe('resolveSyncDeletionGuard("allow")', () => {
  let useAppStore: typeof Store;

  beforeEach(async () => {
    mocks.syncResolveDeletionGuard.mockReset();
    // The test setup loaded the store before the mocks: load it again with them.
    vi.resetModules();
    ({ useAppStore } = await import("./appStore"));
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.setState({
      syncPendingDeletions: APPROVED,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
  });

  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it("sends the approved list with the decision", async () => {
    mocks.syncResolveDeletionGuard.mockResolvedValue(result({ deleted: 2 }));
    await useAppStore.getState().resolveSyncDeletionGuard("allow");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith(
      "allow",
      APPROVED,
    );
    expect(useAppStore.getState().syncDeletionGuardOpen).toBe(false);
  });

  it('does not send a list for "keep"', async () => {
    mocks.syncResolveDeletionGuard.mockResolvedValue(result({}));
    await useAppStore.getState().resolveSyncDeletionGuard("keep");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith(
      "keep",
      undefined,
    );
  });

  it("reopens the guard with the fresh list and warns when the list changed", async () => {
    const fresh: SyncDeletionItemDto[] = [
      ...APPROVED,
      { path: "Notatka-0.md", direction: "local" },
    ];
    mocks.syncResolveDeletionGuard.mockResolvedValue(
      result({
        ok: false,
        state: "conflict",
        message:
          "The list of files to delete has changed since it was approved",
        needsConfirmation: true,
        pendingDeletions: fresh,
      }),
    );
    await useAppStore.getState().resolveSyncDeletionGuard("allow");
    const state = useAppStore.getState();
    expect(state.syncDeletionGuardOpen).toBe(true);
    expect(state.syncPendingDeletions).toEqual(fresh);
    expect(state.toasts.some((t) => t.tone === "warning")).toBe(true);
  });
});
