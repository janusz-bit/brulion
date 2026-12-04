// LocalAi — the model on the device (`AppController.localAi`; Settings → AI, the
// provider "On this device"; docs/EXTENSIONS.md "AI"): which of the models the app knows are
// downloaded, downloading and removing them (ai::LocalModelFiles: <app data>/models), and
// answering brulion.ai's requests with one (ai::LocalBackend: WorkspaceExtensions' ai::Client hands them
// here).
//
// A request is answered on a worker thread by the model runner (ai::LocalRunner): llama.cpp in a
// plugin loaded the first time a model is asked — an app that never asks loads none of it, and a
// build without the plugin (`available` false) offers no model at all. Requests are answered one
// after another; the model stays in memory between them (the next question of a conversation
// reads only what is new) and is let go after ten minutes without a request — what it read of a
// request's system text and tools is kept on disk (`stateFolder`), so the first request after it
// was opened again does not read them anew. It holds the same on every device: 16 384 tokens at
// once (ContextTokens) — a model of the user's own at most what it was trained to hold.
//
// Models of the user's own (ai/ownmodels.h): a GGUF file picked in the settings (addModelFile) —
// its header read and checked on a thread of its own, its memory needs held against the device's,
// on Android copied into the models folder (copiesFiles: a picked document has no path to keep),
// then loaded once by the runner's probe (its architecture one this llama.cpp knows) — and its
// vision projector (addProjector). Kept in <models>/own-models.json; removed, a file used where
// it is stays where it is, a copy goes.
//
// On Android what it does while the app may be off the screen — an answer, a download, a copy —
// is said by notice(): AppController shows it as the foreground service's notification
// (platform::setAgentWork()), whose Stop calls stopWork().
#pragma once

#include "ai/local.h"
#include "ai/localfiles.h"
#include "ai/localrunner.h"
#include "ai/ownmodels.h"

#include <QElapsedTimer>
#include <QObject>
#include <QPointer>
#include <QStringList>
#include <QThread>
#include <QUrl>
#include <QVariantList>

#include <atomic>
#include <functional>
#include <memory>

namespace brulion::shell {

class LocalAiWorker;
struct LocalAiAdding;

class LocalAi : public QObject, public ai::LocalBackend {
    Q_OBJECT

