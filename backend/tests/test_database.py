"""資料庫相關測試。TEST_POSTGRES_URL 有設定時, 會一起測 PostgreSQL 與搬移。"""

import os
import subprocess
import sys
from pathlib import Path

import pytest

SRC = Path(__file__).resolve().parents[1] / "src"
POSTGRES = os.getenv("TEST_POSTGRES_URL")

# 引擎在 import 時就建立, 所以每種資料庫都用獨立的程序跑
SCENARIO = """
from pathlib import Path
from fastapi.testclient import TestClient
from sqlmodel import Session, select
from auth.auth import is_admin
from core import subsonic, syncfile
from db import engine
from main import app
from models import Album, MusicTrack, StreamTrack, SubsonicSong, Video

client = TestClient(app)
media = Path("media")
media.mkdir()


def metadata(name, **extra):
    path = media / name
    path.write_bytes(b"x")
    return dict(title=name, filename=name, file_path=str(path.resolve()), **extra)


def song(name):
    return metadata(name, artist="É", album="專輯", codec="flac", duration=3)


with Session(engine) as db:
    ids = [syncfile.sync_music_file(song(f"{i}.flac"), db).track_id for i in range(2)]
    syncfile.sync_video_file(
        metadata("a.mkv", isanime=True, tags=["x"], codec="h264", format="mkv",
                 subtitles=["zh"], audio_tracks=["ja", "en"]), db)
    db.expire_all()
    assert db.exec(select(Video)).one().audio_tracks == ["ja", "en"]

client.post("/auth/register", json={"username": "u", "password": "password"}).raise_for_status()
token = client.post("/auth/login", json={"username": "u", "password": "password"}).json()
headers = {"Authorization": "Bearer " + token["access_token"]}
client.post("/playlist/playlist", headers=headers, json={"name": "p"}).raise_for_status()
client.post("/playlist/playlist/1", headers=headers, json={"track_id": ids[1]}).raise_for_status()
assert client.get("/library/tracks", params={"q": "é"}).json()["total"] == 2

(media / "1.flac").unlink()
assert syncfile.remove_missing_music(media) == 1
with Session(engine) as db:
    assert syncfile.sync_music_file(song("2.flac"), db).track_id not in ids, "編號不能重用"

songs = [dict(id=str(i), title=f"t{i}", artist="A", album=f"al{i // 10}", albumId=str(i // 10),
              track=i % 10) for i in range(200)]
app.dependency_overrides[is_admin] = lambda: None
subsonic.load_connection = lambda: subsonic.Connection(url="http://x", username="u", password="p")
subsonic.library = lambda _: songs
subsonic.cache_path = lambda _: media
for _ in range(2):
    assert client.post("/subsonic/sync").json() == {"total": 200}
    with Session(engine) as db:
        assert len(db.exec(select(StreamTrack)).all()) == 200
        assert len(db.exec(select(SubsonicSong)).all()) == 200
        assert {a.total_tracks for a in db.exec(select(Album)).all() if a.title != "專輯"} == {10}
assert client.get("/library/tracks", params={"cached": True}).json()["total"] == 200
"""


def run(cwd: Path, *args: str, stdin: str = "", **env: str):
    clean = {
        k: v
        for k, v in os.environ.items()
        if k not in ("DATABASE_URL", "SQLIP", "SECRET_KEY")
    }
    return subprocess.run(
        [sys.executable, *args],
        cwd=cwd,
        input=stdin,
        env={**clean, "PYTHONPATH": str(SRC), "PYTHONUTF8": "1", **env},
        capture_output=True,
        encoding="utf-8",
        timeout=300,
    )


def check(result):
    assert result.returncode == 0, result.stdout + result.stderr
    return result.stdout


def test_sqlite(tmp_path):
    check(run(tmp_path, "-c", SCENARIO))
    assert (tmp_path / "data/lithium.db").exists()
    key = (tmp_path / "data/secret_key").read_text()
    check(run(tmp_path, "-c", "import main"))
    assert (tmp_path / "data/secret_key").read_text() == key, "重新啟動不能換金鑰"


def test_manage(tmp_path):
    manage = str(SRC / "manage.py")
    assert run(tmp_path, manage, "has-admin").returncode == 1
    check(run(tmp_path, manage, "create-admin", "boss", stdin="password\n"))
    check(run(tmp_path, manage, "has-admin"))
    check(run(tmp_path, manage, "backup", "copy.db"))
    assert run(tmp_path, manage, "backup", "copy.db").returncode != 0, "不能覆蓋備份"
    copy = {"DATABASE_URL": "sqlite:///copy.db"}
    check(run(tmp_path, manage, "has-admin", **copy))


@pytest.mark.skipif(not POSTGRES, reason="沒有 TEST_POSTGRES_URL")
def test_postgres_and_migration(tmp_path):
    check(run(tmp_path, "-c", SCENARIO, DATABASE_URL=POSTGRES))
    manage = str(SRC / "manage.py")
    check(run(tmp_path, manage, "migrate", POSTGRES))
    assert run(tmp_path, manage, "migrate", POSTGRES).returncode != 0, "不能覆蓋"
    check(
        run(
            tmp_path,
            "-c",
            "from sqlmodel import Session, select\n"
            "from db import engine\n"
            "from models import StreamTrack, Video\n"
            "with Session(engine) as db:\n"
            "    assert db.exec(select(Video)).one().audio_tracks == ['ja', 'en']\n"
            "    assert len(db.exec(select(StreamTrack)).all()) == 200\n",
        )
    )
