import { useEffect, useState } from 'react';

export type ViewportMode = 'phone' | 'tablet' | 'desktop';

export interface ViewportInfo {
  width: number;
  mode: ViewportMode;
  usesPill: boolean;
}

export function classifyViewport(width: number): ViewportInfo {
  const mode: ViewportMode = width < 600 ? 'phone' : width < 900 ? 'tablet' : 'desktop';
  return {
    width,
    mode,
    usesPill: width < 720,
  };
}

export function useViewport(): ViewportInfo {
  const getWidth = () => (typeof window === 'undefined' ? 1280 : window.innerWidth);
  const [info, setInfo] = useState<ViewportInfo>(() => classifyViewport(getWidth()));

  useEffect(() => {
    const onResize = () => setInfo(classifyViewport(getWidth()));
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  return info;
}
