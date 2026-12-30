import { useEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon, Button, Popover } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PageDetail, TreeFolder, TreePageRef } from '@/rpc';
import { buildFolderTree, normalizeFolderPath, type FolderTreeNode } from './folderTree';

export interface BreadcrumbSegment {
  key: string;
  label: string;
  /** `undefined` means vault root (`pages`). */
  createFolderId: string | undefined;
  allowCreate: boolean;
  subfolders: FolderTreeNode[];
  notes: TreePageRef[];
}

export interface FolderBreadcrumbsProps {
  page: Pick<PageDetail, 'id' | 'folderId' | 'folderName' | 'title'>;
  folders: readonly TreeFolder[];
  onOpenPage: (pageId: string) => void;
  onCreatePageInFolder: (folderId: string | undefined) => void;
}

interface PopoverBrowseFrame {
  key: string;
  label: string;
  createFolderId: string | undefined;
  allowCreate: boolean;
  subfolders: FolderTreeNode[];
  notes: TreePageRef[];
}

function isRootFolderId(rawId: string | undefined, folders: readonly TreeFolder[]): boolean {
  const trimmed = (rawId ?? '').trim();
  if (!trimmed || trimmed === 'pages' || trimmed === 'folder-pages' || trimmed === 'root') {
    return true;
  }
  return folders.some((f) => f.systemKind === 'pages' && f.id === trimmed);
}

function findNodeChain(
  nodes: readonly FolderTreeNode[],
  predicate: (node: FolderTreeNode) => boolean,
): FolderTreeNode[] | null {
  for (const node of nodes) {
    if (predicate(node)) {
      return [node];
    }
    const childChain = findNodeChain(node.children, predicate);
    if (childChain) {
      return [node, ...childChain];
    }
  }
  return null;
}

function compareTitles(a: string, b: string, locale?: string): number {
  return a.localeCompare(b, locale, { numeric: true, sensitivity: 'base' });
}

export function buildBreadcrumbSegments(
  page: Pick<PageDetail, 'id' | 'folderId' | 'folderName'>,
  folders: readonly TreeFolder[],
  rootLabel: string,
  localizeFolder: (folder: TreeFolder) => string,
  locale?: string,
): BreadcrumbSegment[] {
  const folderTree = buildFolderTree(folders, {
    localizeFolder,
    sortMode: 'name-asc',
    sortLocale: locale,
  });

  const rootPagesMap = new Map<string, TreePageRef>();
  for (const folder of folders) {
    if (folder.systemKind === 'pages') {
      for (const p of folder.pages) {
        if (!rootPagesMap.has(p.id)) rootPagesMap.set(p.id, p);
      }
    }
  }
  const rootNotes = Array.from(rootPagesMap.values()).sort((a, b) =>
    compareTitles(a.title, b.title, locale),
  );
  const rootSubfolders = folderTree.filter((node) => node.folder.systemKind !== 'pages');

  const rootSegment: BreadcrumbSegment = {
    key: '__root__',
    label: rootLabel,
    createFolderId: undefined,
    allowCreate: true,
    subfolders: rootSubfolders,
    notes: rootNotes,
  };

  if (isRootFolderId(page.folderId, folders)) {
    return [rootSegment];
  }

  const normalizedTarget = normalizeFolderPath(page.folderId);
  const nonPagesTree = folderTree.filter((node) => node.folder.systemKind !== 'pages');

  const matchedChain =
    findNodeChain(nonPagesTree, (node) => node.id === page.folderId) ??
    (normalizedTarget
      ? findNodeChain(
          nonPagesTree,
          (node) =>
            normalizeFolderPath(node.id) === normalizedTarget ||
            normalizeFolderPath(node.fullPath) === normalizedTarget,
        )
      : null) ??
    findNodeChain(nonPagesTree, (node) => node.pages.some((p) => p.id === page.id));

  if (matchedChain && matchedChain.length > 0) {
    return [
      rootSegment,
      ...matchedChain.map<BreadcrumbSegment>((node) => ({
        key: node.id,
        label: node.leafName,
        createFolderId: node.id,
        allowCreate: node.folder.systemKind !== 'journals',
        subfolders: node.children,
        notes: node.pages,
      })),
    ];
  }

  const fallbackPath = normalizeFolderPath(page.folderId || page.folderName);
  if (!fallbackPath) {
    return [rootSegment];
  }

  const parts = fallbackPath.split('/').filter(Boolean);
  let acc = '';
  const fallbackSegments = parts.map<BreadcrumbSegment>((part) => {
    acc = acc ? `${acc}/${part}` : part;
    return {
      key: acc,
      label: part,
      createFolderId: acc,
      allowCreate: true,
      subfolders: [],
      notes: [],
    };
  });
  return [rootSegment, ...fallbackSegments];
}

