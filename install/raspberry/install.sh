#!/usr/bin/env bash
set -euo pipefail

APP=/opt/lithium
DATA=/var/lib/lithium
CONFIG=/etc/lithium/lithium.env
UNIT=/etc/systemd/system/lithium.service
WEB_UNIT=/etc/systemd/system/lithium-web.service
MANAGE=/usr/local/bin/lithium-manage
SERVICE_USER=lithium
POETRY_VERSION=2.5.1
DENO_VERSION=2.5.6
NODE_VERSION=24.18.0
PNPM_VERSION=11.10.0
KEEP_BACKUPS=5

usage() {
	cat <<'TEXT'
用法: sudo bash install.sh [選項]

  --media 路徑     音樂或影片資料夾，可重複指定
  --port 埠號      預設 8000
  --bind 位址      預設 0.0.0.0（區網可連）；只給本機用填 127.0.0.1
  --web            一併安裝網頁版，之後更新會自動包含
  --web-port 埠號  網頁版的埠號，預設 3000；指定時等同加上 --web
  --no-web         移除網頁版，只留後端
  --app-url 網址   網頁版放在別台機器時的網址，允許它跨來源連線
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

media=() port='' bind='' app_url='' deno=1 uninstall=0 web='' web_port=''
while (($#)); do
	case $1 in
	--media | --port | --bind | --app-url | --web-port)
		[[ -n ${2:-} ]] || die "$1 後面要有值"
		case $1 in
		--media) media+=("$2") ;;
		--port) port=$2 ;;
		--bind) bind=$2 ;;
		--app-url) app_url=$2 ;;
		--web-port) web_port=$2 web=1 ;;
		esac
		shift 2
		;;
	--web) web=1 && shift ;;
	--no-web) web=0 && shift ;;
	--no-deno) deno=0 && shift ;;
	--uninstall) uninstall=1 && shift ;;
	-h | --help) usage && exit ;;
	*) usage >&2 && die "不認得的選項: $1" ;;
	esac
done

((EUID == 0)) || die '請用 sudo 執行'
command -v systemctl >/dev/null || die '這個系統沒有 systemd'

if ((uninstall)); then
	systemctl disable --now lithium-web.service 2>/dev/null || true
	systemctl disable --now lithium.service 2>/dev/null || true
	rm -f "$UNIT" "$WEB_UNIT" "$MANAGE"
	rm -rf "$APP"
	systemctl daemon-reload
	say "已移除程式。資料保留在 $DATA，設定保留在 ${CONFIG%/*}"
	exit
fi



backend=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../backend" 2>/dev/null && pwd) ||
	die '找不到 backend 資料夾，請在完整的專案裡執行'
[[ -f $backend/src/manage.py && -f $backend/poetry.lock ]] || die "$backend 不完整"


if [[ -z $web ]]; then
	[[ -f $WEB_UNIT ]] && web=1 || web=0
