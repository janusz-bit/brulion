import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  BrulionClient,
  createMockTransport,
  type SyncDeletionItemDto,
  type SyncRunResult,
} from "@/rpc";
import type { useAppStore as Store } from "./appStore";

/**
 * "Cancel" in the deletion guard closes the modal and drops the held-back list — also when the
 * backend call fails — without an unhandled promise rejection.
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

const PENDING: SyncDeletionItemDto[] = [
  { path: "Notatki/Żółw — łąka.md", direction: "local" },
  { path: "Archiwum/Zażółć-ąćęłńóśźż.md", direction: "remote" },
];

const CANCELLED: SyncRunResult = {
  ok: true,
  state: "local",
  provider: "Folder",
  lastSyncedAt: "12:00",
  uploaded: 0,
  downloaded: 0,
  deleted: 0,
  merged: 0,
  conflicts: 0,
  message: "Sync cancelled; no files were changed",
  encrypted: false,
  needsConfirmation: false,
  pendingDeletions: [],
};

describe('resolveSyncDeletionGuard("cancel")', () => {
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
    useAppStore.setState({
      syncPendingDeletions: PENDING,
      syncDeletionGuardOpen: true,
      toasts: [],
    });
  });

  afterEach(() => {
    process.off("unhandledRejection", unhandled);
    useAppStore.getState().dispose();
  });

  it("closes the modal and clears the held-back list", async () => {
    mocks.syncResolveDeletionGuard.mockResolvedValue(CANCELLED);
    await useAppStore.getState().resolveSyncDeletionGuard("cancel");
    expect(mocks.syncResolveDeletionGuard).toHaveBeenCalledWith("cancel");
    const state = useAppStore.getState();
    expect(state.syncDeletionGuardOpen).toBe(false);
    expect(state.syncPendingDeletions).toEqual([]);
    expect(state.toasts.some((t) => t.tone === "danger")).toBe(false);
  });

  it("closes the modal, surfaces the error and rejects nothing when the call fails", async () => {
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
