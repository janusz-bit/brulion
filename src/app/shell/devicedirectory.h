#pragma once
// DeviceDirectory — what fills DeviceThreads (docs/CODE.md "The user's devices and their threads"):
// this device's own conversations, each paired host's app's (ComputerChats, as today), and the
// devices each host relays (`acp serve`'s GET devices — a phone, the browser — with their
// conversations, GET chats?device=), and the hosts the notebook offers that are not paired yet.
//
// While active (the app in front) every host with the feature `devices` is asked GET devices every
// ListIntervalMs; the devices it relays are followed by ComputerChats like computers (relayed(): each
// an address of its own, GET chats?device= in its long poll, its question answered, Stop … through
// the host — the remote mode of the chat view as for a computer's turns); an older host (404:
// v0.35.0) is one device, asked no more for RetryOldMs; a host not reached keeps its devices' last
// state (their connection then by when they were last heard of). A device relayed by two hosts is
// listed once (by its name and kind), the host that heard of it last winning. This device itself
// among a host's devices (it publishes there: a phone; the host names it, `you`) is left out.
//
// snapshots() is a pure function of what was heard (tested without a network); refresh() puts its
// result into the model.
//
// Single-threaded (the GUI thread).

#include "acp/devices.h"
#include "computerchats.h"
#include "devicethreads.h"

#include <QDateTime>
#include <QHash>
#include <QList>
#include <QObject>
#include <QSet>
#include <QString>

#include <functional>
#include <memory>

class QTimer;

namespace brulion::sync {
class HttpTransport;
}

namespace brulion::shell {

class DeviceDirectory : public QObject {
    Q_OBJECT
public:
    explicit DeviceDirectory(QObject *parent = nullptr);
    ~DeviceDirectory() override;

    /// A host this device is paired with (as ComputerChats' computers) — or its own (`own`: the
    /// server this app runs, AgentShare; its devices listed, not itself).
    struct Host {
        QString url;
        QString token;
        QString name;
        bool own = false;
        friend bool operator==(const Host &, const Host &) = default;
    };
    /// A host the notebook offers (hostoffer.h) that this device is not paired with.
    struct Offer {
        QString url;
        QString name;
        friend bool operator==(const Offer &, const Offer &) = default;
    };
    /// What a host said last: its devices (GET devices) and each one's conversations.
    struct Heard {
        bool reached = false; ///< its last answer came (else: not reached, or never)
        bool devices = false; ///< it lists devices (an older host does not)
        bool appRuns = false; ///< its app shares its conversations
        QDateTime heardAt;    ///< when it last answered
        acp::RemoteDevices list;
        QHash<QString, QList<acp::RemoteChat>> chats; ///< by device id
    };

    static constexpr int ListIntervalMs = 60 * 1000;
    static constexpr int RetryOldMs = 10 * 60 * 1000;

    void setTransport(std::function<sync::HttpTransport *()> transport) { m_transport = std::move(transport); }
    void setHosts(const QList<Host> &hosts);
    void setOffers(const QList<Offer> &offers);
    /// The user's own computers in the tailnet (tailscaled's peers: their acp serve's address on the
    /// default port, their names): each one not paired here asked GET info once — one that answers as
    /// Brulion does (a token wanted) listed as not paired, as the notebook's offers are.
    void setTailnetPeers(const QList<Offer> &peers);
    /// This device: its name and kind, its own conversations now (WorkspaceChats', as chatLive lists
    /// them), when its user last used it.
    void setThisDevice(const QString &name, acp::DeviceKind kind);
    void setLocalChats(std::function<QList<acp::RemoteChat>()> chats) { m_localChats = std::move(chats); }
    /// The hosts' apps' conversations (ComputerChats::chats(): they stay its).
    void setHostChats(std::function<QList<ComputerChats::Chat>()> chats) { m_hostChats = std::move(chats); }
    /// Each followed address's partners (ComputerChats::agentsOf).
    void setHostAgents(std::function<QList<acp::RemoteChatPartner>(const QString &url)> agents)
    {
        m_hostAgents = std::move(agents);
    }
    void setClock(std::function<QDateTime()> now) { m_now = std::move(now); }
    void setActive(bool active);
    /// Tests: what each host said, without a network (refresh() after).
    void setHeard(const QString &url, const Heard &heard);
    /// Where each host's last answer is kept (the notebook's device state, devices/known): a host not
    /// reached after the app starts again still lists its devices, by when they were last heard
    /// of, with their last conversations. Unset: in memory only.
    void setStorage(std::function<QByteArray()> load, std::function<void(const QByteArray &)> save);
    /// The notebook changed: what is kept read again (once it is open).
    void reload();
    /// Screenshots (BRULION_TEST_SAMPLE_DEVICES: tst_newlook_goldens): a computer with a thread
    /// working, a phone asking, a browser offline, an offer not paired — at `now`, asked of no host
    /// and kept so (setHosts() and setOffers() then change nothing).
    void showSample(const QDateTime &now);

