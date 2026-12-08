import { useViewport } from '@/shell/useViewport';
import { AgentsView } from './AgentsView';

/**
 * Backward-compatible `destination: 'projects'` entry point (Wave 13B).
 *
 * Projects / Code Mode now lives inside the unified Agents screen, so this simply opens
 * `<AgentsView />` already scoped to Projects (git worktrees, diff, terminal and project threads).
 */
export function ProjectsView() {
  const viewport = useViewport();
  return <AgentsView initialScope="projects" compact={viewport.usesPill} />;
}
