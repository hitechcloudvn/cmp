#!/usr/bin/env bash
# Đóng gói bản phát hành: deploy/package.sh <target rust> → out/hitechcloud-cmp-<bản>-<target>.tar.gz
set -euo pipefail
cd "$(dirname "$0")/.."; T=${1:-x86_64-unknown-linux-musl}; V=$(sed -n '/workspace.package/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
B=${CARGO_TARGET_DIR:-target}/$T/release; N=hitechcloud-cmp-$V-linux-${T%%-*}; O=out/$N; rm -rf "$O"; mkdir -p "$O"/{bin,web}
[ -x "$B/cmp-server" ] || cargo build --release --locked --target "$T" -p htc-server -p htc-agent -p htc-cli
cp "$B"/{cmp-server,htc-agent,hcmp} "$O/bin/"; cp -r connectors sdk docs "$O/"; for a in portal admin; do cp -r frontend/$a/dist "$O/web/$a"; done
cp -r deploy/{cmpctl,install-agent.sh,Caddyfile,systemd} "$O/"; cp README.md CHANGELOG.md LICENSE NOTICE "$O/"; echo "$V" > "$O/VERSION"
tar czf "$O.tar.gz" -C out --owner=0 --group=0 "$N"; ( cd out && sha256sum "$N.tar.gz" > "$N.tar.gz.sha256" ); ls -la "$O.tar.gz"