    /// This build can run a model on the device (it has the model runner's plugin).
    Q_PROPERTY(bool available READ available CONSTANT FINAL)
    /// The models to choose from, for a segmented control: {value: id, text: its label, else its
    /// name}.
    Q_PROPERTY(QVariantList choices READ choices CONSTANT FINAL)
    /// The model chosen (its id; AppSettings' aiLocalModel, "" being the default one) — what the
    /// properties below and download() / cancelDownload() / remove() are about.
    Q_PROPERTY(QString model READ chosen WRITE setChosen NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelName READ modelName NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelMaker READ modelMaker NOTIFY modelChanged FINAL)
    /// Its files' size, as a text ("1.2 GB").
    Q_PROPERTY(QString modelSize READ modelSize NOTIFY modelChanged FINAL)
    /// It sees pictures (brulion.ai's `images`).
    Q_PROPERTY(bool modelSees READ modelSees NOTIFY modelChanged FINAL)
    /// Of a model that does not see: the model that looks at pictures in its place, by name
    /// ("LFM3-VL 2B"; "": the chosen one sees, or no model does) — a request with a picture goes to
    /// that one when it is downloaded too (`pictureModelHere`), loaded for it in the chosen one's
    /// place (send()).
    Q_PROPERTY(QString pictureModel READ pictureModel NOTIFY modelChanged FINAL)
    Q_PROPERTY(bool pictureModelHere READ pictureModelHere NOTIFY modelsChanged FINAL)
    /// It is another model adapted to the app (ai::LocalModel::adapter): `modelBase` by
    /// `modelBaseMaker` ("LFM3 1.7B", "Liquid AI"; "" for a model as its maker gives it), trained
    /// further by `modelMaker`.
    Q_PROPERTY(bool modelAdapted READ modelAdapted NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelBase READ modelBase NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelBaseMaker READ modelBaseMaker NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelLicense READ modelLicense NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelLicenseUrl READ modelLicenseUrl NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelPageUrl READ modelPageUrl NOTIFY modelChanged FINAL)
    /// It is downloaded: its download finished (ai::LocalModelFiles::has: marked so) and its files
    /// are on the device, whole — a file it shares with another model alone is not enough.
    Q_PROPERTY(bool modelHere READ modelHere NOTIFY modelsChanged FINAL)
    /// What is still to download of it, as a text: less than `modelSize` when part of it is on the
    /// device already (a file it shares with another model, a download that stopped), the same
    /// when none of it is (or too little to show), "" when all its files are.
    Q_PROPERTY(QString modelLeft READ modelLeft NOTIFY modelsChanged FINAL)
    /// The other models it shares a file with, by name ("LFM3 1.7B"; "": none): that file is
    /// downloaded once and stays while one of them is on the device.
    Q_PROPERTY(QString modelSharesWith READ modelSharesWith NOTIFY modelChanged FINAL)
    /// It is being downloaded: how far (0–1; `progressText`: "312 MB of 1.2 GB"), whether the
    /// files are being checked. `downloadError`: why its last download failed ("": it did not).
    Q_PROPERTY(bool downloading READ downloadingChosen NOTIFY downloadChanged FINAL)
    Q_PROPERTY(double progress READ progress NOTIFY downloadChanged FINAL)
    Q_PROPERTY(QString progressText READ progressText NOTIFY downloadChanged FINAL)
    Q_PROPERTY(bool checking READ checking NOTIFY downloadChanged FINAL)
    Q_PROPERTY(QString downloadError READ downloadError NOTIFY downloadChanged FINAL)
    /// Another model is being downloaded (one at a time).
    Q_PROPERTY(bool downloadingOther READ downloadingOther NOTIFY downloadChanged FINAL)
    /// A model is answering (or being loaded for an answer).
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged FINAL)
    /// The user's own GGUF files (addModelFile), each {id, name, details, path, sees, here, chosen}:
    /// `details` as modelDetails, `here` its file still there.
    Q_PROPERTY(QVariantList ownModels READ ownModelsList NOTIFY ownModelsChanged FINAL)
    /// The chosen model is a file of the user's own.
    Q_PROPERTY(bool modelOwn READ modelOwn NOTIFY modelChanged FINAL)
    /// What a model of the user's own is: "Qwen3 4B · Q4_K_M · 2.5 GB · context 32 768 · ChatML"
    /// ("": one the app knows).
    Q_PROPERTY(QString modelDetails READ modelDetails NOTIFY modelChanged FINAL)
    /// Where its file is (a model of the user's own) and its vision projector's ("": none).
    Q_PROPERTY(QString modelPath READ modelPath NOTIFY modelChanged FINAL)
    Q_PROPERTY(QString modelProjector READ modelProjector NOTIFY modelChanged FINAL)
    /// What the memory it takes means on this device, for a model of the user's own ("": it fits
    /// easily, or the device does not say): "It takes some 6.1 GB of this device's 8 GB …".
    Q_PROPERTY(QString memoryNote READ memoryNote NOTIFY modelChanged FINAL)
    /// A file is being added (read, checked, copied, loaded once): how far (0–1, -1 while not
    /// known), what happens ("Copying Qwen3-4B.gguf: 1.1 GB of 2.5 GB"), and why the last one
    /// failed ("": it did not).
    Q_PROPERTY(bool adding READ adding NOTIFY addingChanged FINAL)
    Q_PROPERTY(double addProgress READ addProgress NOTIFY addingChanged FINAL)
    Q_PROPERTY(QString addText READ addText NOTIFY addingChanged FINAL)
    Q_PROPERTY(QString addError READ addError NOTIFY addingChanged FINAL)
    /// A file picked is copied into the models folder (Android), else used where it is.
    Q_PROPERTY(bool copiesFiles READ copiesFiles CONSTANT FINAL)

public:
    /// Opens a model's runner (the worker thread calls it); nullptr with `error`.
    using Opener = std::function<std::unique_ptr<ai::LocalRunner>(const ai::LocalRunner::Options &, QString *error)>;

