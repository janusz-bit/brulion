#include "freedesktop/launch.h"

#include <fcntl.h>
#include <signal.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <cerrno>

namespace brulion::atrament::freedesktop {

bool startDetached(const std::vector<std::string> &argv)
{
    if (argv.empty() || argv.front().empty())
        return false;
    // (Everything the children need made before the fork: after it only what is async-signal-safe.)
    std::vector<char *> args;
    args.reserve(argv.size() + 1);
    for (const std::string &a : argv)
        args.push_back(const_cast<char *>(a.c_str()));
    args.push_back(nullptr);
    // The grandchild's exec closes this pipe (O_CLOEXEC); a failure writes its errno first.
    int report[2];
    if (pipe2(report, O_CLOEXEC) != 0)
        return false;
    const pid_t child = fork();
    if (child < 0) {
        close(report[0]);
        close(report[1]);
        return false;
    }
    if (child == 0) {
        close(report[0]);
        setsid();
        const pid_t grandchild = fork();
        if (grandchild == 0) {
            sigset_t none;
            sigemptyset(&none);
            sigprocmask(SIG_SETMASK, &none, nullptr);
            struct sigaction dfl = {};
            dfl.sa_handler = SIG_DFL;
            sigaction(SIGPIPE, &dfl, nullptr);
            execvp(args[0], args.data());
            const int error = errno;
            (void)!write(report[1], &error, sizeof error);
            _exit(127);
        }
        if (grandchild < 0) {
            const int error = errno;
            (void)!write(report[1], &error, sizeof error);
        }
        _exit(0);
    }
    close(report[1]);
    int status = 0;
    while (waitpid(child, &status, 0) < 0 && errno == EINTR) { }
    // Nothing read once every end is closed: the program runs.
    int error = 0;
    ssize_t n = 0;
    do
        n = read(report[0], &error, sizeof error);
    while (n < 0 && errno == EINTR);
    close(report[0]);
    return n == 0;
}

bool openWithXdgOpen(const std::string &url)
{
    if (url.empty() || url.front() == '-')
        return false;
    return startDetached({"xdg-open", url});
}

} // namespace brulion::atrament::freedesktop
