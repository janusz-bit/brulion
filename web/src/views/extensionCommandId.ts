/**
 * The VM registers a plugin's commands by their bare name (`start`). Ids that arrive namespaced
 * (`silownia/start`, as errors and palette entries print them) lose the `<extensionId>/` prefix.
 */
export function bareVmCommandId(extensionId: string, commandId: string): string {
  const prefix = `${extensionId}/`;
  return commandId.startsWith(prefix) ? commandId.slice(prefix.length) : commandId;
}
