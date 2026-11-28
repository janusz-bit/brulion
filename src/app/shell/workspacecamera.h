// WorkspaceCamera — the editor's photos from the camera (docs/UI.md "Photo and scan"; QML
// `Workspace.camera`): "/Photo" puts a photo into a note, "/Scan" takes the pages of a scan
// (scan/scansession.h). Through the device's camera app (platform/capture.h's PhotoCamera: Android),
// the same camera the AI chat asks for its drafts' photos — purposes "page:<note>" and
// "scan:<scan>:<note>" tell them apart (platform::isEditorPhoto; PhotoCamera::takePhotosWhere).
//
// A photo outlives the app's process: Android may end it while the camera app is in front, and the
// camera's answer then starts the app anew. So what a photo is for travels with it, and where it
// goes depends on who waits for it:
//
//   a note's photo   asked in this process: photoTaken(note, file) — the editor that asked puts it
//                    at its caret (PageController::insertRecording: stored, the cache's file gone);
//                    nobody took it then (the editor is gone), or it came to a new process: stored
//                    in the notebook and embedded at the end of its note (storeAtEnd(); today's
//                    journal when the note is gone) — stored(note, path)
//   a scan's page    moved into the scan's folder (ScanSession: it keeps its pages there);
//                    asked in this process: scanPhotoTaken(scan, file) — the scan view crops it;
//                    else scanWaiting(scan, note): the shell opens the scan again, its pages kept
//                    (ScanSession::resume) — also later, from waitingScan(note); a scan discarded
//                    meanwhile: the photo goes
//
// No camera here (the desktop, the browser): available() false; the editor picks a picture file.
#pragma once

#include <QObject>
#include <QSet>
#include <QString>

namespace brulion::platform {
struct CapturedPhoto;
}

namespace brulion::shell {

class Workspace;

class WorkspaceCamera : public QObject {
    Q_OBJECT

public:
    explicit WorkspaceCamera(Workspace *workspace, QObject *parent = nullptr);

    /// A photo can be taken (platform::photoCamera(): Android's camera app, a test's).
    Q_INVOKABLE bool available() const;
    /// Asks the camera for a photo for the note `page`. False: no camera, no notebook, or the camera
    /// could not be asked.
    Q_INVOKABLE bool takePhoto(const QString &page);
    /// Asks the camera for the next page of the scan `scan` (ScanSession::id()) for the note `page`.
    Q_INVOKABLE bool takeScanPage(const QString &scan, const QString &page);
    /// A scan of the note `page` whose photo waits to be cropped (ScanSession::waitingFor(): the
    /// newest), "" none.
    Q_INVOKABLE QString waitingScan(const QString &page) const;
    /// The file `file` stored in the notebook (its attachments) and embedded as a block of its own
    /// at the end of the note `page` — of today's journal when that note is gone or no note; the
    /// file removed then. The attachment's path, "" (captureFailed()) when it could not be stored.
    Q_INVOKABLE QString storeAtEnd(const QString &page, const QString &file);

Q_SIGNALS:
    /// The photo asked for the note `page` in this process: `file` (the app's cache) is the asker's
    /// to store (it goes: PageController::insertRecording()); one nobody stores goes to storeAtEnd().
    void photoTaken(const QString &page, const QString &file);
    /// The photo asked for the scan `scan` in this process, now in that scan's folder (`file`).
    void scanPhotoTaken(const QString &scan, const QString &file);
    /// A photo of the scan `scan` (for the note `page`) came to a process that did not ask for it:
    /// the scan waits to be opened again (ScanSession::resume()).
    void scanWaiting(const QString &scan, const QString &page);
    /// storeAtEnd() put `path` at the end of the note `page` (a journal's when it went there).
    void stored(const QString &page, const QString &path);
    /// No photo for the note `page` (a page's or a scan's): `why` for the user, "" when none was
    /// taken (the user went back).
    void captureFailed(const QString &page, const QString &why);

private:
    /// Connects the camera of now and takes the editor's photos waiting for this notebook: when the
    /// notebook is ready, and when a photo is taken.
    void connectCamera();
    void takeCapturedPhotos();
    void placePhoto(const platform::CapturedPhoto &photo);
    void placeScanPage(const QString &rest, const QString &file);
    void cameraFailed(const QString &purpose, const QString &why);
    bool ask(const QString &purpose);

    Workspace *m_workspace;
    /// Purposes asked for in this process and not answered yet.
    QSet<QString> m_asked;
};

} // namespace brulion::shell
