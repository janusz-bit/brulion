import { act, render, screen } from '@testing-library/react';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ViewErrorBoundary } from './ErrorBoundary';
import { resetRenderErrorLogForTests } from './renderErrors';
import {
  applyRenderFaultAttribute,
  clearInjectedRenderFaults,
  setInjectedRenderFault,
} from './renderFaults';

// Render faults made on purpose, for the tests of the real app: armed by the remote control
// alone, and by nothing in the app itself.

let consoleError: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  resetRenderErrorLogForTests();
  consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
});

afterEach(() => {
  clearInjectedRenderFaults();
  consoleError.mockRestore();
});

function Views() {
  return (
    <>
      <ViewErrorBoundary scope="view" name="tasks">
        <p data-testid="view">zadania</p>
      </ViewErrorBoundary>
      <ViewErrorBoundary scope="inspector" layout="panel">
        <p data-testid="inspector">panel</p>
      </ViewErrorBoundary>
    </>
  );
}

describe('an injected render fault', () => {
  it('fails the boundary it names, and only that one, until it is taken back', () => {
    render(<Views />);
    expect(screen.getByTestId('view')).toBeInTheDocument();

    act(() => setInjectedRenderFault('view', true));
    expect(screen.queryByTestId('view')).toBeNull();
    expect(screen.getByTestId('render-error')).toHaveAttribute('data-error-scope', 'view:tasks');
    expect(screen.getByTestId('render-error-message')).toHaveTextContent(
      'Render fault injected by the remote control into "view:tasks"',
    );
    expect(screen.getByTestId('inspector')).toBeInTheDocument();

    // Still armed: "Try again" fails again.
    act(() => screen.getByTestId('render-error-retry').click());
    expect(screen.getByTestId('render-error')).toBeInTheDocument();

    act(() => setInjectedRenderFault('view', false));
    act(() => screen.getByTestId('render-error-retry').click());
    expect(screen.getByTestId('view')).toBeInTheDocument();
    expect(screen.queryByTestId('render-error')).toBeNull();
  });

  it('can name one boundary of a kind (scope:name)', () => {
    render(<Views />);
    act(() => setInjectedRenderFault('view:journal', true));
    expect(screen.getByTestId('view')).toBeInTheDocument();
    act(() => setInjectedRenderFault('view:tasks', true));
    expect(screen.queryByTestId('view')).toBeNull();
  });

  it('follows the attribute the remote control writes: the old name ends, the new one begins', () => {
    render(<Views />);
    act(() => applyRenderFaultAttribute(null, 'inspector'));
    expect(screen.queryByTestId('inspector')).toBeNull();
    expect(screen.getByTestId('view')).toBeInTheDocument();

    act(() => applyRenderFaultAttribute('inspector', 'view'));
    expect(screen.queryByTestId('view')).toBeNull();
    act(() => screen.getAllByTestId('render-error-retry')[1]!.click());
    expect(screen.getByTestId('inspector')).toBeInTheDocument();

    act(() => applyRenderFaultAttribute('view', null));
    act(() => screen.getByTestId('render-error-retry').click());
    expect(screen.getByTestId('view')).toBeInTheDocument();
  });
});

describe('who can arm a render fault', () => {
  const SRC = resolve(dirname(fileURLToPath(import.meta.url)), '..');

  function sources(folder: string): string[] {
    return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
      const path = join(folder, entry.name);
      if (entry.isDirectory()) return entry.name === 'wasm' ? [] : sources(path);
      return /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
    });
  }

  it('is the remote control\'s DOM bridge alone: no other module of the app names the switch', () => {
    const armers = sources(SRC)
      .filter((file) =>
        /\b(setInjectedRenderFault|applyRenderFaultAttribute|clearInjectedRenderFaults)\b/.test(
          readFileSync(file, 'utf8'),
        ),
      )
      .map((file) => relative(SRC, file))
      .sort();
    expect(armers).toEqual(['shell/ipcDomBridge.ts', 'shell/renderFaults.ts']);
  });

  it('is not reachable from the page\'s globals', () => {
    for (const key of Object.keys(window)) {
      expect(key.toLowerCase(), key).not.toContain('renderfault');
    }
    const text = readFileSync(join(SRC, 'shell/renderFaults.ts'), 'utf8');
    expect(text).not.toMatch(/\b(window|globalThis|document|localStorage|location)\b\s*[.[]/);
  });
});
