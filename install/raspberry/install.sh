#!/usr/bin/env bash
# 把 Lithium 後端裝成 systemd 服務，適用 64 位元的 Raspberry Pi OS (Bookworm 以後)。
# 重複執行就是更新：會先備份資料庫，新版啟動失敗時自動換回舊版。
set -euo pipefail

APP=/opt/lithium
DATA=/var/lib/lithium
CONFIG=/etc/lithium/lithium.env
UNIT=/etc/systemd/system/lithium.service
MANAGE=/usr/local/bin/lithium-manage
SERVICE_USER=lithium
POETRY_VERSION=2.5.1
DENO_VERSION=2.5.6
KEEP_BACKUPS=5

usage() {
	cat <<'TEXT'
用法: sudo bash install.sh [選項]

  --media 路徑     音樂或影片資料夾，可重複指定
  --port 埠號      預設 8000
  --bind 位址      預設 0.0.0.0（區網可連）；只給本機用填 127.0.0.1
  --app-url 網址   網頁版的網址，允許它跨來源連線
  --no-deno        不安裝 Deno（YouTube 播放會受影響）
  --uninstall      移除程式，保留資料與設定

更新時沒有指定的選項會沿用原本的設定。
TEXT
}

say() { printf '\033[1;32m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m注意:\033[0m %s\n' "$*" >&2; }
die() {
	printf '\033[1;31m錯誤:\033[0m %s\n' "$*" >&2
	exit 1
}

media=() port='' bind='' app_url='' deno=1 uninstall=0
while (($#)); do
	case $1 in
	--media | --port | --bind | --app-url)
		[[ -n ${2:-} ]] || die "$1 後面要有值"
		case $1 in
		--media) media+=("$2") ;;
		--port) port=$2 ;;
		--bind) bind=$2 ;;
		--app-url) app_url=$2 ;;
		esac
		shift 2
		;;
	--no-deno) deno=0 && shift ;;
	--uninstall) uninstall=1 && shift ;;
	-h | --help) usage && exit ;;
	*) usage >&2 && die "不認得的選項: $1" ;;
	esac
done

((EUID == 0)) || die '請用 sudo 執行'
command -v systemctl >/dev/null || die '這個系統沒有 systemd'

if ((uninstall)); then
	systemctl disable --now lithium.service 2>/dev/null || true
	rm -f "$UNIT" "$MANAGE"
	rm -rf "$APP"
	systemctl daemon-reload
	say "已移除程式。資料保留在 $DATA，設定保留在 ${CONFIG%/*}"
	exit
fi

# ---- 檢查，全部通過才開始更動系統 ----

backend=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../backend" 2>/dev/null && pwd) ||
	die '找不到 backend 資料夾，請在完整的專案裡執行'
[[ -f $backend/src/manage.py && -f $backend/poetry.lock ]] || die "$backend 不完整"

arch=$(dpkg --print-architecture 2>/dev/null) || die '只支援 Raspberry Pi OS、Debian 或 Ubuntu'
case $arch in
arm64) deno_target=aarch64-unknown-linux-gnu ;;
amd64) deno_target=x86_64-unknown-linux-gnu ;;
*) die "不支援 $arch。Raspberry Pi 請改裝 64 位元的 Raspberry Pi OS" ;;
esac

