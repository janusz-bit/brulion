return function(raw, done)
    return function(name)
        local state, value, key = raw(name)
        if state == nil then
            error(value, 2)
        end
        if state == true then
            return value
        end
        local ok, result = pcall(value)
        done(key, ok, result)
        if not ok then
            error(result, 0)
        end
        if result == nil then
            return true
        end
        return result
    end
end
