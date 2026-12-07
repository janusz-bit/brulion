-- Trusted code, run once before the sandbox closes the libraries (engine/env.rs).
--
-- A memory error a script catches (pcall, xpcall, coroutine.resume) would let it go on allocating
-- until the clock ends the call: the wrappers tell the engine, which then ends the call at the
-- next safepoint, as an allocation that fails does in the C++ build (Luau's own allocator hook).
--
-- string.find with a plain pattern (or none of the pattern characters) is a linear search here
-- (findplain, Rust): Luau's own is O(n·m) in one C call that the time limit cannot interrupt.
return function(flag, findplain)
    local rawpcall, rawxpcall, rawresume, rawfind, rawtype = pcall, xpcall, coroutine.resume, string.find, type
    local function check(ok, e, ...)
        if not ok and e == "not enough memory" then
            flag()
        end
        return ok, e, ...
    end
    pcall = function(f, ...)
        return check(rawpcall(f, ...))
    end
    xpcall = function(f, handler, ...)
        if rawtype(handler) == "function" then
            local inner = handler
            handler = function(err)
                if err == "not enough memory" then
                    flag()
                end
                return inner(err)
            end
        end
        return check(rawxpcall(f, handler, ...))
    end
    coroutine.resume = function(co, ...)
        return check(rawresume(co, ...))
    end
    string.find = function(s, pattern, init, plain)
        if rawtype(s) == "string" and rawtype(pattern) == "string" then
            if plain or not rawfind(pattern, "[%^%$%*%+%?%.%(%[%%%-]") then
                return findplain(s, pattern, init)
            end
        end
        return rawfind(s, pattern, init, plain)
    end
end
