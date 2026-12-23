import { RpcCallError, type DrawingSaveParams, type DrawingSceneDto } from '@/rpc';

/** A drawing file as `drawing.read` answers it: equal content has an equal `hash`. */
export function drawingFile(scene: Omit<DrawingSceneDto, 'hash'>): DrawingSceneDto {
  return { ...scene, hash: `#${JSON.stringify(scene)}` };
}

/** Refuses a save as the shell does (`rust/crates/brulion-app-shell/tests/drawing_save_conflict.rs`). */
export function refuseReplacing(
  there: Pick<DrawingSceneDto, 'hash'> | undefined,
  params: Pick<DrawingSaveParams, 'expectedHash' | 'onlyNew'>,
): void {
  if (there && params.onlyNew) throw new RpcCallError('Nothing was written', 'exists');
  if (there && params.expectedHash !== undefined && params.expectedHash !== there.hash) {
    throw new RpcCallError('Nothing was written', 'conflict');
  }
}