    struct Options {
        QString folder;               ///< where the models' files are kept
        /// Where a model's state after a request's system text and tools is kept between runs (a
        /// cache: "" keeps none).
        QString stateFolder;
        /// The model's threads spin between two steps instead of sleeping at once
        /// (ai::LocalRunner::Options::spinWait: Android, where background work is kept off the
        /// fast cores).
        bool spinWait = false;
        QStringList pluginDirs;       ///< where the model runner's plugin may be ("": by its name)
        QList<ai::LocalModel> models; ///< empty: ai::localModels() (tests: small ones)
        Opener open;                  ///< empty: the plugin (tests: a fake runner)
        int idleMs = 10 * 60 * 1000;  ///< the model leaves memory after this long without a request
        /// The default model before the assistant's own came first (keptChoice()).
        QString formerDefault = QStringLiteral("lfm3-vl-2b");
        /// A model file the user adds is copied into the models folder (Android: a picked
        /// document has no path the app may keep), else used where it is.
        bool copyFiles = false;
        /// The device's memory in bytes (-1: ai::deviceMemory(); 0: not known — nothing refused).
        qint64 memory = -1;
        /// Checks that the runner can load a file (empty: the plugin's probe, ai::probeLocalModel;
        /// tests: a fake). Called on the worker thread.
        std::function<bool(const QString &path, QString *error)> probe;
    };

    /// What the model on the device does that Android's notification says while the app may be
    /// off the screen: its title ("The model on this device is answering…", "Downloading LFM3
    /// 1.7B… 42 %"), its line, how far (0–100; -1: no bar). Empty: nothing.
    struct Notice {
        QString title;
        QString text;
        int progress = -1;
        friend bool operator==(const Notice &, const Notice &) = default;
    };

    explicit LocalAi(const Options &options, QObject *parent = nullptr);
    ~LocalAi() override;

    bool available() const { return m_available; }
    QVariantList choices() const;
    QString chosen() const { return m_chosen; }
    void setChosen(const QString &id);
    QString modelName() const;
    QString modelMaker() const;
    QString modelSize() const;
    bool modelSees() const;
    QString pictureModel() const;
    bool pictureModelHere() const;
    bool modelAdapted() const;
    QString modelBase() const;
    QString modelBaseMaker() const;
    QString modelLicense() const;
    QString modelLicenseUrl() const;
    QString modelPageUrl() const;
    bool modelHere() const { return has(m_chosen); }
    QString modelLeft() const;
    QString modelSharesWith() const;
    bool downloadingChosen() const;
    bool downloadingOther() const;
    double progress() const;
    QString progressText() const;
    bool checking() const { return m_files.checking(); }
    QString downloadError() const;
    bool busy() const { return m_pending > 0; }
    /// A model is being downloaded, copied or answers — what a phone does only while the app is on
    /// screen (or Android's foreground service runs), so its screen stays on meanwhile while the
    /// app is in front (AppController: platform::keepScreenOn()).
    bool working() const { return m_working; }
    Notice notice() const;
    /// The notification's Stop: the requests not answered yet end ("stopped"), a download or a
    /// copy stops (what it has stays for the next try).
    void stopWork();

    QVariantList ownModelsList() const;
    bool modelOwn() const;
    QString modelDetails() const;
    QString modelPath() const;
    QString modelProjector() const;
    QString memoryNote() const;
    bool adding() const { return bool(m_adding); }
    double addProgress() const;
    QString addText() const;
    QString addError() const { return m_addError; }
    bool copiesFiles() const { return m_copyFiles; }

    /// Adds a GGUF file of the user's own (a file: URL, or Android's content: URL): read, checked,
    /// copied where the app copies files, loaded once by the runner — then ownModelAdded(id), or
    /// `addError` says why not. One at a time.
    Q_INVOKABLE void addModelFile(const QUrl &file);
    /// Gives the chosen model of the user's own a vision projector (mmproj-….gguf), or takes it.
    Q_INVOKABLE void addProjector(const QUrl &file);
    Q_INVOKABLE void removeProjector();
    /// Names the chosen model of the user's own ("": its file's name again).
    Q_INVOKABLE void renameModel(const QString &name);
    /// Stops adding a file (a copy's part is removed).
    Q_INVOKABLE void cancelAdding();
    /// Removes the model `id` (remove() of the chosen one; a model of the user's own is forgotten).
    Q_INVOKABLE void removeModel(const QString &id) { remove(id); }

    /// Downloads the chosen model (what is missing of it), stops its download, deletes its files
    /// (a request it is answering ends: "stopped").
    Q_INVOKABLE void download() { download(m_chosen); }
    Q_INVOKABLE void cancelDownload();
    Q_INVOKABLE void remove() { remove(m_chosen); }

    /// The model `id` is downloaded ("": the default model) — a model of the user's own: its file
    /// is there.
    bool has(const QString &id) const;
    /// What a device that never chose a model keeps: the former default (Options::formerDefault)
    /// when its files are here and today's default's are not — so that an update does not swap the
    /// model it uses for one still to download (AppController stores it as chosen); "" otherwise.
    QString keptChoice() const;
    /// Downloads the model `id`; one download at a time.
    void download(const QString &id);
    void remove(const QString &id);
    /// The id of the model being downloaded ("": none).
    QString downloadingId() const { return m_files.downloading(); }
    /// Where the models' files are.
    QString folder() const { return m_files.folder(); }

