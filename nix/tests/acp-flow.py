# A device of the AI agents server, as Brulion on a phone talks to it, run inside the VM of
# checks.x86_64-linux.acp-vm (nix/tests/acp-vm.nix) against services.brulion-acp: pairing with the
# code `brulion-acp pair` printed, the server's info, one whole turn of the scripted agent
# (scripts/ux-bench/fake-agent.mjs: initialize, session/new, session/prompt and its streamed answer)
# and the token refused once the device is revoked.
#
#   python3 acp-flow.py pair <base> <code> <device name>   # prints {"token": …, "id": …}
#   python3 acp-flow.py info <base> <token>                # prints the info JSON
#   python3 acp-flow.py synced <base> <token> <after>      # waits for a finished Nextcloud run
#                                                          # whose `last` is after <after> ("" =
#                                                          # any), prints info's `sync`
#   python3 acp-flow.py turn <base> <token> <agent>        # prints the agent's answer
#   python3 acp-flow.py refused <base> <token>
import json
import sys
import time
import urllib.error
import urllib.request

step, base = sys.argv[1], sys.argv[2].rstrip("/")


def request(method, path, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(f"{base}/acp/v1/{path}", data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            return r.status, json.loads(r.read().decode() or "null")
    except urllib.error.HTTPError as e:
        text = e.read().decode()
        try:
            return e.code, json.loads(text)
        except ValueError:
            return e.code, text


def expect(status, wanted, what, answer):
    if status != wanted:
        sys.exit(f"{what}: HTTP {status} (wanted {wanted}): {answer}")


if step == "pair":
    code, name = sys.argv[3], sys.argv[4]
    status, answer = request("POST", "pair", {"code": code, "device": name})
    expect(status, 200, "pair", answer)
    assert answer["device"]["name"] == name, answer
    print(json.dumps({"token": answer["token"], "id": answer["device"]["id"]}, ensure_ascii=False))

elif step == "info":
    status, answer = request("GET", "info", token=sys.argv[3])
    expect(status, 200, "info", answer)
    print(json.dumps(answer, ensure_ascii=False))

elif step == "synced":
    token, after = sys.argv[3], sys.argv[4]
    deadline = time.monotonic() + 150
    while True:
        status, answer = request("GET", "info", token=token)
        expect(status, 200, "info", answer)
        sync = answer["sync"]
        if not sync.get("running") and sync.get("last", "") > after:
            print(json.dumps(sync, ensure_ascii=False))
            break
        if time.monotonic() > deadline:
            sys.exit(f"no finished sync run after {after!r}: {sync}")
        time.sleep(1)

elif step == "turn":
    token, agent = sys.argv[3], sys.argv[4]
    status, answer = request("POST", "streams", {"agent": agent}, token)
    expect(status, 201, "open stream", answer)
    stream, root = answer["stream"], answer["root"]
    sent = 0
    seen = 0
    replies = {}
    text = []

    def send(message):
        global sent
        status, answer = request(
            "POST", f"streams/{stream}/send", {"from": sent, "messages": [message]}, token
        )
        expect(status, 200, "send", answer)
        sent += 1

    def wait_for(request_id):
        global seen
        deadline = time.monotonic() + 90
        while request_id not in replies:
            if time.monotonic() > deadline:
                sys.exit(f"no answer to request {request_id}; text so far: {''.join(text)!r}")
            status, answer = request(
                "GET", f"streams/{stream}/receive?after={seen}&wait=10", token=token
            )
            expect(status, 200, "receive", answer)
            for item in answer["messages"]:
                seen = max(seen, item["seq"])
                m = item["message"]
                if "id" in m and "method" not in m:
                    replies[m["id"]] = m
                elif m.get("method") == "session/update":
                    u = m["params"]["update"]
                    if u.get("sessionUpdate") == "agent_message_chunk":
                        text.append(u["content"]["text"])
            if answer.get("closed") and request_id not in replies:
                sys.exit(f"stream closed: {answer.get('why')}")
        reply = replies[request_id]
        if "error" in reply:
            sys.exit(f"request {request_id} failed: {reply}")
        return reply["result"]

    send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
          "params": {"protocolVersion": 1, "clientCapabilities": {}}})
    init = wait_for(1)
    assert init["agentInfo"]["name"] == "bench-agent", init
    send({"jsonrpc": "2.0", "id": 2, "method": "session/new",
          "params": {"cwd": root, "mcpServers": []}})
    session = wait_for(2)["sessionId"]
    send({"jsonrpc": "2.0", "id": 3, "method": "session/prompt",
          "params": {"sessionId": session, "prompt": [{"type": "text", "text": "Cześć, co umiesz?"}]}})
    done = wait_for(3)
    assert done["stopReason"] == "end_turn", done
    print("".join(text))

elif step == "refused":
    status, answer = request("GET", "info", token=sys.argv[3])
    expect(status, 401, "info with a revoked token", answer)

else:
    sys.exit(f"unknown step {step}")
