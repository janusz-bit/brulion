import { create } from 'zustand';

/** The slots on the screen, the one that was opened last at the end. */
const useSlots = create<{ slots: HTMLElement[] }>(() => ({ slots: [] }));

function takeMessages(slot: HTMLElement | null) {
  if (!slot) return undefined;
  useSlots.setState(({ slots }) => ({ slots: [...slots, slot] }));
  return () => useSlots.setState(({ slots }) => ({ slots: slots.filter((other) => other !== slot) }));
}

/** Where the window's messages (`ToastStack`) stand in place of its corner, if anywhere. */
export function useToastSlot(): HTMLElement | undefined {
  return useSlots(({ slots }) => slots.at(-1));
}

/**
 * Put into the work surface (a positioned element) of a dialog that fills the window: the messages
 * stand in its lower right corner while the dialog is open. In the window's corner they would lie on
 * the dialog's buttons, and out of the keyboard's reach, which stays inside the dialog.
 */
export function ToastSlot() {
  return <div ref={takeMessages} className="b-toast-slot" />;
}
