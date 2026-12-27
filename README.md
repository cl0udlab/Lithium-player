# Lithium Player

Lithium Player 是一個現代化的多媒體播放應用程式，支援音樂、影片和多種格式檔案的播放與管理。

## 部署方式

### Docker Compose 部署

```sh
git clone https://github.com/cl0udlab/Lithium-player
cd lithium-player
vim docker-compose.yml # 修改compose文件
```

```yml
backend:
    image: phillychi3/lithium-player-backend:latest
    container_name: lithium-backend
    volumes:
        - backend:/app/data
        - C:\Users\user\Music:/media # 前面換成自己的音樂目錄
    ports:
        - "8000:8000"
    environment:
        APP_URL: 前端的網址(如果有的話
    networks:
        - lithium-network
```

```sh
docker-compose up -d
```

預設使用 SQLite，資料庫在 `data/lithium.db`。要改用 PostgreSQL 時，加上另一個設定檔：

```sh
docker compose -f docker-compose.yml -f docker-compose.postgres.yml up -d
```

也可以用 `DATABASE_URL` 指定任何一個資料庫。原本的 `SQLIP` 仍然有效，代表使用該主機上的 PostgreSQL。

### Raspberry Pi 部署

需要 64 位元的 Raspberry Pi OS (Bookworm 以後)。後端會裝成 systemd 服務，不需要 Docker 或 PostgreSQL：

```sh
git clone https://github.com/cl0udlab/Lithium-player
cd Lithium-player
sudo bash install/raspberry/install.sh --media /mnt/music # 換成自己的音樂目錄
```

要一併安裝網頁版就加上 `--web`，裝好後開啟 `http://樹莓派的IP:3000`：

```sh
sudo bash install/raspberry/install.sh --media /mnt/music --web
```



更新時 `git pull` 後再執行一次即可，設定會沿用，資料庫會先備份，新版無法啟動時會自動換回舊版。其他選項請看 `--help`。

```sh
sudo lithium-manage create-admin 名稱   # 建立管理員，連接 Subsonic 需要
sudo systemctl status lithium
sudo journalctl -u lithium -f
```

有些 API 不需要登入就能使用，請只放在信任的區域網路，不要直接開放到網際網路。

### 從 PostgreSQL 搬到 SQLite

先停止後端，並安裝 PostgreSQL 驅動 (`poetry install --extras postgres`)，再到 `backend/src` 執行。來源不會被更動：

```sh
poetry run python manage.py migrate postgresql://postgres:postgres@localhost:5432/lithium
```

完成後把 `data` 資料夾整個複製到新的位置，圖片與設定才會一起過去。搬到 Raspberry Pi 時：

```sh
sudo systemctl stop lithium
sudo cp -r data/. /var/lib/lithium/data/
sudo chown -R lithium:lithium /var/lib/lithium/data
sudo systemctl start lithium
```

資料庫記錄的是檔案的完整路徑，音樂在新機器上的位置不同時，需要重新掃描。

## 開發環境

1. clone專案:

```sh
git clone https://github.com/cl0udlab/Lithium-player
cd lithium-player
```

2. 安裝依賴:

```sh
pnpm install

cd backend
poetry install
```

3. 啟動開發環境:

```sh
# 後端
cd backend
poetry run uvicorn src.main:app --reload
# 網頁版
pnpm dev:web
# 桌面版
pnpm dev:desktop
```

## 專案結構

| 路徑                              | 內容                                         |
| --------------------------------- | -------------------------------------------- |
| `backend`                         | FastAPI 後端                                 |
| `frontend/web`                    | 網頁版 (SvelteKit)                           |
| `frontend/desktop`                | 桌面版 (Tauri + Svelte)                      |
| `frontend/desktop/src-tauri/core` | 音訊引擎、音樂來源與本機音樂庫，不依賴 Tauri |
| `packages/ui`                     | 兩個前端共用的介面元件與主題                 |

網頁版的 Docker 映像要從專案根目錄建置：

```sh
docker build -f frontend/web/Dockerfile .
```

## 桌面版

桌面版可以單獨使用，不需要後端。音樂來源有三種，可以同時加入：

- 本機資料夾：FLAC、ALAC、WAV、AIFF、MP3、AAC、Vorbis、Opus
- 直接連接 Subsonic / OpenSubsonic 伺服器
- Lithium 後端

同一首歌在直連的 Subsonic 與 Lithium 後端都找得到時，搜尋只會顯示直連的版本。密碼存在作業系統的憑證管理員，不會寫進設定檔。

「音訊輸出」頁可以設定獨佔模式 (WASAPI，僅限 Windows)、位元完美、取樣率與位元深度、裝置／解碼／網路緩衝、串流位元率、ReplayGain、無縫播放與等化器，並顯示目前的訊號路徑。位元率上限只對直連的 Subsonic 有效，因為 Lithium 後端不轉檔。

播放畫面有「演出」「歌詞」「封面」三種模式，演出效果可選焰色、結晶或軌域，背景可以換成自己的圖片或影片。來源沒有同步歌詞時，會把歌名、演出者、專輯與長度傳給 lrclib.net 和 amll.dev 查詢，可以在播放畫面的顯示設定關閉。

播放時會登記到系統的媒體控制，鍵盤媒體鍵、耳機按鈕與系統的媒體面板都能操作。

除了 Node.js 與 pnpm，建置還需要最新穩定版的 [Rust](https://rustup.rs)、CMake，以及 [Tauri 的系統需求](https://tauri.app/start/prerequisites/)。

```sh
pnpm build:desktop   # 安裝檔輸出到 frontend/desktop/src-tauri/target/release/bundle
pnpm test:desktop
```

不開視窗也能測試音訊引擎：

```sh
cd frontend/desktop/src-tauri
cargo run -p lithium-core --example play -- --exclusive --bit-perfect song.flac
```