    /// Answers `request` with the model `settings.model` names ("": the default). `done` is called
    /// once, from the event loop: the answer, or why there is none (not downloaded, no plugin,
    /// "stopped" …); `partial` gets the answer while it is written (from the event loop, the
    /// latest only when they come faster than it is read); `stopped` set stops it. A request with
    /// a picture for a model that does not see goes, whole, to the first model that does and is
    /// downloaded (seer()): it takes the other's place in memory for it — one model is in memory
    /// at a time — and the next request without a picture opens the chosen one again. None
    /// downloaded: refused, with the name of the one to download.
    void send(const ai::Settings &settings, const ai::Request &request, std::function<void(const ai::Reply &)> done,
              ai::PartialCallback partial = {}, std::shared_ptr<std::atomic<bool>> stopped = {}) override;
    /// The model `id` answers with — the app's or the user's own (brulion.aiModel()).
    std::optional<ai::LocalModel> model(const QString &id) const override;
    /// The tokens `model` holds at once on this device: ContextTokens, a model of the user's own
    /// never more than it was trained to hold (at least 2 048).
    int contextTokens(const ai::LocalModel &model) const override;

    /// The tokens a model holds at once, the request and the answer together, on every device (a
    /// token takes some 12 KB of memory: 200 MB), and the most a picture may take of them.
    static constexpr int ContextTokens = 16384;
    static int imageTokensFor(int contextTokens);

Q_SIGNALS:
    /// Another model is chosen.
    void modelChanged();
    /// Which models are on the device changed.
    void modelsChanged();
    void downloadChanged();
    void busyChanged();
    void workingChanged();
    /// A download ended: `ok`, or `error` ("" when it was cancelled).
    void downloadFinished(const QString &id, bool ok, const QString &error);
    void ownModelsChanged();
    void addingChanged();
    /// A file of the user's own was added (AppController chooses it), or one was removed.
    void ownModelAdded(const QString &id);
    void ownModelRemoved(const QString &id);
    /// notice() changed.
    void noticeChanged();

private:
    const ai::LocalModel *find(const QString &id) const;
    const ai::OwnModel *own(const QString &id) const;
    void loadOwn();
    void saveOwn();
    void ownChanged();
    QString ownFolder() const;
    void startAdding(const QString &source, bool projector);
    void added(const std::shared_ptr<LocalAiAdding> &job);
    void probed(const std::shared_ptr<LocalAiAdding> &job, bool ok, const QString &error);
    void endAdding(const QString &error);
    /// The first model that sees pictures (`here`: of those downloaded); nullptr: none.
    const ai::LocalModel *seer(bool here) const;
    void finished(std::function<void(const ai::Reply &)> done, const ai::Reply &reply);
    /// Stops every request not answered yet.
    void stopAll();
    void updateWorking();

    QList<ai::LocalModel> m_models;
    QList<ai::OwnModel> m_own;         ///< the user's own files
    QList<ai::LocalModel> m_ownModels; ///< …as the runner takes them (ai::localModelOf)
    bool m_copyFiles = false;
    qint64 m_memory = 0;
    std::function<bool(const QString &, QString *)> m_probe;
    std::shared_ptr<LocalAiAdding> m_adding; ///< the file being added
    QPointer<QThread> m_addThread;
    QString m_addError;
    ai::LocalModelFiles m_files;
    QString m_stateFolder;
    bool m_spinWait = false;
    bool m_available = false;
    int m_contextTokens = 0;
    QString m_chosen;
    QString m_formerDefault; ///< Options::formerDefault
    QString m_downloadError;
    QString m_downloadErrorId;     ///< the model whose download failed
    QElapsedTimer m_downloadClock; ///< since the download was asked for (the log tells how it went)
    qint64 m_downloadBytes = 0;    ///< what it had to fetch
    int m_pending = 0;
    bool m_working = false;
    /// The requests not answered yet (set: they stop — the app ends, their model is removed).
    QList<std::weak_ptr<std::atomic<bool>>> m_stops;
    QThread m_thread;
    LocalAiWorker *m_worker = nullptr; ///< lives in m_thread
};

} // namespace brulion::shell
