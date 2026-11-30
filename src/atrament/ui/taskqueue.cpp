#include "ui/taskqueue.h"

#include <algorithm>
#include <vector>

namespace brulion::atrament {

bool TaskQueue::post(std::function<void()> task)
{
    const std::lock_guard lock(m_mutex);
    m_posted.push_back(std::move(task));
    return m_posted.size() == 1;
}

TimerId TaskQueue::schedule(Clock::time_point now, std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_next++;
    const Clock::time_point due = now + delay;
    m_timers.emplace(id, Timer{due, std::move(task)});
    m_order.emplace(due, id);
    return id;
}

void TaskQueue::cancel(TimerId timer)
{
    const auto it = m_timers.find(timer);
    if (it == m_timers.end())
        return;
    const auto [first, last] = m_order.equal_range(it->second.due);
    m_order.erase(std::find_if(first, last, [timer](const auto &entry) { return entry.second == timer; }));
    m_timers.erase(it);
}

std::chrono::milliseconds TaskQueue::untilNext(std::chrono::milliseconds most, Clock::time_point now) const
{
    {
        const std::lock_guard lock(m_mutex);
        if (!m_posted.empty())
            return std::chrono::milliseconds(0);
    }
    if (m_order.empty())
        return most;
    const auto left = std::chrono::ceil<std::chrono::milliseconds>(m_order.begin()->first - now);
    return std::clamp(left, std::chrono::milliseconds(0), most);
}

void TaskQueue::runDue(Clock::time_point now)
{
    std::deque<std::function<void()>> tasks;
    {
        const std::lock_guard lock(m_mutex);
        tasks.swap(m_posted);
    }
    for (auto &task : tasks)
        task();
    std::vector<TimerId> due;
    for (auto it = m_order.begin(); it != m_order.end() && it->first <= now; ++it)
        due.push_back(it->second);
    for (const TimerId id : due) {
        const auto it = m_timers.find(id);
        if (it == m_timers.end())
            continue; // (cancelled by one before it)
        const std::function<void()> task = std::move(it->second.task);
        cancel(id);
        task();
    }
}

} // namespace brulion::atrament
