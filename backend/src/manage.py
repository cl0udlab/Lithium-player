"""管理指令: python manage.py --help"""

import argparse
import getpass
import os
import sqlite3
import sys
from contextlib import closing
from pathlib import Path

from dotenv import load_dotenv

load_dotenv()

from sqlalchemy import func, inspect, select as sql_select  # noqa: E402
from sqlmodel import Session, SQLModel, select  # noqa: E402

from db.lithium_db import engine, make_engine  # noqa: E402
from models import User, UserRole  # noqa: E402

BATCH = 1000


def create_admin(username: str) -> None:
    """建立管理員, 已有的使用者則升級並可重設密碼"""
    from auth.auth import get_password_hash

    SQLModel.metadata.create_all(engine)
    with Session(engine) as session:
        user = session.exec(select(User).where(User.username == username)).first()
        if sys.stdin.isatty():
            hint = " (留空表示不變)" if user else ""
            password = getpass.getpass(f"{username} 的密碼{hint}: ")
            if password and getpass.getpass("再輸入一次: ") != password:
                sys.exit("兩次輸入的密碼不同")
        else:
            password = sys.stdin.readline().rstrip("\r\n")
        if not password and not user:
            sys.exit("新使用者需要密碼")
        # bcrypt 只看前 72 個位元組
        if len(password.encode()) > 72:
            sys.exit("密碼太長, 最多 72 個位元組")
        user = user or User(username=username, password_hash="")
        if password:
            user.password_hash = get_password_hash(password)
        user.role = UserRole.ADMIN
        session.add(user)
        session.commit()
    print(f"{username} 現在是管理員")


def has_admin() -> bool:
    if not inspect(engine).has_table("user"):
        return False
    with Session(engine) as session:
        return (
            session.exec(select(User).where(User.role == UserRole.ADMIN)).first()
            is not None
        )


def migrate(source_url: str, target: Path) -> None:
    """把另一個資料庫 (通常是 PostgreSQL) 的內容複製成新的 SQLite 檔案"""
    if target.exists():
        sys.exit(f"{target} 已經存在, 為避免覆蓋請先移走它")
    source = make_engine(source_url)
    # 完成並核對後才改成正式檔名, 中途失敗不會留下半份資料庫
    partial = target.with_name(target.name + ".partial")
    partial.unlink(missing_ok=True)
    result = make_engine(f"sqlite:///{partial.as_posix()}")
    try:
        SQLModel.metadata.create_all(result)
        existing = inspect(source)
        total = 0
        with source.connect() as reader, result.begin() as writer:
            # 讀到的必須是同一個時間點的資料
            if source.dialect.name == "postgresql":
                reader = reader.execution_options(isolation_level="REPEATABLE READ")
            for table in SQLModel.metadata.sorted_tables:
                if not existing.has_table(table.name):
                    print(f"  {table.name}: 來源沒有這個資料表, 略過")
                    continue
                names = {c["name"] for c in existing.get_columns(table.name)}
                columns = [c for c in table.columns if c.name in names]
                rows = reader.execution_options(yield_per=BATCH).execute(
                    sql_select(*columns)
                )
                copied = 0
                for chunk in rows.mappings().partitions(BATCH):
                    writer.execute(table.insert(), [dict(row) for row in chunk])
                    copied += len(chunk)
                count = writer.execute(
                    sql_select(func.count()).select_from(table)
                ).scalar_one()
                if count != copied:
                    raise RuntimeError(f"{table.name} 筆數不符: {copied} / {count}")
                total += copied
                print(f"  {table.name}: {copied}")
        result.dispose()
        with closing(sqlite3.connect(partial)) as connection:
            broken = connection.execute("PRAGMA foreign_key_check").fetchall()
            if broken:
                raise RuntimeError(f"有 {len(broken)} 筆資料的關聯不正確")
            connection.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        partial.rename(target)
    except BaseException:
        result.dispose()
        for suffix in ("", "-wal", "-shm"):
            Path(f"{partial}{suffix}").unlink(missing_ok=True)
        raise
    print(f"完成, 共 {total} 筆 -> {target}")


def backup(target: Path) -> None:
    """服務執行中也能安全備份 SQLite, 直接複製檔案則可能不完整"""
    if engine.dialect.name != "sqlite":
        sys.exit("目前不是使用 SQLite, 請改用 pg_dump")
    database = Path(engine.url.database)
    if not database.exists():
        sys.exit(f"找不到 {database}")
    target.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    os.close(fd)
    with (
        closing(sqlite3.connect(database)) as source,
        closing(sqlite3.connect(target)) as copy,
    ):
        source.backup(copy)
    print(target)


def main() -> None:
    parser = argparse.ArgumentParser(description="Lithium 後端管理指令")
    commands = parser.add_subparsers(dest="command", required=True)
    admin = commands.add_parser(
        "create-admin", help="建立管理員, 或把既有使用者升級為管理員"
    )
    admin.add_argument("username")
    commands.add_parser("has-admin", help="有管理員時結束代碼為 0")
    move = commands.add_parser("migrate", help="從 PostgreSQL 搬到 SQLite")
    move.add_argument("source", help="postgresql://使用者:密碼@主機:5432/lithium")
    move.add_argument("--to", type=Path, default=Path("data/lithium.db"))
    save = commands.add_parser("backup", help="備份 SQLite 資料庫")
    save.add_argument("target", type=Path)
    args = parser.parse_args()
    if args.command == "create-admin":
        create_admin(args.username)
    elif args.command == "has-admin":
        sys.exit(0 if has_admin() else 1)
    elif args.command == "migrate":
        migrate(args.source, args.to)
    else:
        backup(args.target)


if __name__ == "__main__":
    main()
