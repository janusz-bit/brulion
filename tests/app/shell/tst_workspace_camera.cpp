// The editor's photos from the camera on a real Workspace (shell/workspacecamera.h, docs/UI.md
// "Photo and scan"), the phone's camera app played: a note's photo handed to the editor that asked
// (it stores it at its caret with PageController::insertRecording — the cache's file gone), one
// nobody stored going to the end of its note, one that came to a new process too (the note gone:
// today's journal), the chat's photos and the editor's from one camera each where it belongs, a
// scan's page moved into the scan's folder (handed to the scan view that asked, else the scan left
// waiting for its note — the next process told), a scan thrown away meanwhile, failures said for
// their note, the chat's not.
#include "pagecontroller.h"
#include "workspace.h"

#include "capture.h"
#include "scansession.h"

#include <QDir>
#include <QFile>
#include <QImage>
#include <QSaveFile>
#include <QScopeGuard>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using brulion::editor::PageController;
using brulion::scan::ScanSession;
using brulion::shell::Workspace;
using brulion::shell::WorkspaceCamera;
namespace platform = brulion::platform;

namespace {

/// The phone's camera app, played: it keeps what take() was asked with each photo, as
/// MediaCapture.kt does, so a photo outlives the Workspace (a process of the app) that asked.
class Camera : public platform::PhotoCamera {
public:
    QList<std::pair<QString, QString>> asked; ///< (notebook, purpose) of each take() not answered
    QList<platform::CapturedPhoto> waiting;
    bool take(const QString &notebook, const QString &purpose) override
    {
        asked.append({notebook, purpose});
        return true;
    }
    QList<platform::CapturedPhoto> takePhotos(const QString &notebook) override
    {
        QList<platform::CapturedPhoto> out;
        QList<platform::CapturedPhoto> kept;
        for (const platform::CapturedPhoto &photo : std::as_const(waiting))
            (photo.notebook.isEmpty() || photo.notebook == notebook ? out : kept).append(photo);
        waiting = kept;
        return out;
    }
    /// The camera app answers the oldest take(): the photo `file` ("" the user took none).
    void answer(const QString &file)
    {
        const auto [notebook, purpose] = asked.takeFirst();
        if (file.isEmpty()) {
            Q_EMIT failed(purpose, QString());
            return;
        }
        waiting.append({file, notebook, purpose});
        Q_EMIT photosWaiting();
    }
};

bool writeRaw(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QSaveFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size() && f.commit();
}

QString readText(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? QString::fromUtf8(f.readAll()) : QString();
}

} // namespace

