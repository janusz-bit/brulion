import { Bot, FolderGit2, GitBranch, Layers } from 'lucide-react';
import { Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function ProjectsView() {
  const { t } = useI18n();
  const projects = useAppStore((s) => s.projects);
  const navigate = useAppStore((s) => s.navigate);

  return (
    <div className="view-container" data-testid="projects-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navProjects')}</h1>
          <p className="view-subtitle">{t('projectsSubtitle')}</p>
        </div>
        <span className="voice-meta view-count-summary">
          {t('projectsCountSummary', { count: projects.length })}
        </span>
      </header>

      {projects.length === 0 ? (
        <EmptyState message={t('projectsEmpty')} />
      ) : (
        <div className="sheet-list">
          {projects.map((project, index) => (
            <div key={project.id} data-project-id={project.id}>
              {index > 0 ? <div className="sheet-divider" /> : null}
              <div className="project-row">
                <div className="project-row__main">
                  <div className="project-row__title-line">
                    <FolderGit2 size={18} className="project-row__icon" aria-hidden="true" />
                    <span className="project-row__name">{project.name}</span>
                    <Chip kind="neutral" icon={<GitBranch size={12} />}>
                      <span className="voice-meta">{project.branch}</span>
                    </Chip>
                  </div>

                  <div className="project-row__path voice-meta">{project.path}</div>

                  <div className="project-row__meta">
                    <Chip kind={project.dirtyCount > 0 ? 'reminder' : 'done'}>
                      <span className="voice-meta">
                        {project.dirtyCount > 0
                          ? t('projectsDirtyFiles', { count: project.dirtyCount })
                          : t('projectsClean')}
                      </span>
                    </Chip>
                    <Chip kind="neutral" icon={<Layers size={12} />}>
                      <span className="voice-meta">
                        {t('projectsWorktrees', { count: project.worktreeCount })}
                      </span>
                    </Chip>
                    <Chip kind={project.openThreads > 0 ? 'agent' : 'neutral'} icon={<Bot size={12} />}>
                      <span className="voice-meta">
                        {t('projectsOpenThreads', { count: project.openThreads })}
                      </span>
                    </Chip>
                  </div>
                </div>

                <div className="project-row__actions">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<Bot size={14} />}
                    onClick={() =>
                      void navigate({ destination: 'agents', project: project.name })
                    }
                  >
                    {t('projectsOpenAgents')}
                  </Button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
