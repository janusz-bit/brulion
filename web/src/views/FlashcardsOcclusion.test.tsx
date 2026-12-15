import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { FlashcardOcclusion, FlashcardOcclusionMask } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  OcclusionEditor,
  OcclusionPicture,
  normalizeMask,
  occlusionImageTarget,
  rectBetween,
} from './FlashcardsOcclusion';

// jsdom has no PointerEvent: a MouseEvent with a pointer id carries the coordinates and button.
if (typeof window.PointerEvent === 'undefined') {
  class TestPointerEvent extends MouseEvent {
    readonly pointerId: number;
    constructor(type: string, init: PointerEventInit = {}) {
      super(type, init);
      this.pointerId = init.pointerId ?? 0;
    }
  }
  window.PointerEvent = TestPointerEvent as unknown as typeof PointerEvent;
}

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  vi.restoreAllMocks();
});

const MASKS: FlashcardOcclusionMask[] = [
  { group: 1, x: 1000, y: 1000, width: 2000, height: 1000, label: 'Aorta', hint: 'tętnica' },
  { group: 2, x: 5000, y: 5000, width: 1000, height: 1000, label: 'Lewa komora', hint: '' },
  { group: 2, x: 6250, y: 5000, width: 500, height: 500, label: 'Lewa komora', hint: '' },
];

const OCCLUSION: FlashcardOcclusion = {
  image: 'Serce człowieka.png',
  imageLine: 3,
  group: 2,
  masks: MASKS,
  caption: 'Serce — budowa',
};

/** Gives the editor's stage a 400 × 200 box at (100, 50). */
function sizeStage(stage: HTMLElement) {
  stage.getBoundingClientRect = () =>
    ({ left: 100, top: 50, width: 400, height: 200, right: 500, bottom: 250, x: 100, y: 50 }) as DOMRect;
}

