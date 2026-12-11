/**
 * Typed RPC and Event protocol between the thin React web UI and the Rust backend
 * (Tauri v2 commands/events via `src-tauri`, `brulion-wasm`, or the dev/test mock backend).
 *
 * All notebook parsing, indexing, querying, task/calendar computation, editor state,
 * sync, encryption, themes, and AI live in Rust. The frontend only renders snapshots
 * and sends typed commands over this contract.
 *
 * Every payload type and the `RpcMethods` table are generated from the Rust types of
 * `brulion-app-shell` into `protocol.generated.ts` (docs/TAURI.md, "The RPC contract"); this
 * module re-exports them and adds only what cannot be generated.
 *
 * Text positions (offsets, cursors, columns, and ranges) exchanged over this contract
 * are always in UTF-16 code units (JavaScript string indices) of the string the frontend
 * holds; `brulion-app-shell` converts to/from UTF-8 byte offsets at the RPC boundary.
 */

import type { RpcMethods, ShellEvent } from './protocol.generated';

export * from './protocol.generated';

export type RpcMethodName = keyof RpcMethods;
export type RpcParams<M extends RpcMethodName> = RpcMethods[M]['params'];
export type RpcResult<M extends RpcMethodName> = RpcMethods[M]['result'];

export type ShellEventType = ShellEvent['type'];

/** A flashcard review grade as the review buttons offer it (`flashcards.review`'s `rating`). */
export type FlashcardRating = 1 | 2 | 3 | 4;
