# A stand-in for Nextcloud's WebDAV endpoint in checks.x86_64-linux.acp-vm (nix/tests/acp-vm.nix):
# WsgiDAV serving <root> at /remote.php/dav/files/<user>, Basic auth with the user's app password
# (read from a file, never printed), every request logged to <log> as one JSON line — method,
# percent-decoded path, the Authorization header as sent, the answer's status — so the test sees
# what `acp serve --nextcloud` really sent.
#
#   python3 fake-nextcloud.py <root> <user> <password file> <log> <port>
import json
import sys
import urllib.parse

from cheroot import wsgi
from wsgidav.wsgidav_app import WsgiDAVApp

root, user, password_file, log_path, port = sys.argv[1:]
with open(password_file, encoding="utf-8") as f:
    password = f.read().strip()

app = WsgiDAVApp(
    {
        "provider_mapping": {f"/remote.php/dav/files/{user}": root},
        "simple_dc": {"user_mapping": {"*": {user: {"password": password, "roles": []}}}},
        "http_authenticator": {
            "domain_controller": None,
            "accept_basic": True,
            "accept_digest": False,
            "default_to_digest": False,
        },
        "dir_browser": {"enable": False},
        "lock_storage": True,
        "property_manager": True,
        "verbose": 1,
        "logging": {"enable": False},
    }
)


def logged(environ, start_response):
    raw = environ.get("PATH_INFO", "").encode("latin-1").decode("utf-8", "replace")
    entry = {
        "method": environ.get("REQUEST_METHOD", ""),
        "path": urllib.parse.unquote(raw),
        "authorization": environ.get("HTTP_AUTHORIZATION", ""),
    }

    def start(status, headers, exc_info=None):
        entry["status"] = int(status.split()[0])
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps(entry, ensure_ascii=False) + "\n")
        return start_response(status, headers, exc_info)

    return app(environ, start)


wsgi.Server(("127.0.0.1", int(port)), logged).safe_start()
