import os
import sqlite3
from pathlib import Path
from typing import Generator

from sqlalchemy import Engine, event
from sqlalchemy.engine import make_url
from sqlmodel import SQLModel, create_engine, Session  # noqa: F401

import models  # noqa: F401 # for creating tables

# 大量同步時其他寫入要排隊, 預設的 5 秒不夠
SQLITE_BUSY_SECONDS = 30


def database_url() -> str:
    """DATABASE_URL 優先, 其次是舊的 SQLIP (PostgreSQL), 都沒有就用 SQLite"""
    if url := os.getenv("DATABASE_URL"):
        return url
    if host := os.getenv("SQLIP"):
        return f"postgresql://postgres:postgres@{host}:5432/lithium"
    return "sqlite:///data/lithium.db"


def _setup_sqlite(connection: sqlite3.Connection, _record):
    # SQLite 預設不檢查外鍵
    connection.execute("PRAGMA foreign_keys=ON")
    # WAL 讓讀取不必等寫入, 也減少 SD 卡的寫入量
    connection.execute("PRAGMA journal_mode=WAL")
    connection.execute("PRAGMA synchronous=NORMAL")
    # 內建的 lower 只處理英文字母, 搜尋 é 會找不到 É
    connection.create_function(
        "lower",
        1,
        lambda value: value.lower() if isinstance(value, str) else value,
        deterministic=True,
    )


def make_engine(url: str) -> Engine:
    echo = os.getenv("SQL_ECHO", "").lower() in ("1", "true")
    parsed = make_url(url)
    if parsed.get_backend_name() != "sqlite":
        return create_engine(url, echo=echo)
    if parsed.database and parsed.database != ":memory:":
        Path(parsed.database).parent.mkdir(parents=True, exist_ok=True)
    engine = create_engine(
        url, echo=echo, connect_args={"timeout": SQLITE_BUSY_SECONDS}
    )
    event.listen(engine, "connect", _setup_sqlite)
    return engine


for _table in SQLModel.metadata.tables.values():
    # 否則刪掉最後一筆後, 新資料會拿到同一個編號, 舊的快取就會對錯
    _keys = list(_table.primary_key.columns)
    if len(_keys) == 1 and not _keys[0].foreign_keys:
        _table.dialect_options["sqlite"]["autoincrement"] = True

engine = make_engine(database_url())


def get_db() -> Generator[Session, None, None]:
    """獲取資料庫連線"""
    with Session(engine) as session:
        try:
            yield session
        finally:
            session.close()
