#!/usr/bin/env bash
# 启动镜像，确认能登录、网页文件齐全。用法：script/web/smoke_test.sh <镜像名>
set -euo pipefail

password=smoke-test-123
container=$(docker run -d -p 127.0.0.1::8080 -e BREEZE_PASSWORD="$password" "$1")
trap 'docker logs "$container"; docker rm -f "$container" > /dev/null' EXIT
base=http://$(docker port "$container" 8080)

curl -fsS --retry 30 --retry-all-errors --retry-delay 1 "$base/api/v1/health"
echo

curl -fsS "$base/" | grep -q flutter_bootstrap.js
for file in main.dart.wasm main.dart.mjs canvaskit/skwasm.wasm fonts/available; do
  curl -fsS --compressed -o /dev/null -w "$file %{size_download}\n" "$base/$file"
done

status=$(curl -s -o /dev/null -w '%{http_code}' "$base/api/v1/plugins")
[ "$status" = 401 ] || { echo "未登录时应返回 401，实际是 $status"; exit 1; }

cookies=$(mktemp)
curl -fsS -c "$cookies" -H 'Content-Type: application/json' \
  -d "{\"password\":\"$password\"}" -o /dev/null "$base/api/v1/auth/login"
curl -fsS -b "$cookies" -o /dev/null "$base/api/v1/plugins"
docker exec "$container" sh -c 'wget -q -O /dev/null "http://127.0.0.1:$BREEZE_PORT/api/v1/health"'
echo "启动检查通过"