class TestWorkspaceCamera : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    int m_n = 0;
    int m_photos = 0;

    /// A JPEG as the camera app writes one into the app's cache.
    QString cameraPhoto()
    {
        const QString file = m_tmp.filePath(u"cache/camera/photo-%1.jpg"_s.arg(++m_photos));
        QDir().mkpath(QFileInfo(file).absolutePath());
        QImage image(40, 30, QImage::Format_RGB32);
        image.fill(QColor(200, 120, 40));
        return image.save(file, "JPEG") ? file : QString();
    }

    std::unique_ptr<Workspace> openFolder(const QString &root)
    {
        auto ws = std::make_unique<Workspace>();
        ws->setClock([] { return QDateTime(QDate(2026, 11, 28), QTime(10, 15)); });
        ws->setUiLanguage(u"pl"_s);
        QString error;
        if (!ws->open(root, root + u"-state"_s, &error))
            qWarning() << error;
        ws->finishIndexing();
        QCoreApplication::processEvents();
        return ws;
    }

    std::unique_ptr<Workspace> open(const QHash<QString, QString> &files)
    {
        const QString root = m_tmp.filePath(u"vault-%1"_s.arg(++m_n));
        for (auto it = files.cbegin(); it != files.cend(); ++it)
            writeRaw(root + u'/' + it.key(), it.value().toUtf8());
        return openFolder(root);
    }

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_tmp.isValid());
        ScanSession::setFolderRoot(m_tmp.filePath(u"cache/scan"_s));
    }
    void cleanup() { platform::setPhotoCamera(nullptr); }

    void noCameraHere()
    {
        auto ws = open({{u"Dom.md"_s, u"- żółw\n"_s}});
        QVERIFY(!ws->camera()->available());
        QVERIFY(!ws->camera()->takePhoto(u"Dom.md"_s));
        QVERIFY(!ws->camera()->takeScanPage(u"1"_s, u"Dom.md"_s));
    }

    // A note's photo: the editor that asked stores it at its caret; nobody: the end of its note.
    void aPhotoForANote()
    {
        auto ws = open({{u"Dom.md"_s, u"- pierwszy\n- drugi blok ąę\n"_s}});
        const QString notebook = ws->vault()->id();
        auto *camera = new Camera;
        platform::setPhotoCamera(camera);
        WorkspaceCamera *cam = ws->camera();
        QVERIFY(cam->available());
        PageController page;
        page.setSaveDelay(0);
        page.setHost(ws.get());
        page.setPath(u"Dom.md"_s);
        // The editor's part (EditorDialogs.placePhoto): at the caret after "pierwszy".
        QMetaObject::Connection editor =
                connect(cam, &WorkspaceCamera::photoTaken, &page, [&page](const QString &note, const QString &file) {
                    if (note == u"Dom.md")
                        page.insertRecording(0, 8, 8, file);
                });
        QSignalSpy taken(cam, &WorkspaceCamera::photoTaken);
        QSignalSpy stored(cam, &WorkspaceCamera::stored);
        QVERIFY(cam->takePhoto(u"Dom.md"_s));
        QCOMPARE(camera->asked, (QList<std::pair<QString, QString>>{{notebook, u"page:Dom.md"_s}}));
        const QString first = cameraPhoto();
        camera->answer(first);
        QCOMPARE(taken.size(), 1);
        QCOMPARE(taken.first().at(0).toString(), u"Dom.md"_s);
        QVERIFY(!QFile::exists(first));
        QCOMPARE(stored.size(), 0);
        QTRY_VERIFY(readText(ws->vault()->rootPath() + u"/Dom.md"_s).contains(u"pierwszy ![[photo-1.jpg]]"_s)
                    || readText(ws->vault()->rootPath() + u"/Dom.md"_s).contains(u"![[photo-1.jpg]]"_s));
        QVERIFY(ws->exists(ws->resolveLink(u"photo-1.jpg"_s, u"Dom.md"_s)));

        // Asked, but the editor is gone: at the end of its note, by itself.
        disconnect(editor);
        QVERIFY(cam->takePhoto(u"Dom.md"_s));
        const QString second = cameraPhoto();
        camera->answer(second);
        QCOMPARE(taken.size(), 2);
        QCOMPARE(stored.size(), 1);
        QCOMPARE(stored.first().at(0).toString(), u"Dom.md"_s);
        QVERIFY(!QFile::exists(second));
        QTRY_VERIFY(readText(ws->vault()->rootPath() + u"/Dom.md"_s).endsWith(u"- ![[photo-2.jpg]]\n"_s));
        QVERIFY(readText(ws->vault()->rootPath() + u"/Dom.md"_s).contains(u"- drugi blok ąę\n"_s));

        // None taken: said with no reason; the camera could not be used: said why.
        QSignalSpy failed(cam, &WorkspaceCamera::captureFailed);
        QVERIFY(cam->takePhoto(u"Dom.md"_s));
        camera->answer(QString());
        QCOMPARE(failed.size(), 1);
        QCOMPARE(failed.first().at(0).toString(), u"Dom.md"_s);
        QCOMPARE(failed.first().at(1).toString(), QString());
        Q_EMIT camera->failed(u"page:Dom.md"_s, u"no camera app"_s);
        QCOMPARE(failed.size(), 2);
        QCOMPARE(failed.last().at(1).toString(), u"no camera app"_s);
        // The chat's failures are not the editor's.
        Q_EMIT camera->failed(u"AI/Rozmowa.md"_s, u"no camera app"_s);
        QCOMPARE(failed.size(), 2);
        // A photo whose file went meanwhile: said.
        QVERIFY(cam->takePhoto(u"Dom.md"_s));
        camera->answer(m_tmp.filePath(u"cache/camera/gone.jpg"_s));
        QCOMPARE(failed.size(), 3);
        QVERIFY(!failed.last().at(1).toString().isEmpty());
    }

    // The process ends while the camera app is in front: the next one puts the photo at the end of
    // its note once that notebook is open; a note gone meanwhile: today's journal.
    void aPhotoForANewProcess()
    {
        auto ws = open({{u"Dom.md"_s, u"- tekst\n"_s}, {u"Zniknie.md"_s, u"- wkrótce\n"_s}});
        const QString root = ws->vault()->rootPath();
        auto *camera = new Camera;
        platform::setPhotoCamera(camera);
        QVERIFY(ws->camera()->takePhoto(u"Dom.md"_s));
        QVERIFY(ws->camera()->takePhoto(u"Zniknie.md"_s));
        ws.reset();
        const QString one = cameraPhoto();
        const QString two = cameraPhoto();
        camera->answer(one);
        camera->answer(two);
        QFile::remove(root + u"/Zniknie.md"_s);
        // Another notebook first: they wait for theirs.
        auto other = open({{u"Inny.md"_s, u"- x\n"_s}});
        QCOMPARE(camera->waiting.size(), 2);
        other.reset();
        ws = openFolder(root);
        QTRY_VERIFY(camera->waiting.isEmpty());
        QVERIFY(readText(root + u"/Dom.md"_s).endsWith(u"- ![[photo-%1.jpg]]\n"_s.arg(m_photos - 1)));
        const QString journal = ws->journalPath(u"2026-11-28"_s);
        QVERIFY2(readText(root + u'/' + journal).contains(u"![[photo-%1.jpg]]"_s.arg(m_photos)),
                 qPrintable(readText(root + u'/' + journal)));
        QVERIFY(!QFile::exists(one));
        QVERIFY(!QFile::exists(two));
    }

    // One camera for the chat's drafts and the editor's notes: each photo where it was asked for.
    void chatAndEditorShareTheCamera()
    {
        auto ws = open({{u"Dom.md"_s, u"- tekst\n"_s}});
        auto *camera = new Camera;
        platform::setPhotoCamera(camera);
        const QString draft = u"AI/2026-11-28 Roślina.md"_s;
        QVERIFY(ws->chats()->takePhoto(draft));
        QVERIFY(ws->camera()->takePhoto(u"Dom.md"_s));
        QSignalSpy chatTaken(ws->chats(), &brulion::shell::WorkspaceChats::photoTaken);
        QSignalSpy editorStored(ws->camera(), &WorkspaceCamera::stored);
        camera->answer(cameraPhoto());
        camera->answer(cameraPhoto());
        QCOMPARE(chatTaken.size(), 1);
        QCOMPARE(chatTaken.first().at(0).toString(), draft);
        QCOMPARE(ws->chats()->draftPictures(draft).size(), 1);
        QCOMPARE(editorStored.size(), 1);
        QCOMPARE(editorStored.first().at(0).toString(), u"Dom.md"_s);
        QVERIFY(camera->waiting.isEmpty());
    }

    // A scan's page: into the scan's folder — to the scan view that asked, else the scan waits.
    void aScansPage()
    {
        auto ws = open({{u"Faktury.md"_s, u"- styczeń\n"_s}});
        auto *camera = new Camera;
        platform::setPhotoCamera(camera);
        WorkspaceCamera *cam = ws->camera();
        ScanSession scan;
        QVERIFY(scan.start(u"Faktury.md"_s));
        QVERIFY(!cam->takeScanPage(u"zły:id"_s, u"Faktury.md"_s));
        QVERIFY(!cam->takeScanPage(QString(), u"Faktury.md"_s));
        QVERIFY(!cam->takeScanPage(u"../x"_s, u"Faktury.md"_s));
        QSignalSpy taken(cam, &WorkspaceCamera::scanPhotoTaken);
        QSignalSpy waiting(cam, &WorkspaceCamera::scanWaiting);
        QVERIFY(cam->takeScanPage(scan.id(), u"Faktury.md"_s));
        QCOMPARE(camera->asked.first().second, u"scan:%1:Faktury.md"_s.arg(scan.id()));
        const QString first = cameraPhoto();
        camera->answer(first);
        QCOMPARE(taken.size(), 1);
        QCOMPARE(taken.first().at(0).toString(), scan.id());
        const QString kept = taken.first().at(1).toString();
        QCOMPARE(kept, ScanSession::folderOf(scan.id()) + u"/photo.jpg"_s);
        QVERIFY(QFile::exists(kept));
        QVERIFY(!QFile::exists(first));
        QCOMPARE(waiting.size(), 0);
        QVERIFY(scan.openPhoto(kept));
        QCOMPARE(cam->waitingScan(u"Faktury.md"_s), scan.id());

        // Asked in a process that ended: the next one is told the scan waits; a new photo
        // replaces the one waiting.
        QVERIFY(cam->takeScanPage(scan.id(), u"Faktury.md"_s));
        const QString root = ws->vault()->rootPath();
        ws.reset();
        camera->answer(cameraPhoto());
        ws = openFolder(root);
        cam = ws->camera();
        QSignalSpy waitingAgain(cam, &WorkspaceCamera::scanWaiting);
        QSignalSpy takenAgain(cam, &WorkspaceCamera::scanPhotoTaken);
        QTRY_VERIFY(camera->waiting.isEmpty()); // (handed out once the notebook was ready)
        QCOMPARE(takenAgain.size(), 0);
        QCOMPARE(cam->waitingScan(u"Faktury.md"_s), scan.id());
        QCOMPARE(QDir(ScanSession::folderOf(scan.id())).entryList({u"photo.*"_s}, QDir::Files),
                 QStringList{u"photo.jpg"_s});
        // Told while it runs, too.
        camera->waiting.append({cameraPhoto(), ws->vault()->id(), u"scan:%1:Faktury.md"_s.arg(scan.id())});
        Q_EMIT camera->photosWaiting();
        QCOMPARE(waitingAgain.size(), 1);
        QCOMPARE(waitingAgain.first().at(0).toString(), scan.id());
        QCOMPARE(waitingAgain.first().at(1).toString(), u"Faktury.md"_s);

        // The scan thrown away meanwhile: its photo goes, nobody told.
        QVERIFY(cam->takeScanPage(scan.id(), u"Faktury.md"_s));
        scan.discard();
        const QString late = cameraPhoto();
        camera->answer(late);
        QVERIFY(!QFile::exists(late));
        QCOMPARE(waitingAgain.size(), 1);
        QCOMPARE(takenAgain.size(), 0);
        QVERIFY(cam->waitingScan(u"Faktury.md"_s).isEmpty());
    }

    // The shell's part for a resumed scan: its PDF at the end of its note.
    void storedAtTheEnd()
    {
        auto ws = open({{u"Faktury.md"_s, u"- styczeń\n"_s}});
        const QString pdf = m_tmp.filePath(u"cache/Skan 2026-11-28 10.15.pdf"_s);
        QVERIFY(writeRaw(pdf, "%PDF-1.4\n%%EOF\n"));
        QSignalSpy stored(ws->camera(), &WorkspaceCamera::stored);
        const QString path = ws->camera()->storeAtEnd(u"Faktury.md"_s, pdf);
        QVERIFY(ws->exists(path));
        QVERIFY(!QFile::exists(pdf));
        QCOMPARE(stored.size(), 1);
        QVERIFY(readText(ws->vault()->rootPath() + u"/Faktury.md"_s).endsWith(u"- ![[Skan 2026-11-28 10.15.pdf]]\n"_s));
        // A file that cannot be read: nothing stored, said.
        QSignalSpy failed(ws->camera(), &WorkspaceCamera::captureFailed);
        QVERIFY(ws->camera()->storeAtEnd(u"Faktury.md"_s, m_tmp.filePath(u"brak.pdf"_s)).isEmpty());
        QCOMPARE(failed.size(), 1);
        // No note: today's journal.
        QVERIFY(writeRaw(pdf, "%PDF-1.4\n%%EOF\n"));
        QVERIFY(!ws->camera()->storeAtEnd(QString(), pdf).isEmpty());
        QCOMPARE(stored.last().at(0).toString(), ws->journalPath(u"2026-11-28"_s));
    }
};

QTEST_MAIN(TestWorkspaceCamera)
#include "tst_workspace_camera.moc"
