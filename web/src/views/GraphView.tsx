import { useState } from 'react';
import { Badge, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function GraphView() {
  const { t } = useI18n();
  const graph = useAppStore((s) => s.graph);
  const openPage = useAppStore((s) => s.openPage);
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const neighborIds = new Set<string>();
  if (hoveredId) {
    neighborIds.add(hoveredId);
    for (const edge of graph.edges) {
      if (edge.source === hoveredId) neighborIds.add(edge.target);
      if (edge.target === hoveredId) neighborIds.add(edge.source);
    }
  }

  return (
    <div className="view-container view-container--wide" data-testid="graph-view">
      <div className="view-header">
        <div>
          <h1 className="view-title">{t('navGraph')}</h1>
          <p style={{ margin: '4px 0 0', color: 'var(--brulion-fg-muted)', fontSize: 14 }}>
            {t('graphSubtitle')}
          </p>
        </div>
        <Badge>{t('graphConnections', { count: graph.edges.length })}</Badge>
      </div>

      {graph.nodes.length === 0 ? (
        <EmptyState message={t('localGraphEmpty')} />
      ) : (
        <svg viewBox="0 0 440 320" className="graph-canvas" role="img" aria-label={t('navGraph')}>
          {graph.edges.map((edge) => {
            const a = graph.nodes.find((n) => n.id === edge.source);
            const b = graph.nodes.find((n) => n.id === edge.target);
            if (!a || !b) return null;
            const lit = hoveredId ? edge.source === hoveredId || edge.target === hoveredId : true;
            return (
              <line
                key={`${edge.source}-${edge.target}`}
                x1={a.x}
                y1={a.y}
                x2={b.x}
                y2={b.y}
                stroke={lit ? 'var(--brulion-fg-muted)' : 'var(--brulion-fg-faint)'}
                strokeOpacity={lit ? 0.8 : 0.25}
                strokeWidth={lit ? 1.8 : 1}
              />
            );
          })}

          {graph.nodes.map((node) => {
            const lit = !hoveredId || neighborIds.has(node.id);
            const safeX = Math.min(370, Math.max(70, node.x));
            const safeY = Math.min(305, Math.max(24, node.y + 18));
            return (
              <g
                key={node.id}
                style={{ cursor: 'pointer', opacity: lit ? 1 : 0.35 }}
                onMouseEnter={() => setHoveredId(node.id)}
                onMouseLeave={() => setHoveredId(null)}
                onClick={() => void openPage(node.id)}
              >
                <circle
                  cx={node.x}
                  cy={node.y}
                  r={node.isToday ? 8 : 6}
                  fill={node.isToday ? 'var(--brulion-accent)' : 'var(--brulion-bg-canvas)'}
                  stroke={node.isToday ? 'var(--brulion-accent)' : 'var(--brulion-fg)'}
                  strokeWidth={2}
                />
                <text
                  x={safeX}
                  y={safeY}
                  textAnchor="middle"
                  fill="var(--brulion-fg)"
                  fontSize="12"
                >
                  {node.title}
                </text>
              </g>
            );
          })}
        </svg>
      )}
    </div>
  );
}
