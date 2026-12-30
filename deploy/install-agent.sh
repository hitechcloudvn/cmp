#!/usr/bin/env bash
# Cài HiTechCloud Agent trên một node. Chạy bằng root, cùng thư mục với tệp htc-agent.
#   ./install-agent.sh --name node1.example.com [--drivers kvm,wireguard,proxy] [--data /var/lib/htc-agent]
set -euo pipefail
name='' drivers=kvm data=/var/lib/htc-agent
while [ $# -gt 0 ]; do case $1 in --name) name=$2;; --drivers) drivers=$2;; --data) data=$2;; *) echo "không hiểu $1" >&2; exit 1;; esac; shift 2; done
[ "$(id -u)" = 0 ] && [ -n "$name" ] || { echo "cần root và --name <tên hoặc IP của node>" >&2; exit 1; }
[[ $name =~ ^[A-Za-z0-9.:-]+$ ]] || { echo "tên node không hợp lệ" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd); bin=$here/htc-agent; [ -x "$bin" ] || bin=$here/bin/htc-agent
pk=(openssl curl nftables iproute2)
[[ ,$drivers, == *,kvm,* ]] && pk+=(qemu-system-x86 qemu-utils libvirt-daemon-system libvirt-clients xorriso ovmf)
[[ ,$drivers, == *,wireguard,* ]] && pk+=(wireguard-tools)
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "${pk[@]}" >/dev/null
if [[ ,$drivers, == *,proxy,* ]] && ! command -v 3proxy >/dev/null; then echo "Cần cài thêm 3proxy từ https://3proxy.ru rồi chạy lại." >&2; exit 1; fi
install -m 755 "$bin" /usr/local/bin/htc-agent; install -d -m 700 /etc/htc-agent "$data"
san=DNS:$name; [[ $name =~ ^[0-9.]+$ || $name == *:* ]] && san=IP:$name
[ -f /etc/htc-agent/key.pem ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 3650 -subj "/CN=$name" -addext "subjectAltName=$san" -keyout /etc/htc-agent/key.pem -out /etc/htc-agent/cert.pem 2>/dev/null
[ -f /etc/htc-agent/env ] || ( umask 077; printf 'HTC_AGENT_SECRET=%s\nHTC_AGENT_DRIVERS=%s\nHTC_AGENT_DATA=%s\n' "$(openssl rand -hex 32)" "$drivers" "$data" > /etc/htc-agent/env )
cp "$here"/systemd/htc-agent.service /etc/systemd/system/; [[ ,$drivers, == *,proxy,* ]] && cp "$here"/systemd/htc-3proxy.service /etc/systemd/system/
sed -i "s#/var/lib/htc-agent/3proxy.cfg#$data/3proxy.cfg#g" /etc/systemd/system/htc-3proxy.service 2>/dev/null || true
systemctl daemon-reload; systemctl enable --now htc-agent; [[ ,$drivers, == *,proxy,* ]] && systemctl enable htc-3proxy
echo; echo "Thêm máy chủ trong trang quản trị với các giá trị sau:"
echo "  Địa chỉ: $name, cổng 9443"; echo "  Mật khẩu/khoá: xem dòng HTC_AGENT_SECRET trong /etc/htc-agent/env"
echo "  Chứng chỉ CA (PEM): nội dung /etc/htc-agent/cert.pem"
echo "Chỉ mở cổng 9443 cho IP của máy CMP."
