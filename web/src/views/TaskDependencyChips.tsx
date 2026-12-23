import { AlertCircle, Check, Lock } from 'lucide-react';
import { Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TaskDependencyRef, TaskItem } from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';

export interface TaskDependencyChipsProps {
  task: Pick<TaskItem, 'id' | 'dependsOn' | 'dependencyCycle'>;
  /** Selects, or opens the page of, the task a `⛔` chip stands for. */
  onOpenDependency: (dependency: TaskDependencyRef) => void;
}

/**
 * A task's `⛔` ids as chips (docs/SYNTAX.md "Dependencies"): one per id, with the text of the task
 * it waits for — red while that task is open, green once it is done or cancelled — and `id?` in
 * red for an id no task carries; then "Dependency cycle" when the task waits for itself through
 * other open tasks. The state is the backend's (`TaskItem.dependsOn`), worked out once for the
 * whole list, so the chips are right after a change of either task, also one made on disk.
 * A chip's test id carries its state (`task-dep-open-…`, `-closed-`, `-missing-`), so a test of the
 * real app, which sees no class, can tell the states apart.
 */
export function TaskDependencyChips({ task, onOpenDependency }: TaskDependencyChipsProps) {
  const { t } = useI18n();
  const dependencies = task.dependsOn ?? [];
  if (dependencies.length === 0 && !task.dependencyCycle) return null;
  return (
    <>
      {dependencies.map((dependency) => {
        const text = dependency.text ? markdownToPreviewText(dependency.text) : '';
        const label = text || dependency.id;
        if (dependency.state === 'missing') {
          return (
            <Chip
              key={dependency.id}
              kind="overdue"
              className="task-dep-chip"
              icon={<AlertCircle size={12} aria-hidden="true" />}
              title={t('tasksDepMissingTitle', { id: dependency.id })}
              ariaLabel={t('tasksDepMissingTitle', { id: dependency.id })}
              data-testid={`task-dep-missing-${task.id}-${dependency.id}`}
            >
              {`${dependency.id}?`}
            </Chip>
          );
        }
        const open = dependency.state === 'open';
        const title = t(open ? 'tasksDepOpenTitle' : 'tasksDepClosedTitle', { title: label });
        return (
          <span
            key={dependency.id}
            role="presentation"
            className="task-dep-chip-wrap"
            onClick={(e) => e.stopPropagation()}
          >
            <Chip
              kind={open ? 'overdue' : 'done'}
              className="task-dep-chip"
              icon={
                open ? <Lock size={12} aria-hidden="true" /> : <Check size={12} aria-hidden="true" />
              }
              title={title}
              ariaLabel={title}
              data-testid={`task-dep-${dependency.state}-${task.id}-${dependency.id}`}
              onClick={dependency.taskId ? () => onOpenDependency(dependency) : undefined}
            >
              {label}
            </Chip>
          </span>
        );
      })}
      {task.dependencyCycle ? (
        <Chip
          kind="overdue"
          className="task-dep-chip"
          icon={<AlertCircle size={12} aria-hidden="true" />}
          title={t('tasksDepCycleTitle')}
          data-testid={`task-dep-cycle-${task.id}`}
        >
          {t('tasksDepCycle')}
        </Chip>
      ) : null}
    </>
  );
}
