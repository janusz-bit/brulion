#pragma once

// A GPU API's object owned by one C++ value (the WebGPU renderer's webgpu.h handles, the WebGL2
// renderer's GL names): moved, never copied, released with `Release` when it goes or is replaced.
// T's empty value (nullptr, 0) owns nothing.

#include <utility>

namespace brulion::atrament {

template<typename T, auto Release>
struct Handle {
    T value{};
    Handle() = default;
    explicit Handle(T v) : value(v) { }
    Handle(Handle &&o) noexcept : value(std::exchange(o.value, T{})) { }
    Handle &operator=(Handle &&o) noexcept
    {
        if (this != &o)
            reset(std::exchange(o.value, T{}));
        return *this;
    }
    Handle(const Handle &) = delete;
    Handle &operator=(const Handle &) = delete;
    ~Handle() { reset(); }
    void reset(T v = T{})
    {
        if (value)
            Release(value);
        value = v;
    }
    T get() const { return value; }
    explicit operator bool() const { return bool(value); }
};

} // namespace brulion::atrament
