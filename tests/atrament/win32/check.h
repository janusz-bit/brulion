#pragma once
// A test runner without Qt for tst_atrament_win32 (it runs under Wine in the cross build, where
// there is no QtTest): `CHECK(cond)` and `CHECK_EQ(a, b)` note a failure and go on, `SKIP(why)`
// ends a test as skipped; main() runs every TEST in order (or those whose name contains argv[1])
// and returns the number of failures.
#include <cstdio>
#include <functional>
#include <string>
#include <vector>

namespace check {

struct Test {
    const char *name;
    void (*run)();
};
inline std::vector<Test> &tests()
{
    static std::vector<Test> all;
    return all;
}
struct Register {
    Register(const char *name, void (*run)()) { tests().push_back({name, run}); }
};
inline int &failures()
{
    static int n = 0;
    return n;
}
struct Skipped {
    std::string why;
};

inline std::string show(const std::u16string &s)
{
    std::string out;
    for (const char16_t c : s) {
        if (c >= 0x20 && c < 0x7f)
            out += char(c);
        else {
            char buf[12];
            std::snprintf(buf, sizeof buf, "\\u%04x", unsigned(c));
            out += buf;
        }
    }
    return '"' + out + '"';
}
inline std::string show(const char16_t *s)
{
    return show(std::u16string(s));
}
inline std::string show(const std::string &s)
{
    return '"' + s + '"';
}
inline std::string show(const char *s)
{
    return show(std::string(s));
}
inline std::string show(bool b)
{
    return b ? "true" : "false";
}
template<typename T>
std::string show(const T &v)
{
    if constexpr (std::is_enum_v<T>)
        return std::to_string(int(v));
    else if constexpr (std::is_arithmetic_v<T>)
        return std::to_string(v);
    else
        return "(value)";
}

inline void fail(const char *file, int line, const std::string &what)
{
    ++failures();
    const char *name = file;
    for (const char *c = file; *c; ++c)
        if (*c == '/' || *c == '\\')
            name = c + 1;
    std::printf("FAIL  %s:%d: %s\n", name, line, what.c_str());
}

inline int runAll(int argc, char **argv)
{
    int ran = 0, skipped = 0;
    for (const Test &t : tests()) {
        if (argc > 1 && std::string(t.name).find(argv[1]) == std::string::npos)
            continue;
        const int before = failures();
        try {
            t.run();
        } catch (const Skipped &s) {
            ++skipped;
            std::printf("SKIP  %s: %s\n", t.name, s.why.c_str());
            continue;
        }
        ++ran;
        std::printf("%s  %s\n", failures() == before ? "PASS" : "FAIL", t.name);
    }
    std::printf("Totals: %d run, %d skipped, %d failed checks\n", ran, skipped, failures());
    std::fflush(stdout);
    return failures();
}

} // namespace check

#define TEST(name)                                                                                                     \
    static void name();                                                                                                \
    static const check::Register name##_registered(#name, &name);                                                      \
    static void name()
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        if (!(cond))                                                                                                   \
            check::fail(__FILE__, __LINE__, #cond);                                                                    \
    } while (false)
#define CHECK_EQ(a, b)                                                                                                 \
    do {                                                                                                               \
        const auto &check_a = (a);                                                                                     \
        const auto &check_b = (b);                                                                                     \
        if (!(check_a == check_b))                                                                                     \
            check::fail(__FILE__, __LINE__,                                                                            \
                        std::string(#a " == " #b ": ") + check::show(check_a) + " != " + check::show(check_b));        \
    } while (false)
#define SKIP(why)                                                                                                      \
    throw check::Skipped                                                                                               \
    {                                                                                                                  \
        why                                                                                                            \
    }
