import {
  AlertTriangle,
  ExternalLink,
  FileWarning,
  Layers,
  RefreshCwOff,
  ShieldAlert,
} from 'lucide-react';
import { useI18n } from '@/i18n/useI18n';
import type { CanvasNode, CanvasPortalInfo, CanvasPortalPreview, CanvasPortalPreviewNode } from '@/rpc';

const PORTAL_HEAD_OFFSET = 40;
const PORTAL_FOOTER_OFFSET = 26;
const PORTAL_SIDE_INSET = 10;
const PORTAL_PREVIEW_PAD = 24;

export interface PortalMiniLayout {
  minX: number;
  minY: number;
  spanW: number;
  spanH: number;
  viewBox: string;
}

/** Compute bounding box and SVG viewBox for a target canvas mini-preview. */
export function computePortalMiniLayout(preview: CanvasPortalPreview): PortalMiniLayout | null {
  if (!preview.nodes || preview.nodes.length === 0) return null;
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const n of preview.nodes) {
    if (!Number.isFinite(n.x) || !Number.isFinite(n.y)) continue;
    const w = Number.isFinite(n.width) && n.width > 0 ? n.width : 120;
    const h = Number.isFinite(n.height) && n.height > 0 ? n.height : 60;
    minX = Math.min(minX, n.x);
    minY = Math.min(minY, n.y);
    maxX = Math.max(maxX, n.x + w);
    maxY = Math.max(maxY, n.y + h);
  }
  if (!Number.isFinite(minX) || !Number.isFinite(minY)) return null;
  minX -= PORTAL_PREVIEW_PAD;
  minY -= PORTAL_PREVIEW_PAD;
  maxX += PORTAL_PREVIEW_PAD;
  maxY += PORTAL_PREVIEW_PAD;
  const spanW = Math.max(120, maxX - minX);
  const spanH = Math.max(80, maxY - minY);
  return {
    minX,
    minY,
    spanW,
    spanH,
    viewBox: `${minX} ${minY} ${spanW} ${spanH}`,
  };
}

/**
 * Project an inner node from a portal's mini-preview into host-canvas coordinates so
 * `interdimensionalEdges` dock directly onto the referenced miniature card inside the portal.
 */
export function projectPortalInnerNodeRect(
  portalNode: CanvasNode,
  innerNodeId?: string | null,
): { x: number; y: number; width: number; height: number } {
  const fallback = {
    x: portalNode.x,
    y: portalNode.y,
    width: portalNode.width,
    height: portalNode.height,
  };
  const portal = portalNode.portal;
  if (!portal || portal.status !== 'ok' || portal.closed || !portal.preview || !innerNodeId) {
    return fallback;
  }
  const inner = portal.preview.nodes?.find((n) => n.id === innerNodeId);
  if (!inner) return fallback;
  const layout = computePortalMiniLayout(portal.preview);
  if (!layout) return fallback;

  const vpW = Math.max(40, portalNode.width - PORTAL_SIDE_INSET * 2);
  const vpH = Math.max(36, portalNode.height - PORTAL_HEAD_OFFSET - PORTAL_FOOTER_OFFSET);
  const scale = Math.min(vpW / layout.spanW, vpH / layout.spanH);
  const renderedW = layout.spanW * scale;
  const renderedH = layout.spanH * scale;
  const offsetX = (vpW - renderedW) / 2;
  const offsetY = (vpH - renderedH) / 2;

  const x = portalNode.x + PORTAL_SIDE_INSET + offsetX + (inner.x - layout.minX) * scale;
  const y = portalNode.y + PORTAL_HEAD_OFFSET + offsetY + (inner.y - layout.minY) * scale;
  const width = Math.max(10, inner.width * scale);
  const height = Math.max(8, inner.height * scale);
  return { x, y, width, height };
}

