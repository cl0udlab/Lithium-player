import os
import secrets
from pathlib import Path

SECRET_PATH = Path("data") / "secret_key"


def load_secret_key() -> str:
    """登入 token 的簽章金鑰。沒有設定 SECRET_KEY 時, 第一次啟動自動產生並保存"""
    if key := os.getenv("SECRET_KEY"):
        return key
    SECRET_PATH.parent.mkdir(parents=True, exist_ok=True)
    try:
        # 只有建立檔案的那個程序會寫入, 而且只有自己讀得到
        fd = os.open(SECRET_PATH, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(secrets.token_hex(32))
    except FileExistsError:
        pass
    key = SECRET_PATH.read_text().strip()
    if not key:
        raise RuntimeError(f"{SECRET_PATH} 是空的, 請刪除它再重新啟動")
    return key
