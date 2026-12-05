"""Exercise ha-operator validate against a loopback fixture with no Home Assistant credentials."""

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading


CHECK = "/api/config/core/check_config"
RELOAD = "/api/services/homeassistant/reload_all"


class Fixture(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def json_response(self, body, status=200):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.server.posts.append(self.path)
        if self.path == CHECK:
            self.json_response(self.server.check_response)
        elif self.path == RELOAD:
            self.json_response([])
        else:
            self.json_response({}, 404)

    def do_GET(self):
        if self.path == "/api/":
            self.json_response({"message": "API running."})
        elif self.path == "/api/error_log":
            self.json_response("")
        elif self.path == "/api/websocket":
            self.websocket()
        else:
            self.json_response({}, 404)

    def websocket(self):
        self.close_connection = True
        key = self.headers["Sec-WebSocket-Key"]
        digest = hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode())
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(digest.digest()).decode())
        self.end_headers()

        def send(body):
            data = json.dumps(body).encode()
            assert len(data) < 126
            self.wfile.write(bytes((0x81, len(data))) + data)

        def receive():
            size = self.rfile.read(2)[1] & 127
            if size == 126:
                size = int.from_bytes(self.rfile.read(2), "big")
            mask = self.rfile.read(4)
            payload = self.rfile.read(size)
            return json.loads(bytes(byte ^ mask[i % 4] for i, byte in enumerate(payload)))

        send({"type": "auth_required"})
        assert receive()["type"] == "auth"
        send({"type": "auth_ok"})
        command = receive()
        assert command["type"] == "system_log/list"
        send({"id": command["id"], "type": "result", "success": True, "result": []})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)

    with tempfile.TemporaryDirectory(prefix="ha-validate-smoke-") as tmp:
        root = Path(tmp)
        fixture_file = root / "fixture.yaml"
        fixture_file.write_text("{}", encoding="utf-8")
        with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            env = os.environ | {
                "HA_OPERATOR_ROOT": tmp,
                "HA_URL": f"http://127.0.0.1:{server.server_port}",
                "HA_TOKEN": "offline-test",
                "HA_ALLOW_DESTRUCTIVE": "0",
                "HA_SSH_HOST": "127.0.0.1",
            }

            def run(check, args, expected_posts, expected_ok):
                server.posts = []
                server.check_response = check
                result = subprocess.run(
                    [str(binary), "validate", "--poll-secs", "1", *args],
                    env=env, capture_output=True, text=True, timeout=12,
                )
                report = json.loads(result.stdout)
                assert server.posts == expected_posts, (server.posts, report)
                assert report["ok"] == expected_ok, report
                assert result.returncode == (0 if expected_ok else 1), report
                return {step["name"]: step for step in report["steps"]}

            upload = ["--push-remote", "www/fixture.yaml", "--push-local"]
            try:
                run({"result": "valid"}, [], [CHECK, RELOAD], True)
                for reply in ({}, {"result": "invalid"}):
                    blocked = run(reply, [], [CHECK], False)
                    assert blocked["apply"]["detail"]["skipped"]
                blocked = run({"result": "valid"}, [*upload, str(root / "missing")], [], False)
                assert blocked["apply"]["detail"]["reason"] == "upload failed"
                dry = run({"result": "valid"}, [*upload, str(fixture_file), "--push-dry-run"], [CHECK], True)
                assert list(dry)[:3] == ["push", "check_config", "apply"]
                assert dry["apply"]["detail"]["reason"] == "dry run"
                refused = run({"result": "valid"}, [*upload, str(fixture_file), "--apply", "restart"], [], False)
                assert list(refused) == ["restart"]
                print("Validation smoke passed: valid, invalid, malformed, failed upload, dry run, and restart refusal")

                def ping(settings):
                    return subprocess.run(
                        [str(binary), "api", "ping"], cwd=root, env=settings,
                        capture_output=True, text=True, timeout=12,
                    )

                dotenv = root / ".env"
                dotenv.write_text(
                    f"HA_URL={env['HA_URL']}\nHA_TOKEN='offline-test'\n",
                    encoding="utf-8-sig",
                )
                from_file = env.copy()
                from_file.pop("HA_URL")
                from_file.pop("HA_TOKEN")
                success = ping(from_file)
                assert success.returncode == 0, success.stderr
                assert json.loads(success.stdout)["results"][0]["data"]["message"] == "API running."

                missing_root = ping(from_file | {"HA_OPERATOR_ROOT": str(root / "missing")})
                assert missing_root.returncode == 1, missing_root.stderr
                assert "HA_OPERATOR_ROOT must point to an existing directory" in missing_root.stderr

                dotenv.write_text("HA_TOKEN=\"\n", encoding="utf-8")
                malformed = ping(from_file)
                assert malformed.returncode == 1, malformed.stderr
                assert "unterminated quoted value" in malformed.stderr
                assert "panicked" not in malformed.stderr
                print("Configuration smoke passed: Windows UTF-8 BOM, explicit root, and malformed quotes")
            finally:
                server.shutdown()
                worker.join()


if __name__ == "__main__":
    main()