[[ -z $port || ($port =~ ^[0-9]{1,5}$ && $((10#$port)) -ge 1024 && $((10#$port)) -le 65535) ]] ||
	die '埠號要在 1024 到 65535 之間'
[[ -z $bind || $bind =~ ^[0-9a-fA-F.:]+$ ]] || die "--bind 要填 IP 位址: $bind"
[[ -z $app_url || $app_url =~ ^https?://[][A-Za-z0-9.:-]+$ ]] ||
	die '--app-url 要像 http://192.168.1.10:3000，結尾不要有斜線'
for dir in "${media[@]}"; do
	[[ $dir == /* && -d $dir ]] || die "媒體資料夾要是存在的絕對路徑: $dir"
	[[ $dir != *[[:space:]%\"\\]* ]] || die "媒體資料夾的路徑不能有空白或 % \" \\: $dir"
done

free=$(df --output=avail -m /opt | tail -1)
((free >= 1500)) || die "/opt 至少要有 1.5 GB 空間，目前剩 $free MB"

# ---- 相依套件 ----

say '安裝系統套件'
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends python3 python3-venv ca-certificates curl unzip >/dev/null
python3 -c 'import sys; sys.exit(not (3, 11) <= sys.version_info[:2] <= (3, 13))' ||
	die "需要 Python 3.11 到 3.13，目前是 $(python3 -V)"

if ! id "$SERVICE_USER" &>/dev/null; then
	useradd --system --user-group --home-dir "$DATA" --no-create-home --shell /usr/sbin/nologin "$SERVICE_USER"
fi
install -d -m 0755 "$APP" "$APP/bin"
install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_USER" "$DATA" "$DATA/data"
install -d -m 0755 "${CONFIG%/*}"

# ---- 在旁邊準備好新版，這段期間舊版繼續服務 ----

new=$APP/releases/$(date +%Y%m%d-%H%M%S)
old=$(readlink -f "$APP/current" 2>/dev/null || true)
switched=0
cleanup() {
	((switched)) || rm -rf "$new"
}
trap cleanup EXIT

say '準備 Python 環境（第一次需要幾分鐘）'
install -d "$new"
cp -r "$backend/src" "$new/app"
# 開發用的資料、金鑰與快取不能帶進正式環境
rm -rf "$new/app/data" "$new/app/.env"
find "$new/app" -name __pycache__ -type d -prune -exec rm -rf {} +
if [[ $("$APP/poetry/bin/poetry" --version 2>/dev/null) != *"$POETRY_VERSION"* ]]; then
	rm -rf "$APP/poetry"
	python3 -m venv "$APP/poetry"
	"$APP/poetry/bin/pip" install -q --disable-pip-version-check "poetry==$POETRY_VERSION"
fi
python3 -m venv "$new/venv"
cp "$backend/pyproject.toml" "$backend/poetry.lock" "$new/"
(
	cd "$new"
	export VIRTUAL_ENV=$new/venv PATH=$new/venv/bin:$PATH POETRY_CACHE_DIR=$APP/cache
	export PYTHON_KEYRING_BACKEND=keyring.backends.null.Keyring
	"$APP/poetry/bin/poetry" install --only main --no-interaction --no-ansi -q
)
rm -rf "$APP/cache"
# 專案若放在權限較嚴的家目錄，複製過來的檔案服務帳號會讀不到
chmod -R a+rX "$new"
"$new/venv/bin/python" -m compileall -q "$new/app"

if ((deno)) && [[ $("$APP/bin/deno" --version 2>/dev/null | head -1) != "deno $DENO_VERSION "* ]]; then
	say "安裝 Deno $DENO_VERSION"
	tmp=$(mktemp -d)
	url=https://github.com/denoland/deno/releases/download/v$DENO_VERSION/deno-$deno_target.zip
	if curl -fsSL --retry 3 -o "$tmp/deno-$deno_target.zip" "$url" &&
		curl -fsSL --retry 3 -o "$tmp/sum" "$url.sha256sum" &&
		(cd "$tmp" && sha256sum -c --status sum) &&
		unzip -q "$tmp/deno-$deno_target.zip" -d "$tmp"; then
		install -m 0755 "$tmp/deno" "$APP/bin/deno"
	else
		warn 'Deno 下載失敗，YouTube 播放可能受影響。之後重新執行這個腳本即可補裝'
	fi
	rm -rf "$tmp"
fi

# ---- 設定 ----

if [[ ! -f $CONFIG ]]; then
	install -m 0640 -g "$SERVICE_USER" /dev/null "$CONFIG"
	cat >"$CONFIG" <<TEXT
# 修改後執行: sudo systemctl restart lithium
LITHIUM_BIND=0.0.0.0
LITHIUM_PORT=8000
# 網頁版的網址，沒有用網頁版就留空
APP_URL=
# 預設使用 $DATA/data/lithium.db。網址有特殊字元時用單引號包起來
#DATABASE_URL=
TEXT
fi
set_config() {
	[[ -z $2 ]] && return
	if grep -q "^$1=" "$CONFIG"; then
		sed -i "s|^$1=.*|$1=$2|" "$CONFIG"
	else
		printf '%s=%s\n' "$1" "$2" >>"$CONFIG"
	fi
}
set_config LITHIUM_BIND "$bind"
set_config LITHIUM_PORT "$port"
set_config APP_URL "$app_url"
port=$(sed -n 's/^LITHIUM_PORT=//p' "$CONFIG")
bind=$(sed -n 's/^LITHIUM_BIND=//p' "$CONFIG")

# 外接硬碟掛載好才啟動，否則掃描會以為檔案都不見了
mounts=''
if ((${#media[@]})); then
	mounts="RequiresMountsFor=${media[*]}"
elif [[ -f $UNIT ]]; then
	mounts=$(grep '^RequiresMountsFor=' "$UNIT" || true)
fi

unit_backup=$(mktemp)
[[ -f $UNIT ]] && cp "$UNIT" "$unit_backup"
cat >"$UNIT" <<TEXT
[Unit]
Description=Lithium Player backend
After=network-online.target
Wants=network-online.target
$mounts

[Service]
User=$SERVICE_USER
Group=$SERVICE_USER
WorkingDirectory=$DATA
EnvironmentFile=$CONFIG
Environment=PATH=$APP/bin:$APP/current/venv/bin:/usr/bin:/bin
Environment=HOME=$DATA PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1
ExecStart=$APP/current/venv/bin/uvicorn main:app --app-dir $APP/current/app --host \${LITHIUM_BIND} --port \${LITHIUM_PORT}
Restart=on-failure
RestartSec=5
TimeoutStopSec=20
UMask=0027

# 服務只需要寫自己的資料夾，媒體檔唯讀
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=read-only
ReadWritePaths=$DATA
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes

[Install]
WantedBy=multi-user.target
TEXT

cat >"$MANAGE" <<TEXT
#!/bin/sh
# 用服務的身分與設定執行管理指令，例如: sudo lithium-manage create-admin 名稱
[ "\$(id -u)" = 0 ] || { echo '請用 sudo 執行' >&2; exit 1; }
cd $DATA || exit 1
set -a
. $CONFIG
set +a
exec setpriv --reuid=$SERVICE_USER --regid=$SERVICE_USER --init-groups \\
	env HOME=$DATA PYTHONDONTWRITEBYTECODE=1 $APP/current/venv/bin/python $APP/current/app/manage.py "\$@"
TEXT
chmod 0755 "$MANAGE"

# ---- 切換 ----

healthy() {
	local host=$bind
	case $host in 0.0.0.0) host=127.0.0.1 ;; ::) host='[::1]' ;; *:*) host="[$host]" ;; esac
	for _ in {1..45}; do
		# 埠號可能被別的程式佔用，所以也要確認服務本身還活著
		if curl -fsS -m 2 "http://$host:$port/ping" 2>/dev/null | grep -q pong; then
			sleep 1
			systemctl is-active -q lithium.service && return
		fi
		sleep 1
	done
	return 1
}

if [[ -n $old && -f $DATA/data/lithium.db ]] && ! grep -q '^DATABASE_URL=.' "$CONFIG"; then
	say '備份資料庫'
	install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_USER" "$DATA/backups"
	"$MANAGE" backup "$DATA/backups/lithium-$(date +%Y%m%d-%H%M%S).db"
	find "$DATA/backups" -name 'lithium-*.db' | sort -r | tail -n +$((KEEP_BACKUPS + 1)) | xargs -r rm -f
fi

say '啟動服務'
ln -sfn "$new" "$APP/current"
switched=1
systemctl daemon-reload
systemctl enable -q lithium.service
systemctl restart lithium.service || true
if ! healthy; then
	journalctl -u lithium.service -n 30 --no-pager >&2 || true
	if [[ -n $old && -d $old ]]; then
		ln -sfn "$old" "$APP/current"
		cp "$unit_backup" "$UNIT"
		systemctl daemon-reload
		systemctl restart lithium.service || true
		rm -rf "$new"
		die '新版無法啟動，已換回舊版。原因請看上面的紀錄'
	fi
	systemctl disable -q --now lithium.service || true
	die '服務無法啟動，原因請看上面的紀錄'
fi
rm -f "$unit_backup"
# 只留目前與前一版
for release in "$APP"/releases/*; do
	[[ $release == "$new" || $release == "$old" ]] || rm -rf "$release"
done

for dir in "${media[@]}"; do
	setpriv --reuid="$SERVICE_USER" --regid="$SERVICE_USER" --init-groups test -r "$dir" -a -x "$dir" ||
		warn "服務帳號讀不到 $dir。可以安裝 acl 後執行: sudo setfacl -R -m u:$SERVICE_USER:rX '$dir'（上層資料夾也要有 x 權限）"
done

if ! "$MANAGE" has-admin; then
	if [[ -t 0 ]]; then
		say '建立管理員帳號'
		read -rp '名稱 [admin]: ' name
		"$MANAGE" create-admin "${name:-admin}" || warn '管理員沒有建立成功'
	fi
	"$MANAGE" has-admin || warn '還沒有管理員，請執行: sudo lithium-manage create-admin 名稱'
fi

say '完成'
[[ $bind == 127.0.0.1 ]] || bind=$(hostname -I | awk '{print $1}')
cat <<TEXT
  網址      http://$bind:$port
  狀態      systemctl status lithium
  紀錄      journalctl -u lithium -f
  設定      $CONFIG
  資料      $DATA/data
TEXT
