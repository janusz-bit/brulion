#include "workspacecamera.h"

#include "capture.h"
#include "scansession.h"
#include "workspace.h"

#include "notebook/journals.h"
#include "util/paths.h"
#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QUrl>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// The note a purpose of the editor's names ("" for another purpose).
QString noteOf(const QString &purpose)
{
    if (purpose.startsWith(platform::PagePhotoPrefix))
        return purpose.mid(platform::PagePhotoPrefix.size());
    if (purpose.startsWith(platform::ScanPhotoPrefix)) {
        const QString rest = purpose.mid(platform::ScanPhotoPrefix.size());
        return rest.mid(rest.indexOf(u':') + 1);
    }
    return {};
}

bool forEditor(QStringView purpose)
{
    return platform::isEditorPhoto(purpose);
}

} // namespace

WorkspaceCamera::WorkspaceCamera(Workspace *workspace, QObject *parent) : QObject(parent), m_workspace(workspace)
{
    // Photos the camera took for this notebook, also while the app's process was gone (Android).
    connect(m_workspace, &Workspace::readyChanged, this, &WorkspaceCamera::connectCamera);
}

bool WorkspaceCamera::available() const
{
    return platform::photoCamera() != nullptr;
}

bool WorkspaceCamera::ask(const QString &purpose)
{
    connectCamera();
    const bool asked = m_workspace->ready() && platform::askCamera(m_workspace->vault()->id(), purpose);
    if (asked)
        m_asked.insert(purpose);
    return asked;
}

bool WorkspaceCamera::takePhoto(const QString &page)
{
    return ask(platform::PagePhotoPrefix + page);
}

bool WorkspaceCamera::takeScanPage(const QString &scan, const QString &page)
{
    if (scan.isEmpty() || scan.contains(u':') || scan::ScanSession::folderOf(scan).isEmpty())
        return false;
    return ask(platform::ScanPhotoPrefix + scan + u':' + page);
}

QString WorkspaceCamera::waitingScan(const QString &page) const
{
    return scan::ScanSession::waitingFor(page).value(0);
}

void WorkspaceCamera::connectCamera()
{
    platform::followCamera(this, &WorkspaceCamera::takeCapturedPhotos, &WorkspaceCamera::cameraFailed);
    takeCapturedPhotos();
}

void WorkspaceCamera::takeCapturedPhotos()
{
    if (!m_workspace->ready())
        return; // (they wait with the camera for this notebook)
    for (const platform::CapturedPhoto &photo : platform::takeCameraPhotos(m_workspace->vault()->id(), forEditor))
        placePhoto(photo);
}

void WorkspaceCamera::placePhoto(const platform::CapturedPhoto &photo)
{
    if (!QFileInfo(photo.file).isFile()) {
        m_asked.remove(photo.purpose);
        Q_EMIT captureFailed(noteOf(photo.purpose), tr("The photo could not be stored in the notebook."));
        return;
    }
    if (photo.purpose.startsWith(platform::ScanPhotoPrefix)) {
        placeScanPage(photo);
        return;
    }
    const QString page = noteOf(photo.purpose);
    if (m_asked.remove(photo.purpose))
        Q_EMIT photoTaken(page, photo.file);
    // Nobody stored it (the editor that asked is gone, or a new process): at the end of its note.
    if (QFileInfo(photo.file).isFile())
        storeAtEnd(page, photo.file);
}

void WorkspaceCamera::placeScanPage(const platform::CapturedPhoto &photo)
{
    const bool asked = m_asked.remove(photo.purpose);
    const QString rest = photo.purpose.mid(platform::ScanPhotoPrefix.size());
    const QString scan = rest.section(u':', 0, 0);
    const QString folder = scan::ScanSession::folderOf(scan);
    if (folder.isEmpty() || !QFileInfo(folder).isDir()) {
        QFile::remove(photo.file); // (the scan was thrown away meanwhile)
        return;
    }
    // Into the scan's folder: the photo waits there to be cropped, over the process's end too.
    const QStringList old = QDir(folder).entryList({u"photo.*"_s}, QDir::Files);
    for (const QString &name : old)
        QFile::remove(folder + u'/' + name);
    const QString kept = folder + u"/photo.jpg"_s;
    if (!QFile::rename(photo.file, kept) && !(QFile::copy(photo.file, kept) && QFile::remove(photo.file))) {
        Q_EMIT captureFailed(noteOf(photo.purpose), tr("The photo could not be stored in the notebook."));
        return;
    }
    if (asked)
        Q_EMIT scanPhotoTaken(scan, kept);
    else
        Q_EMIT scanWaiting(scan, noteOf(photo.purpose));
}

void WorkspaceCamera::cameraFailed(const QString &purpose, const QString &why)
{
    if (!platform::isEditorPhoto(purpose))
        return; // (the chat's)
    m_asked.remove(purpose);
    Q_EMIT captureFailed(noteOf(purpose), why);
}

QString WorkspaceCamera::storeAtEnd(const QString &page, const QString &file)
{
    const QString path = m_workspace->isOpen() ? m_workspace->importAttachment(QUrl::fromLocalFile(file)) : QString();
    if (path.isEmpty()) {
        Q_EMIT captureFailed(page, tr("The photo could not be stored in the notebook."));
        return {};
    }
    QFile::remove(file); // (the notebook's copy is the photo now)
    const auto embedFrom = [this, &path](const QString &note) {
        const QString target = m_workspace->linkTarget(path, note);
        return u"![["_s + (target.isEmpty() ? paths::basename(path) : target) + u"]]"_s;
    };
    if (!page.isEmpty() && paths::isMarkdown(page) && m_workspace->exists(page)) {
        bool ok = false;
        const QString content = m_workspace->vault()->readText(page, &ok);
        const QString block = notebook::blockFromText(embedFrom(page));
        if (ok
            && m_workspace->writeIfUnchanged(page, notebook::appendBlock(content, block), content)
                       == Workspace::WriteResult::Written) {
            Q_EMIT stored(page, path);
            return path;
        }
    }
    const QString journal = m_workspace->journalPath(m_workspace->now().date().toString(Qt::ISODate));
    const QString written = m_workspace->captureToJournal(embedFrom(journal));
    Q_EMIT stored(written, path);
    return path;
}

} // namespace brulion::shell
#include "moc_workspacecamera.cpp"