fi
repo=${backend%/*}
web_server=$repo/install/raspberry/web-server.mjs
if ((web)); then
	[[ -f $web_server && -f $repo/pnpm-lock.yaml && -f $repo/frontend/web/package.json && -d $repo/packages/ui ]] ||
		die "$repo 缺少網頁版的檔案，請在完整的專案裡執行"
fi

arch=$(dpkg --print-architecture 2>/dev/null) || die '只支援 Raspberry Pi OS、Debian 或 Ubuntu'
case $arch in
arm64) deno_target=aarch64-unknown-linux-gnu node_target=linux-arm64 ;;
amd64) deno_target=x86_64-unknown-linux-gnu node_target=linux-x64 ;;
*) die "不支援 $arch。Raspberry Pi 請改裝 64 位元的 Raspberry Pi OS" ;;
esac

for value in "$port" "$web_port"; do
	[[ -z $value || ($value =~ ^[0-9]{1,5}$ && $((10#$value)) -ge 1024 && $((10#$value)) -le 65535) ]] ||
		die '埠號要在 1024 到 65535 之間'
done
get_config() {
	[[ ! -f $CONFIG ]] || sed -n "s/^$1=//p" "$CONFIG"
}
if ((web)); then
	[[ -n $web_port ]] || web_port=$(get_config LITHIUM_WEB_PORT)
	web_port=${web_port:-3000}
	api_port=${port:-$(get_config LITHIUM_PORT)}
	[[ $web_port != "${api_port:-8000}" ]] || die "網頁版和後端不能都用 $web_port 埠，請用 --web-port 或 --port 換一個"
fi
[[ -z $bind || $bind =~ ^[0-9a-fA-F.:]+$ ]] || die "--bind 要填 IP 位址: $bind"
[[ -z $app_url || $app_url =~ ^https?://[][A-Za-z0-9.:-]+$ ]] ||
	die '--app-url 要像 http://192.168.1.10:3000，結尾不要有斜線'
for dir in "${media[@]}"; do
	[[ $dir == /* && -d $dir ]] || die "媒體資料夾要是存在的絕對路徑: $dir"
	[[ $dir != *[[:space:]%\"\\]* ]] || die "媒體資料夾的路徑不能有空白或 % \" \\: $dir"
done

free=$(df --output=avail -m /opt | tail -1)
need=$((web ? 3000 : 1500))
((free >= need)) || die "/opt 至少要有 $need MB 空間，目前剩 $free MB"
if ((web)); then
	memory=$(awk '/^(MemAvailable|SwapFree):/ { sum += $2 } END { print int(sum / 1024) }' /proc/meminfo)
	((memory >= 1000)) || warn "可用的記憶體加 swap 只有 $memory MB，建置網頁版可能失敗。失敗時請先加大 swap"
fi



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

if ((web)); then
	node=$APP/node
	if [[ $("$node/bin/node" --version 2>/dev/null) != "v$NODE_VERSION" ]]; then
		say "安裝 Node.js $NODE_VERSION"
		file=node-v$NODE_VERSION-$node_target.tar.gz
		url=https://nodejs.org/dist/v$NODE_VERSION
		install -d "$new/node"
		curl -fsSL --retry 3 -o "$new/$file" "$url/$file" &&
			curl -fsSL --retry 3 -o "$new/SHASUMS256.txt" "$url/SHASUMS256.txt" ||
			die 'Node.js 下載失敗'
		(cd "$new" && grep " $file\$" SHASUMS256.txt | sha256sum -c --status) || die 'Node.js 的檢查碼不符'
		tar -xzf "$new/$file" -C "$new/node" --strip-components=1 --no-same-owner

		rm -rf "$node"
		mv "$new/node" "$node"
		rm -f "$new/$file" "$new/SHASUMS256.txt"
	fi

	say '建置網頁版（Raspberry Pi 上需要幾分鐘）'

	build=$new/web-build
	install -d "$build/home" "$build/frontend" "$build/packages" "$new/web"
	cp "$repo/package.json" "$repo/pnpm-lock.yaml" "$repo/pnpm-workspace.yaml" "$build/"
	tar -C "$repo" --exclude=node_modules --exclude=.svelte-kit --exclude=build --exclude='.env*' \
		-cf - frontend/web packages/ui | tar -C "$build" --no-same-owner -xf -
	(
		cd "$build"
		unset XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_CONFIG_HOME
		export HOME=$build/home PATH=$node/bin:$PATH CI=true

		# Node 預設的記憶體上限跟著實體記憶體走，小台的機器會太低，加 swap 也沒用，所以直接指定
		{ [[ $(pnpm --version 2>/dev/null) == "$PNPM_VERSION" ]] ||
			npm install -g --prefix "$node" --no-fund --no-audit "pnpm@$PNPM_VERSION"; } &&
			pnpm install --frozen-lockfile --filter web... --reporter=append-only &&
			NODE_OPTIONS=--max-old-space-size=1024 pnpm --filter web build &&
			pnpm --filter web deploy --prod --legacy "$build/deploy"
	) >"$new/web-build.log" 2>&1 || {
		tail -n 40 "$new/web-build.log" >&2
		die '網頁版建置失敗，原因請看上面的紀錄。目前的服務沒有受到影響'
	}
	mv "$build/frontend/web/build" "$build/deploy/node_modules" "$build/deploy/package.json" "$new/web/"
	cp "$web_server" "$new/web/server.mjs"
	rm -rf "$build" "$new/web-build.log"
fi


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


if [[ ! -f $CONFIG ]]; then
	install -m 0640 -g "$SERVICE_USER" /dev/null "$CONFIG"
	cat >"$CONFIG" <<TEXT
# 修改後執行: sudo systemctl restart lithium
LITHIUM_BIND=0.0.0.0
LITHIUM_PORT=8000
# 網頁版放在別台機器時填它的網址，否則留空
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
set_config LITHIUM_WEB_PORT "$web_port"
port=$(get_config LITHIUM_PORT)
bind=$(get_config LITHIUM_BIND)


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

web_unit_backup=$(mktemp)
[[ -f $WEB_UNIT ]] && cp "$WEB_UNIT" "$web_unit_backup"
if ((web)); then
	cat >"$WEB_UNIT" <<TEXT
[Unit]
Description=Lithium Player web
After=network-online.target lithium.service
Wants=network-online.target lithium.service

[Service]
DynamicUser=yes
WorkingDirectory=$APP/current/web
EnvironmentFile=$CONFIG
# 網頁版不需要資料庫密碼
UnsetEnvironment=DATABASE_URL
Environment=NODE_ENV=production
ExecStart=$APP/node/bin/node server.mjs
Restart=on-failure
RestartSec=5
TimeoutStopSec=20

ProtectHome=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes

[Install]
WantedBy=multi-user.target
TEXT
fi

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


local_host=$bind
case $bind in 0.0.0.0) local_host=127.0.0.1 ;; ::) local_host='[::1]' ;; *:*) local_host="[$bind]" ;; esac

healthy() {
	for _ in {1..45}; do
		if curl -fsS -m 2 "$2" 2>/dev/null | grep -q pong; then
			sleep 1
			systemctl is-active -q "$1" && return
		fi
		sleep 1
	done
	return 1
}
start_all() {
	systemctl daemon-reload
	systemctl enable -q lithium.service
	systemctl restart lithium.service || true
	healthy lithium.service "http://$local_host:$port/ping" || return 1
	((web)) || return 0
	systemctl enable -q lithium-web.service
	systemctl restart lithium-web.service || true
	healthy lithium-web.service "http://$local_host:$web_port/api/ping" &&
		curl -fsS -m 20 -o /dev/null "http://$local_host:$web_port/login"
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
if ! start_all; then
	journalctl -u lithium.service -n 30 --no-pager >&2 || true
	((!web)) || journalctl -u lithium-web.service -n 30 --no-pager >&2 || true
	if [[ -n $old && -d $old ]]; then
		ln -sfn "$old" "$APP/current"
		cp "$unit_backup" "$UNIT"
		if [[ -s $web_unit_backup ]]; then
			cp "$web_unit_backup" "$WEB_UNIT"
		elif ((web)); then
			systemctl disable -q --now lithium-web.service || true
			rm -f "$WEB_UNIT"
		fi
		systemctl daemon-reload
		systemctl restart lithium.service || true
		[[ ! -s $web_unit_backup ]] || systemctl restart lithium-web.service || true
		rm -rf "$new"
		die '新版無法啟動，已換回舊版。原因請看上面的紀錄'
	fi
	((!web)) || systemctl disable -q --now lithium-web.service || true
	systemctl disable -q --now lithium.service || true
	die '服務無法啟動，原因請看上面的紀錄'
fi
if ((!web)) && [[ -f $WEB_UNIT ]]; then
	say '移除網頁版'
	systemctl disable -q --now lithium-web.service || true
	rm -f "$WEB_UNIT"
	rm -rf "$APP/node"
	systemctl daemon-reload
fi
rm -f "$unit_backup" "$web_unit_backup"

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
((!web)) || echo "  網頁版    http://$bind:$web_port（服務名稱 lithium-web）"
cat <<TEXT
  後端      http://$bind:$port
  狀態      systemctl status lithium
  紀錄      journalctl -u lithium -f
  設定      $CONFIG
  資料      $DATA/data
TEXT