function miniNodeColorClass(color?: string): string {
  switch (color?.trim().toLowerCase()) {
    case '1':
    case 'red':
    case 'danger':
      return 'canvas-portal-mini__node--danger';
    case '2':
    case 'orange':
    case 'accent':
      return 'canvas-portal-mini__node--accent';
    case '3':
    case 'yellow':
    case 'warning':
      return 'canvas-portal-mini__node--warning';
    case '4':
    case 'green':
    case 'success':
      return 'canvas-portal-mini__node--success';
    case '5':
    case 'cyan':
    case 'link':
      return 'canvas-portal-mini__node--link';
    case '6':
    case 'purple':
    case 'agent':
      return 'canvas-portal-mini__node--agent';
    default:
      return '';
  }
}

export interface CanvasPortalCardProps {
  node: CanvasNode;
  portal: CanvasPortalInfo;
  onOpenTarget: (targetPath: string) => void;
}

export function CanvasPortalCard({ node, portal, onOpenTarget }: CanvasPortalCardProps) {
  const { t } = useI18n();
  const preview = portal.preview ?? null;
  const canOpen = portal.status === 'ok' && Boolean(portal.targetPath);
  const displayTitle =
    preview?.title ||
    portal.targetPath.replace(/^.*\//, '').replace(/\.canvas$/i, '') ||
    portal.targetPath ||
    t('canvasPortalBadge');

  const miniLayout = preview ? computePortalMiniLayout(preview) : null;
  const previewNodes = preview?.nodes ?? [];
  const previewEdges = preview?.edges ?? [];
  const previewNodeMap = new Map<string, CanvasPortalPreviewNode>();
  for (const pn of previewNodes) {
    previewNodeMap.set(pn.id, pn);
  }
  const groupPreviewNodes = previewNodes.filter((n) => n.kind === 'group');
  const cardPreviewNodes = previewNodes.filter((n) => n.kind !== 'group');

  const renderFallback = () => {
    let icon = <AlertTriangle size={16} aria-hidden="true" />;
    let message = t('canvasPortalMissing');
    if (portal.status === 'cycle') {
      icon = <RefreshCwOff size={16} aria-hidden="true" />;
      message = t('canvasPortalCycle');
    } else if (portal.status === 'invalidPath') {
      icon = <ShieldAlert size={16} aria-hidden="true" />;
      message = t('canvasPortalInvalidPath');
    } else if (portal.status === 'invalidCanvas') {
      icon = <FileWarning size={16} aria-hidden="true" />;
      message = t('canvasPortalInvalidCanvas');
    }
    return (
      <div
        className={`canvas-portal__fallback canvas-portal__fallback--${portal.status}`}
        data-testid={`canvas-portal-fallback-${node.id}`}
        data-portal-status={portal.status}
      >
        <div className="canvas-portal__fallback-row">
          {icon}
          <span className="canvas-portal__fallback-msg">{message}</span>
        </div>
        {portal.targetPath ? (
          <span className="canvas-portal__fallback-path voice-meta">{portal.targetPath}</span>
        ) : null}
      </div>
    );
  };

  return (
    <div
      className="canvas-portal"
      data-testid={`canvas-portal-${node.id}`}
      data-portal-status={portal.status}
    >
      <div className="canvas-portal__head">
        <span className="canvas-portal__badge">
          <Layers size={11} aria-hidden="true" />
          <span>{t('canvasPortalBadge')}</span>
        </span>
        {canOpen ? (
          <button
            type="button"
            className="canvas-portal__title-btn"
            data-testid={`canvas-portal-open-${node.id}`}
            aria-label={t('canvasPortalOpenTarget', { target: displayTitle })}
            title={t('canvasPortalOpenTarget', { target: displayTitle })}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              onOpenTarget(portal.targetPath);
            }}
          >
            <span className="canvas-portal__title">{displayTitle}</span>
            <ExternalLink size={12} aria-hidden="true" className="canvas-portal__open-icon" />
          </button>
        ) : (
          <span className="canvas-portal__title canvas-portal__title--static">{displayTitle}</span>
        )}
      </div>

      {portal.status !== 'ok' ? (
        renderFallback()
      ) : portal.closed ? (
        <div className="canvas-portal__closed" data-testid={`canvas-portal-closed-${node.id}`}>
          <span className="canvas-portal__closed-label">{t('canvasPortalClosed')}</span>
          {canOpen ? (
            <button
              type="button"
              className="canvas-portal__closed-btn"
              onPointerDown={(e) => e.stopPropagation()}
              onClick={(e) => {
                e.stopPropagation();
                onOpenTarget(portal.targetPath);
              }}
            >
              {t('canvasPortalOpenBtn')}
            </button>
          ) : null}
        </div>
      ) : preview && miniLayout ? (
        <div
          className="canvas-portal__viewport"
          data-testid={`canvas-portal-preview-${node.id}`}
          role="img"
          aria-label={t('canvasPortalPreviewAria', { target: displayTitle })}
        >
          <svg
            className="canvas-portal-mini"
            viewBox={miniLayout.viewBox}
            preserveAspectRatio="xMidYMid meet"
          >
            {groupPreviewNodes.map((gn) => (
              <g key={gn.id} className="canvas-portal-mini__group">
                <rect
                  x={gn.x}
                  y={gn.y}
                  width={Math.max(40, gn.width)}
                  height={Math.max(30, gn.height)}
                  rx={12}
                  className={`canvas-portal-mini__group-rect ${miniNodeColorClass(gn.color)}`.trim()}
                />
                {gn.label ? (
                  <text
                    x={gn.x + 12}
                    y={gn.y + 20}
                    className="canvas-portal-mini__group-label"
                  >
                    {gn.label.slice(0, 28)}
                  </text>
                ) : null}
              </g>
            ))}

            {previewEdges.map((edge) => {
              const from = previewNodeMap.get(edge.fromNode);
              const to = previewNodeMap.get(edge.toNode);
              if (!from || !to) return null;
              const x1 = from.x + from.width / 2;
              const y1 = from.y + from.height / 2;
              const x2 = to.x + to.width / 2;
              const y2 = to.y + to.height / 2;
              return (
                <line
                  key={edge.id}
                  x1={x1}
                  y1={y1}
                  x2={x2}
                  y2={y2}
                  className="canvas-portal-mini__edge"
                />
              );
            })}

            {cardPreviewNodes.map((cn) => {
              const w = Math.max(40, cn.width);
              const h = Math.max(24, cn.height);
              const fontSize = Math.max(10, Math.min(18, Math.round(Math.min(w, h) * 0.18)));
              const maxChars = Math.max(8, Math.floor((w - 16) / (fontSize * 0.58)));
              const shownLabel =
                cn.label.length > maxChars ? `${cn.label.slice(0, maxChars - 1)}…` : cn.label;
              return (
                <g
                  key={cn.id}
                  data-mini-node-id={cn.id}
                  data-mini-portal={cn.isPortal ? 'true' : undefined}
                  data-mini-cycle={cn.portalCycle ? 'true' : undefined}
                >
                  <rect
                    x={cn.x}
                    y={cn.y}
                    width={w}
                    height={h}
                    rx={8}
                    className={`canvas-portal-mini__node ${miniNodeColorClass(cn.color)} ${
                      cn.isPortal ? 'canvas-portal-mini__node--portal' : ''
                    } ${cn.portalCycle ? 'canvas-portal-mini__node--cycle' : ''}`.trim()}
                  />
                  {shownLabel ? (
                    <text
                      x={cn.x + 10}
                      y={cn.y + Math.min(h / 2 + fontSize * 0.35, fontSize + 12)}
                      fontSize={fontSize}
                      className="canvas-portal-mini__label"
                    >
                      {shownLabel}
                    </text>
                  ) : null}
                </g>
              );
            })}
          </svg>
        </div>
      ) : (
        <div
          className="canvas-portal__empty"
          data-testid={`canvas-portal-preview-${node.id}`}
        >
          {t('canvasPortalEmpty')}
        </div>
      )}

      {preview ? (
        <div className="canvas-portal__footer voice-meta">
          <span>
            {preview.nodeCount} · {preview.edgeCount}
          </span>
          {preview.truncated ? (
            <span>
              {t('canvasPortalTruncated', {
                shown: previewNodes.length,
                total: preview.nodeCount,
              })}
            </span>
          ) : null}
          {preview.cycleDetected ? (
            <span
              className="canvas-portal__cycle-pill"
              data-testid={`canvas-portal-nested-cycle-${node.id}`}
            >
              {t('canvasPortalNestedCycle')}
            </span>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
