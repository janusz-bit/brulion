#pragma once
// The freedesktop platforms' loop as the one Qt's dispatcher rides (qtloop/qtdispatcher.h; the
// app's entry on Linux, docs/ATRAMENT.md "M4's gate"): Qt's timers are the EventLoop's timers, its
// socket notifiers the loop's watched fds, and Qt's loop (QCoreApplication::exec) waits in the
// platform's rounds, which read the display.
//
//   const LoopPlatform::Driver driver = platform->driver();
//   QtLoopHost host(driver.loop, driver.round, [] { QCoreApplication::exit(1); });
//   QCoreApplication::setEventDispatcher(new qtloop::QtDispatcher(host));
//   QCoreApplication app(argc, argv);   // (after the host: its end takes the dispatcher)
//   …
//   return app.exec();
#include "freedesktop/eventloop.h"
#include "qtloop/loophost.h"

#include <chrono>
#include <functional>

namespace brulion::atrament::freedesktop {

class QtLoopHost final : public qtloop::LoopHost {
public:
    // `round`: one of the platform's rounds (waits at most its argument for the display, a watched
    // fd, a posted task or a timer, then dispatches; false: the display is lost), `lost`: called
    // when one says so (the app's exit; required).
    QtLoopHost(EventLoop &loop, std::function<bool(std::chrono::milliseconds)> round, std::function<void()> lost);

    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    void watch(int fd, Side side, std::function<void()> ready) override;
    void unwatch(int fd, Side side) override;
    void waitOnce(std::chrono::milliseconds most) override;

private:
    EventLoop &m_loop;
    std::function<bool(std::chrono::milliseconds)> m_round;
    std::function<void()> m_lost;
};

} // namespace brulion::atrament::freedesktop
