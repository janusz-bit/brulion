import { useEffect, useState } from 'react';

export type ViewportMode = 'phone' | 'tablet' | 'desktop';

export interface ViewportClassifyOptions {
  coarsePointer?: boolean;
  androidNative?: boolean;
}

export interface ViewportInfo {
  width: number;
  height: number;
  mode: ViewportMode;
  usesPill: boolean;
  isLandscapePhone: boolean;
}

const PHONE_LANDSCAPE_MAX_HEIGHT = 520;
const PHONE_LANDSCAPE_MAX_WIDTH = 1024;

export function classifyViewport(
  width: number,
  height = 800,
  options: ViewportClassifyOptions = {},
): ViewportInfo {
  const safeHeight = Number.isFinite(height) && height > 0 ? height : 800;
  const isLandscape = width > safeHeight;
  const isPhoneHeight = safeHeight < PHONE_LANDSCAPE_MAX_HEIGHT;
  // A modern phone rotated to landscape (e.g. Pixel 914×411) crosses desktop width breakpoints
  // while keeping a phone-sized vertical height. Keep it in the mobile shell instead of forcing
  // a crushed 3-pane desktop layout.
  const isLandscapePhone =
    isLandscape &&
    isPhoneHeight &&
    (width < PHONE_LANDSCAPE_MAX_WIDTH ||
      Boolean(options.coarsePointer) ||
      Boolean(options.androidNative));

  if (isLandscapePhone) {
    return {
      width,
      height: safeHeight,
      mode: 'phone',
      usesPill: true,
      isLandscapePhone: true,
    };
  }

  const mode: ViewportMode = width < 600 ? 'phone' : width < 900 ? 'tablet' : 'desktop';
  return {
    width,
    height: safeHeight,
    mode,
    usesPill: width < 720,
    isLandscapePhone: false,
  };
}

export function readCurrentViewport(): ViewportInfo {
  if (typeof window === 'undefined') {
    return classifyViewport(1280, 800);
  }
  const coarsePointer =
    typeof window.matchMedia === 'function'
      ? window.matchMedia('(pointer: coarse)').matches
      : false;
  const androidNative =
    typeof document !== 'undefined' && document.documentElement.dataset.androidNative === 'true';
  return classifyViewport(window.innerWidth, window.innerHeight, {
    coarsePointer,
    androidNative,
  });
}

function syncRootDatasets(next: ViewportInfo): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.mobileShell = next.usesPill ? 'true' : 'false';
  document.documentElement.dataset.landscapePhone = next.isLandscapePhone ? 'true' : 'false';
}

export function useViewport(): ViewportInfo {
  const [info, setInfo] = useState<ViewportInfo>(() => {
    const initial = readCurrentViewport();
    syncRootDatasets(initial);
    return initial;
  });

  useEffect(() => {
    const update = () => {
      const next = readCurrentViewport();
      syncRootDatasets(next);
      setInfo((prev) =>
        prev.width === next.width &&
        prev.height === next.height &&
        prev.mode === next.mode &&
        prev.usesPill === next.usesPill &&
        prev.isLandscapePhone === next.isLandscapePhone
          ? prev
          : next,
      );
    };

    syncRootDatasets(info);
    window.addEventListener('resize', update);
    window.addEventListener('orientationchange', update);
    window.addEventListener('brulion:insets', update);
    return () => {
      window.removeEventListener('resize', update);
      window.removeEventListener('orientationchange', update);
      window.removeEventListener('brulion:insets', update);
    };
  }, [info]);

  return info;
}
