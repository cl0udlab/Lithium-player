"""Regression tests for admin authorization on /setting/dir and /setting/update."""

import os
import subprocess
import sys
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "src"

AUTH_SCENARIO = """
import json
from pathlib import Path
from fastapi.testclient import TestClient
from main import app

client = TestClient(app)

settings_file = Path("data/settings.json")
before_settings = json.loads(settings_file.read_text(encoding="utf-8"))

# 1. Unauthenticated requests must be rejected (401) without mutating settings.json
r = client.get("/setting/dir", params={"path": "."})
assert r.status_code == 401, f"expected 401 for anon GET /setting/dir, got {r.status_code}: {r.text}"

r = client.post("/setting/update", json={"scan_interval": 4242, "tmd_api_key": "ANON_CANARY"})
assert r.status_code == 401, f"expected 401 for anon POST /setting/update, got {r.status_code}: {r.text}"
assert json.loads(settings_file.read_text(encoding="utf-8")) == before_settings

# 2. Invalid bearer token must be rejected (401)
bad_headers = {"Authorization": "Bearer invalid.jwt.token"}
r = client.get("/setting/dir", params={"path": "."}, headers=bad_headers)
assert r.status_code == 401, f"expected 401 for invalid token GET /setting/dir, got {r.status_code}"
r = client.post("/setting/update", json={"scan_interval": 4242}, headers=bad_headers)
assert r.status_code == 401, f"expected 401 for invalid token POST /setting/update, got {r.status_code}"
assert json.loads(settings_file.read_text(encoding="utf-8")) == before_settings

# 3. Authenticated regular user (role='user') must be forbidden (403)
client.post("/auth/register", json={"username": "bob", "password": "password123"}).raise_for_status()
bob_tok = client.post("/auth/login", json={"username": "bob", "password": "password123"}).json()
bob_headers = {"Authorization": "Bearer " + bob_tok["access_token"]}

r = client.get("/setting/dir", params={"path": "."}, headers=bob_headers)
assert r.status_code == 403, f"expected 403 for user GET /setting/dir, got {r.status_code}: {r.text}"
r = client.post("/setting/update", json={"scan_interval": 4242, "tmd_api_key": "USER_CANARY"}, headers=bob_headers)
assert r.status_code == 403, f"expected 403 for user POST /setting/update, got {r.status_code}: {r.text}"
assert json.loads(settings_file.read_text(encoding="utf-8")) == before_settings

# 4. Authenticated admin (created beforehand via manage.py create-admin) succeeds (200)
admin_tok = client.post("/auth/login", json={"username": "boss", "password": "adminpassword"}).json()
admin_headers = {"Authorization": "Bearer " + admin_tok["access_token"]}

r = client.get("/setting/dir", params={"path": "."}, headers=admin_headers)
assert r.status_code == 200, f"expected 200 for admin GET /setting/dir, got {r.status_code}: {r.text}"
assert "dirs" in r.json() and "files" in r.json()

r = client.post("/setting/update", json={"scan_interval": 300, "tmd_api_key": "ADMIN_KEY_OK"}, headers=admin_headers)
assert r.status_code == 200, f"expected 200 for admin POST /setting/update, got {r.status_code}: {r.text}"
after_settings = json.loads(settings_file.read_text(encoding="utf-8"))
assert after_settings["scan_interval"] == 300
assert after_settings["tmd_api_key"] == "ADMIN_KEY_OK"
"""


def _run(cwd: Path, *args: str, stdin: str = ""):
    clean = {
        k: v
        for k, v in os.environ.items()
        if k not in ("DATABASE_URL", "SQLIP", "SECRET_KEY")
    }
    return subprocess.run(
        [sys.executable, *args],
        cwd=cwd,
        input=stdin,
        env={**clean, "PYTHONPATH": str(SRC), "PYTHONUTF8": "1"},
        capture_output=True,
        encoding="utf-8",
        timeout=120,
    )


def test_setting_endpoints_require_admin(tmp_path):
    manage = str(SRC / "manage.py")
    res_admin = _run(tmp_path, manage, "create-admin", "boss", stdin="adminpassword\n")
    assert res_admin.returncode == 0, res_admin.stdout + res_admin.stderr

    res = _run(tmp_path, "-c", AUTH_SCENARIO)
    assert res.returncode == 0, res.stdout + res.stderr
