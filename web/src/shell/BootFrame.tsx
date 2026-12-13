/**
 * The frame shown while the app starts: the runtime initialises, `app.bootstrap` answers and the
 * notebook's dictionary loads. It is the same frame `AppShell` shows before it is ready (and the
 * one `index.html` paints before any script runs), so the start shows one steady frame instead of
 * a blank window. It needs no translations: nothing may wait for a dictionary here.
 */
export function BootFrame() {
  return (
    <div
      className="app-shell"
      data-testid="boot-frame"
      style={{ alignItems: 'center', justifyContent: 'center' }}
    >
      <span
        className="b-spinner"
        style={{ width: 22, height: 22 }}
        role="status"
        aria-label="Brulion"
      />
    </div>
  );
}