describe('picture occlusion cards in FlashcardsView', () => {
  it('covers the card group with opaque masks, outlines the other groups and reveals on flip', () => {
    const { rerender } = render(
      <OcclusionPicture occlusion={OCCLUSION} src="/Serce człowieka.png" revealed={false} />,
    );
    const stage = screen.getByTestId('occlusion-stage');
    expect(within(stage).getByRole('img', { name: 'Serce człowieka.png' })).toBeInTheDocument();

    const sibling = screen.getByTestId('occlusion-mask-0');
    expect(sibling).toHaveAttribute('data-kind', 'sibling');
    expect(sibling.style.left).toBe('10%');
    expect(sibling.style.width).toBe('20%');
    expect(sibling).not.toHaveTextContent('Aorta');

    const active = screen.getByTestId('occlusion-mask-1');
    expect(active).toHaveAttribute('data-kind', 'active');
    expect(active.style.top).toBe('50%');
    expect(active.style.height).toBe('10%');
    expect(active).toHaveTextContent('?');
    expect(active).not.toHaveTextContent('Lewa komora');
    expect(screen.getByTestId('occlusion-mask-2').style.left).toBe('62.5%');

    rerender(<OcclusionPicture occlusion={OCCLUSION} src="/Serce człowieka.png" revealed />);
    expect(screen.getByTestId('occlusion-mask-1')).toHaveAttribute('data-kind', 'revealed');
    expect(screen.getByTestId('occlusion-mask-1')).toHaveTextContent('Lewa komora');
    expect(screen.getByTestId('occlusion-mask-0')).toHaveAttribute('data-kind', 'sibling');

    // Zoom doubles the picture's width; the masks stay in per cents of it.
    fireEvent.click(screen.getByTestId('occlusion-zoom'));
    expect(screen.getByTestId('occlusion-review')).toHaveAttribute('data-zoomed', 'true');
    expect(screen.getByTestId('occlusion-mask-2').style.left).toBe('62.5%');
  });

  it('shows the hint on the hidden mask and a notice when the picture is missing', () => {
    const { rerender } = render(
      <OcclusionPicture occlusion={{ ...OCCLUSION, group: 1 }} src="/a.png" revealed={false} />,
    );
    expect(screen.getByTestId('occlusion-mask-0')).toHaveTextContent('tętnica');
    rerender(<OcclusionPicture occlusion={OCCLUSION} src={null} revealed={false} />);
    expect(screen.getByTestId('occlusion-missing')).toHaveTextContent('Serce człowieka.png');
  });

  it('draws, labels, moves and deletes masks and saves them normalized', async () => {
    const onSave = vi.fn(async () => {});
    render(
      <OcclusionEditor
        image="Płuca.png"
        src="/Płuca.png"
        masks={[MASKS[0]!]}
        onSave={onSave}
        onClose={() => {}}
      />,
    );
    const stage = screen.getByTestId('occlusion-editor-stage');
    sizeStage(stage);
    expect(screen.getByTestId('occlusion-save')).toBeDisabled();

    // Draw from (25 %, 10 %) to (40 %, 60 %).
    fireEvent.pointerDown(stage, { clientX: 200, clientY: 70, button: 0, pointerId: 1 });
    fireEvent.pointerMove(stage, { clientX: 260, clientY: 170, pointerId: 1 });
    fireEvent.pointerUp(stage, { clientX: 260, clientY: 170, pointerId: 1 });
    expect(screen.getByTestId('occlusion-row-1')).toBeInTheDocument();
    expect(screen.getByTestId('occlusion-group-1')).toHaveValue(2);
    fireEvent.change(screen.getByTestId('occlusion-label-1'), { target: { value: 'Płuco prawe' } });
    fireEvent.change(screen.getByTestId('occlusion-hint-1'), { target: { value: 'większe' } });

    // A click without a drag draws nothing.
    fireEvent.pointerDown(stage, { clientX: 450, clientY: 200, button: 0, pointerId: 2 });
    fireEvent.pointerUp(stage, { clientX: 450, clientY: 200, pointerId: 2 });
    expect(screen.queryByTestId('occlusion-row-2')).toBeNull();

    // Move the first mask 10 % right.
    const first = screen.getByTestId('occlusion-edit-mask-0');
    fireEvent.pointerDown(first, { clientX: 160, clientY: 80, button: 0, pointerId: 3 });
    fireEvent.pointerMove(stage, { clientX: 200, clientY: 80, pointerId: 3 });
    fireEvent.pointerUp(stage, { clientX: 200, clientY: 80, pointerId: 3 });
    expect(screen.getByTestId('occlusion-edit-mask-0').style.left).toBe('20%');

    // Add one with the button, then delete it.
    fireEvent.click(screen.getByTestId('occlusion-add'));
    expect(screen.getByTestId('occlusion-row-2')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('occlusion-delete-2'));
    expect(screen.queryByTestId('occlusion-row-2')).toBeNull();

    fireEvent.click(screen.getByTestId('occlusion-save'));
    await waitFor(() => expect(onSave).toHaveBeenCalledTimes(1));
    expect(onSave).toHaveBeenCalledWith([
      { group: 1, x: 2000, y: 1000, width: 2000, height: 1000, label: 'Aorta', hint: 'tętnica' },
      { group: 2, x: 2500, y: 1000, width: 1500, height: 5000, label: 'Płuco prawe', hint: 'większe' },
    ]);
  });

  it('opens a deck picture from the Pictures tab and saves its masks through flashcards.saveOcclusion', async () => {
    const client = new BrulionClient(createMockTransport());
    const callSpy = vi.spyOn(client, 'call');
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'flashcards' });
    });
    const view = await screen.findByTestId('flashcards-view');
    fireEvent.click(within(view).getByTestId('flashcards-tab-pictures'));
    const picture = await screen.findByTestId('occlusion-picture');
    expect(picture).toHaveTextContent('serce.png');
    fireEvent.click(picture);

    const stage = await screen.findByTestId('occlusion-editor-stage');
    sizeStage(stage);
    fireEvent.pointerDown(stage, { clientX: 140, clientY: 70, button: 0, pointerId: 1 });
    fireEvent.pointerMove(stage, { clientX: 220, clientY: 130, pointerId: 1 });
    fireEvent.pointerUp(stage, { clientX: 220, clientY: 130, pointerId: 1 });
    fireEvent.change(screen.getByTestId('occlusion-label-0'), { target: { value: 'Przedsionek' } });
    fireEvent.click(screen.getByTestId('occlusion-save'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('flashcards.saveOcclusion', {
        pageId: 'page-nocny2',
        image: 'serce.png',
        imageLine: 4,
        masks: [
          { group: 1, x: 1000, y: 1000, width: 2000, height: 3000, label: 'Przedsionek', hint: '' },
        ],
      });
    });
    // Back on the list, the picture shows its mask.
    await waitFor(() => expect(screen.getByTestId('occlusion-picture')).toHaveTextContent('1'));
  });

  it('reviews an occlusion card in the view: masks over the picture, reveal on flip, edit its masks', async () => {
    const client = new BrulionClient(createMockTransport());
    const call = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      const res = await (call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      if (method === 'flashcards.due') {
        const due = res as { cards: unknown[] };
        return {
          ...due,
          cards: [
            {
              id: 'fc-occl',
              deck: '#fiszki/anatomia',
              front: 'Serce — budowa\n\n![[Serce człowieka.png]]',
              back: 'Lewa komora, Lewa komora',
              pageId: 'page-nocny2',
              intervalDays: 0,
              reps: 0,
              intervalPreviews: [1, 3, 7, 14],
              occlusion: OCCLUSION,
            },
            ...due.cards,
          ],
        };
      }
      return res;
    }) as typeof client.call);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'flashcards' });
    });
    const stageEl = await screen.findByTestId('flashcard-stage');
    expect(stageEl).toHaveAttribute('data-card-id', 'fc-occl');
    const front = within(stageEl).getByTestId('flashcard-front');
    expect(front).toHaveTextContent('Serce — budowa');
    expect(within(front).getByTestId('occlusion-mask-1')).toHaveAttribute('data-kind', 'active');
    expect(front).not.toHaveTextContent('Lewa komora');

    fireEvent.keyDown(window, { key: ' ' });
    await waitFor(() => expect(stageEl).toHaveAttribute('data-flipped', 'true'));
    expect(within(front).getByTestId('occlusion-mask-1')).toHaveAttribute('data-kind', 'revealed');
    expect(within(stageEl).getByTestId('flashcard-back')).toHaveTextContent('Lewa komora, Lewa komora');

    fireEvent.click(within(stageEl).getByTestId('occlusion-edit'));
    const editor = await screen.findByTestId('occlusion-editor');
    expect(within(editor).getAllByTestId(/^occlusion-row-/)).toHaveLength(3);
    expect(within(editor).getByTestId('occlusion-label-1')).toHaveValue('Lewa komora');
  });

  it('keeps masks inside the picture and decodes Markdown link targets', () => {
    expect(normalizeMask({ group: 0, x: 9990, y: -5, width: 50, height: 20000, label: '', hint: '' }))
      .toEqual({ group: 1, x: 9900, y: 0, width: 100, height: 10000, label: '', hint: '' });
    expect(rectBetween({ x: 8000, y: 500 }, { x: 12000, y: -100 })).toEqual({
      x: 8000,
      y: 0,
      width: 2000,
      height: 500,
    });
    expect(occlusionImageTarget('Obrazy/%C5%BB%C3%B3%C5%82w.png')).toBe('Obrazy/Żółw.png');
    expect(occlusionImageTarget('Obrazy/100%.png')).toBe('Obrazy/100%.png');
  });
});
