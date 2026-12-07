return function(raw)
    return function(request)
        local reply = raw(request)
        if type(reply) ~= "table" then
            error("brulion.ai: no answer", 2)
        end
        if reply.error ~= nil then
            error("brulion.ai: " .. tostring(reply.error), 2)
        end
        return reply.text, reply
    end
end
