import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  BrulionClient,
  createMockTransport,
  type SyncDeletionItemDto,
  type SyncRunResult,
} from "@/rpc";
import type { useAppStore as Store } from "./appStore";

/**
 * Sync deletion guard decisions:
 * - "allow" sends the exact list the user approved and reopens with a warning if the list changed.
 * - "keep" omits the approved list.
 * - "cancel" closes the modal and drops the held-back list even if the backend call fails.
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

const PENDING_CANCEL: SyncDeletionItemDto[] = [
  { path: "Notatki/Żółw — łąka.md", direction: "local" },
  { path: "Archiwum/Zażółć-ąćęłńóśźż.md", direction: "remote" },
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

describe("resolveSyncDeletionGuard", () => {
  let useAppStore: typeof Store;
  const unhandled = vi.fn();

  beforeEach(async () => {
    mocks.syncResolveDeletionGuard.mockReset();
    unhandled.mockReset();
    process.on("unhandledRejection", unhandled);
    vi.resetModules();
    ({ useAppStore } = await import("./appStore"));
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport()));
  });

  afterEach(() => {
    process.off("unhandledRejection", unhandled);
    useAppStore.getState().dispose();
  });

  it("sends the approved list with allow", async () => {
    useAppStore.setState({
      syncPendingDeletions: APPROVED,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
    mocks.syncResolveDeletionGuard.mockResolvedValue(result({ deleted: 2 }));
    await useAppStore.getState().resolveSyncDeletionGuard("allow");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith(
      "allow",
      APPROVED,
    );
    expect(useAppStore.getState().syncDeletionGuardOpen).toBe(false);
  });

  it('does not send a list for "keep"', async () => {
    useAppStore.setState({
      syncPendingDeletions: APPROVED,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
    mocks.syncResolveDeletionGuard.mockResolvedValue(result({}));
    await useAppStore.getState().resolveSyncDeletionGuard("keep");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith(
      "keep",
      undefined,
    );
  });

  it("reopens the guard with the fresh list and warns when the list changed", async () => {
    useAppStore.setState({
      syncPendingDeletions: APPROVED,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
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

  it("closes the modal and clears the held-back list on cancel", async () => {
    useAppStore.setState({
      syncPendingDeletions: PENDING_CANCEL,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
    mocks.syncResolveDeletionGuard.mockResolvedValue(
      result({
        state: "local",
        message: "Sync cancelled; no files were changed",
      }),
    );
    await useAppStore.getState().resolveSyncDeletionGuard("cancel");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith("cancel");
    const state = useAppStore.getState();
    expect(state.syncDeletionGuardOpen).toBe(false);
    expect(state.syncPendingDeletions).toEqual([]);
    expect(state.toasts.some((t) => t.tone === "danger")).toBe(false);
  });

  it("closes the modal, surfaces the error and rejects nothing when cancel fails", async () => {
    useAppStore.setState({
      syncPendingDeletions: PENDING_CANCEL,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
    mocks.syncResolveDeletionGuard.mockRejectedValue(
      new Error("Invalid deletion guard decision 'cancel'"),
    );
    await expect(
      useAppStore.getState().resolveSyncDeletionGuard("cancel"),
    ).resolves.toBeUndefined();
    await new Promise((resolve) => setTimeout(resolve, 0));
    const state = useAppStore.getState();
    expect(state.syncDeletionGuardOpen).toBe(false);
    expect(state.syncPendingDeletions).toEqual([]);
    expect(state.toasts.some((t) => t.tone === "danger")).toBe(true);
    expect(unhandled).not.toHaveBeenCalled();
  });
});
