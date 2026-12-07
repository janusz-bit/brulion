-- Trusted code: the wrappers of the `brulion` API's functions (engine/env.rs).
--
-- A function of the API is a Rust function that returns its error as the first value (nil: none)
-- and its results after it; the wrapper raises the error at the script's line — as the C++
-- engine's `luaL_where(L, 1)` does, a Rust function could not (its error would be an object, not
-- a text a script's pcall gives back).
local error, type, tostring = error, type, tostring
local yield, isyieldable = coroutine.yield, coroutine.isyieldable

-- n: how many results the function gives (none, one or two).
local function wrap(raw, n)
    if n == 0 then
        return function(...)
            local err = raw(...)
            if err ~= nil then
                error(err, 2)
            end
        end
    elseif n == 1 then
        return function(...)
            local err, a = raw(...)
            if err ~= nil then
                error(err, 2)
            end
            return a
        end
    end
    return function(...)
        local err, a, b = raw(...)
        if err ~= nil then
            error(err, 2)
        end
        return a, b
    end
end

-- brulion.ask, choose and form: the raw function checks the arguments and gives the question; the
-- call waits for the host's answer in a yield (the engine's thread; never in a coroutine of the
-- script or a library's callback).
local function question(raw, name)
    return function(...)
        local err, q = raw(...)
        if err ~= nil then
            error(err, 2)
        end
        if not isyieldable() then
            error(name .. ": cannot wait for an answer here (inside a coroutine or a library callback)", 2)
        end
        return yield(q)
    end
end

-- brulion.ai: the host's answer comes back as a table; the wrapper turns {error} into an error at
-- the script's line and returns the text (and the whole reply).
local function ai(raw)
    return function(request)
        local err, q = raw(request)
        if err ~= nil then
            error(err, 2)
        end
        if not isyieldable() then
            error("brulion.ai: cannot wait for an answer here (inside a coroutine or a library callback)", 2)
        end
        local reply = yield(q)
        if type(reply) ~= "table" then
            error("brulion.ai: no answer", 2)
        end
        if reply.error ~= nil then
            error("brulion.ai: " .. tostring(reply.error), 2)
        end
        return reply.text, reply
    end
end

-- getfenv and setfenv of an extension: its own environment, nothing else.
local function fenv(env)
    return function()
        return env
    end, function()
        error("setfenv is not available", 2)
    end
end

return { wrap = wrap, question = question, ai = ai, fenv = fenv }