function frameFromSegment(segment: BreadcrumbSegment): PopoverBrowseFrame {
  return {
    key: segment.key,
    label: segment.label,
    createFolderId: segment.createFolderId,
    allowCreate: segment.allowCreate,
    subfolders: segment.subfolders,
    notes: segment.notes,
  };
}

function frameFromFolderNode(node: FolderTreeNode): PopoverBrowseFrame {
  return {
    key: node.id,
    label: node.leafName,
    createFolderId: node.id,
    allowCreate: node.folder.systemKind !== 'journals',
    subfolders: node.children,
    notes: node.pages,
  };
}

export function FolderBreadcrumbs({
  page,
  folders,
  onOpenPage,
  onCreatePageInFolder,
}: FolderBreadcrumbsProps) {
  const { t, language } = useI18n();
  const [openIndex, setOpenIndex] = useState<number | null>(null);
  const [drillStack, setDrillStack] = useState<PopoverBrowseFrame[]>([]);
  const triggerRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const activeAnchorRef = useRef<HTMLButtonElement | null>(null);

  const localizeFolder = useMemo(
    () => (folder: TreeFolder) => {
      if (folder.systemKind === 'journals') return t('folderJournals');
      if (folder.systemKind === 'templates') return t('folderTemplates');
      return folder.name;
    },
    [t],
  );

  const segments = useMemo(
    () => buildBreadcrumbSegments(page, folders, t('breadcrumbVault'), localizeFolder, language),
    [page, folders, t, localizeFolder, language],
  );

  useEffect(() => {
    setOpenIndex(null);
    setDrillStack([]);
  }, [page.id]);

  const activeSegment =
    openIndex !== null && openIndex >= 0 && openIndex < segments.length
      ? segments[openIndex]!
      : null;

  const currentFrame = useMemo<PopoverBrowseFrame | null>(() => {
    if (!activeSegment) return null;
    if (drillStack.length > 0) return drillStack[drillStack.length - 1]!;
    return frameFromSegment(activeSegment);
  }, [activeSegment, drillStack]);

  const closePopover = () => {
    setOpenIndex(null);
    setDrillStack([]);
  };

  const handleSegmentClick = (index: number) => {
    if (openIndex === index) {
      closePopover();
      return;
    }
    activeAnchorRef.current = triggerRefs.current[index] ?? null;
    setDrillStack([]);
    setOpenIndex(index);
  };

  return (
    <nav
      className="page-breadcrumbs"
      aria-label={t('breadcrumbNavAria')}
      data-testid="page-breadcrumbs"
    >
      {segments.map((seg, index) => {
        const isLast = index === segments.length - 1;
        const isOpen = openIndex === index;
        return (
          <span key={seg.key} className="page-breadcrumbs__item">
            {index > 0 ? (
              <span className="page-breadcrumbs__sep" aria-hidden="true">
                /
              </span>
            ) : null}
            <Button
              ref={(el) => {
                triggerRefs.current[index] = el;
              }}
              variant="ghost"
              size="sm"
              className={`page-breadcrumbs__segment${isLast ? ' page-breadcrumbs__segment--current' : ''}`}
              aria-haspopup="dialog"
              aria-expanded={isOpen}
              data-current={isLast ? 'true' : undefined}
              data-testid={`page-breadcrumb-seg-${index}`}
              icon={index === 0 ? <BrulionIcon name="folder" size={12} /> : undefined}
              onClick={() => handleSegmentClick(index)}
            >
              {seg.label}
            </Button>
          </span>
        );
      })}

      <Popover
        open={currentFrame !== null}
        onClose={closePopover}
        anchor={{ element: activeAnchorRef.current }}
        triggerRef={activeAnchorRef}
        placement="bottom-start"
        look="m10a"
        phone="popover"
        aria-label={
          currentFrame ? t('breadcrumbPopoverAria', { folder: currentFrame.label }) : ''
        }
        className="page-breadcrumb-popover"
        testId="page-breadcrumb-popover"
        qaName="page-breadcrumb-popover"
      >
        {currentFrame ? (
          <div className="page-breadcrumb-popover__body">
            {drillStack.length > 0 ? (
              <div className="page-breadcrumb-popover__back">
                <Button
                  variant="ghost"
                  size="sm"
                  className="page-breadcrumb-popover__row"
                  icon={<BrulionIcon name="arrow-left" size={13} />}
                  data-testid="page-breadcrumb-back-btn"
                  onClick={() => setDrillStack((prev) => prev.slice(0, -1))}
                >
                  {t('breadcrumbBackToFolder', {
                    folder:
                      drillStack.length > 1
                        ? drillStack[drillStack.length - 2]!.label
                        : activeSegment!.label,
                  })}
                </Button>
              </div>
            ) : null}

            {currentFrame.subfolders.length > 0 ? (
              <div className="page-breadcrumb-popover__section">
                <div className="page-breadcrumb-popover__heading voice-meta">
                  {t('breadcrumbSubfolders')}
                </div>
                {currentFrame.subfolders.map((sub) => (
                  <Button
                    key={sub.id}
                    variant="ghost"
                    size="sm"
                    className="page-breadcrumb-popover__row"
                    data-testid={`page-breadcrumb-folder-${sub.id}`}
                    icon={<BrulionIcon name="folder" size={13} />}
                    onClick={() => setDrillStack((prev) => [...prev, frameFromFolderNode(sub)])}
                  >
                    <span className="page-breadcrumb-popover__row-label">{sub.leafName}</span>
                    <span className="page-breadcrumb-popover__row-count voice-meta">
                      {sub.totalPageCount}
                    </span>
                  </Button>
                ))}
              </div>
            ) : null}

            {currentFrame.notes.length > 0 ? (
              <div className="page-breadcrumb-popover__section">
                <div className="page-breadcrumb-popover__heading voice-meta">
                  {t('breadcrumbNotes')}
                </div>
                {currentFrame.notes.map((note) => {
                  const isActive = note.id === page.id;
                  return (
                    <Button
                      key={note.id}
                      variant="ghost"
                      size="sm"
                      className={`page-breadcrumb-popover__row${isActive ? ' page-breadcrumb-popover__row--active' : ''}`}
                      data-active={isActive ? 'true' : undefined}
                      data-testid={`page-breadcrumb-note-${note.id}`}
                      icon={
                        <BrulionIcon name={note.encrypted ? 'lock' : 'file-text'} size={13} />
                      }
                      onClick={() => {
                        closePopover();
                        onOpenPage(note.id);
                      }}
                    >
                      <span className="page-breadcrumb-popover__row-label">{note.title}</span>
                    </Button>
                  );
                })}
              </div>
            ) : null}

            {currentFrame.subfolders.length === 0 && currentFrame.notes.length === 0 ? (
              <p
                className="page-breadcrumb-popover__empty voice-meta"
                data-testid="page-breadcrumb-empty"
              >
                {t('breadcrumbEmptyFolder')}
              </p>
            ) : null}

            {currentFrame.allowCreate ? (
              <div className="page-breadcrumb-popover__footer">
                <Button
                  variant="ghost"
                  size="sm"
                  className="page-breadcrumb-popover__row page-breadcrumb-popover__new"
                  data-testid="page-breadcrumb-new-note-btn"
                  icon={<BrulionIcon name="plus" size={13} />}
                  onClick={() => {
                    const targetFolder = currentFrame.createFolderId;
                    closePopover();
                    onCreatePageInFolder(targetFolder);
                  }}
                >
                  {t('breadcrumbNewNoteHere')}
                </Button>
              </div>
            ) : null}
          </div>
        ) : null}
      </Popover>
    </nav>
  );
}
