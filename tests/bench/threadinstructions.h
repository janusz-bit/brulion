#pragma once

// The calling thread's user-space instructions (Linux perf events): work independent of the CPU's
// clock and of other processes' load (perf_event_paranoid 2 allows counting one's own threads).
// Elsewhere, or without the permission, now() is 0.

#if defined(__linux__)
#include <linux/perf_event.h>
#include <sys/syscall.h>
#include <unistd.h>
#endif

namespace brulion::bench {

class ThreadInstructions {
public:
    ThreadInstructions()
    {
#if defined(__linux__)
        perf_event_attr a{};
        a.type = PERF_TYPE_HARDWARE;
        a.size = sizeof a;
        a.config = PERF_COUNT_HW_INSTRUCTIONS;
        a.exclude_kernel = 1;
        a.exclude_hv = 1;
        m_fd = int(syscall(SYS_perf_event_open, &a, 0, -1, -1, 0));
#endif
    }
    ~ThreadInstructions()
    {
#if defined(__linux__)
        if (m_fd >= 0)
            close(m_fd);
#endif
    }
    ThreadInstructions(const ThreadInstructions &) = delete;
    ThreadInstructions &operator=(const ThreadInstructions &) = delete;

    bool isValid() const { return m_fd >= 0; }
    double now() const
    {
#if defined(__linux__)
        long long v = 0;
        return m_fd >= 0 && read(m_fd, &v, sizeof v) == sizeof v ? double(v) : 0;
#else
        return 0;
#endif
    }

private:
    int m_fd = -1;
};

} // namespace brulion::bench
