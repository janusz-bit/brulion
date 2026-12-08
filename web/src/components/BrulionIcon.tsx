import type { SVGProps } from 'react';
import {
  BRULION_ICONS,
  type BrulionIconDef,
  type BrulionIconName,
  type BrulionSvgPrimitive,
} from './brulionIconsData';

export type { BrulionIconDef, BrulionIconName, BrulionSvgPrimitive };
export { BRULION_ICONS };

export interface BrulionIconProps extends Omit<SVGProps<SVGSVGElement>, 'name'> {
  name: BrulionIconName;
  size?: number;
  strokeWidth?: number;
  className?: string;
}

function renderPrimitive(primitive: BrulionSvgPrimitive, index: number) {
  switch (primitive.tag) {
    case 'path':
      return <path key={index} {...primitive.attrs} />;
    case 'circle':
      return <circle key={index} {...primitive.attrs} />;
    case 'rect':
      return <rect key={index} {...primitive.attrs} />;
    case 'line':
      return <line key={index} {...primitive.attrs} />;
    case 'polyline':
      return <polyline key={index} {...primitive.attrs} />;
    case 'polygon':
      return <polygon key={index} {...primitive.attrs} />;
    case 'ellipse':
      return <ellipse key={index} {...primitive.attrs} />;
  }
}

/**
 * Renders an authentic pre-rewrite Brulion vector icon extracted from `assets/icons/*.svg`
 * using pure React SVG primitives (no dangerouslySetInnerHTML, 100% CSP/XSS-safe).
 */
export function BrulionIcon({
  name,
  size = 19,
  strokeWidth,
  className,
  'aria-hidden': ariaHidden,
  'aria-label': ariaLabel,
  ...rest
}: BrulionIconProps) {
  const def: BrulionIconDef = BRULION_ICONS[name];
  const resolvedStrokeWidth = strokeWidth ?? def.defaultStrokeWidth ?? 1.85;
  const resolvedAriaHidden = ariaLabel ? ariaHidden : (ariaHidden ?? true);

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={resolvedStrokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={resolvedAriaHidden}
      aria-label={ariaLabel}
      data-brulion-icon={name}
      className={className ? `brulion-icon ${className}` : 'brulion-icon'}
      {...rest}
    >
      {def.primitives.map(renderPrimitive)}
    </svg>
  );
}