    DeviceThreads *threads() const { return m_threads; }
    /// The devices the hosts relay, as ComputerChats follows them (each an address of its own:
    /// acp::deviceAddress(), the host's token, its name) — WorkspaceAgents adds them to the hosts'.
    QList<ComputerChats::Computer> relayed() const;
    /// Another device of the user's was used after `mine` and lately (its lastActive within
    /// acp::OnlineMs of now): the one in use notifies, not this one (docs/CODE.md 6.).
    bool anotherInUse(const QDateTime &mine) const;
    /// The running, queued and asking threads of every device (over threads()).
    ActiveThreads *activeThreads() const { return m_activeThreads; }

    /// The devices as DeviceThreads shows them, from what was heard (pure).
    /// `agents`: each address's partners (a host's url, a device it relays: acp::deviceAddress()) as
    /// ComputerChats heard them.
    static QList<DeviceSnapshot> snapshots(const DeviceSnapshot &self, const QList<Host> &hosts,
                                           const QHash<QString, Heard> &heard,
                                           const QList<ComputerChats::Chat> &hostChats, const QList<Offer> &offers,
                                           const QDateTime &now,
                                           const QHash<QString, QList<acp::RemoteChatPartner>> &agents = {});
    /// The address ComputerChats follows a device of the list by (its snapshot's id: "<url>#host", a
    /// relayed one's "<url>#<id>"); "" for this device and an offer.
    static QString addressOf(const QString &deviceId);

Q_SIGNALS:
    /// relayed() changed.
    void relayedChanged();

public Q_SLOTS:
    /// The model again from what was heard (and this device's conversations now).
    void refresh();

private:
    struct Poll;
    void askDevices(const Host &host);
    void loadKnown();
    void saveKnown() const;
    /// What was kept of a host not heard of since the app started (its last answer).
    void adoptKnown();
    sync::HttpTransport *transport() const { return m_transport ? m_transport() : nullptr; }

    std::function<sync::HttpTransport *()> m_transport;
    std::function<QList<acp::RemoteChat>()> m_localChats;
    std::function<QList<ComputerChats::Chat>()> m_hostChats;
    std::function<QList<acp::RemoteChatPartner>(const QString &url)> m_hostAgents;
    std::function<QDateTime()> m_now;
    QList<Host> m_hosts;
    QList<Offer> m_offers;
    QList<Offer> m_tailnetOffers;  // tailnet peers that answered as Brulion
    QSet<QString> m_tailnetAsked; // … asked already (their addresses)
    QHash<QString, Heard> m_heard;        // by host url
    QHash<QString, Heard> m_known;        // … kept from before (devices/known), read once
    bool m_knownLoaded = false;
    std::function<QByteArray()> m_load;
    std::function<void(const QByteArray &)> m_save;
    QHash<QString, QDateTime> m_oldUntil; // hosts without devices: not asked again before
    QList<ComputerChats::Computer> m_relayed;
    QString m_name;
    acp::DeviceKind m_kind = acp::DeviceKind::Computer;
    bool m_active = false;
    bool m_sample = false; // showSample(): no host asked
    QTimer *m_timer = nullptr;
    DeviceThreads *m_threads = nullptr;
    ActiveThreads *m_activeThreads = nullptr;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
};

} // namespace brulion::shell
