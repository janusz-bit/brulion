/** Today's local calendar day as `YYYY-MM-DD` (the journal's day, never the UTC one). */
export function localTodayIso(now: Date = new Date()): string {
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
}
