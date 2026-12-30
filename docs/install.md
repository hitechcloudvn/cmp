# Cài đặt và vận hành

## Một máy

Yêu cầu: Ubuntu 24.04 hoặc Debian 13, 2 vCPU, 4 GB RAM, hai tên miền đã trỏ về máy, cổng 80 và 443 mở.

```bash
sudo ./cmpctl install --portal my.example.com --admin admin.example.com --email admin@example.com
```

Lệnh này cài PostgreSQL và Caddy, sinh khoá, nạp danh mục dịch vụ, tạo tài khoản quản trị (in mật khẩu ra một lần) và bật sao lưu hằng đêm. Cấu hình Caddy cũ, nếu có, được chép sang `/etc/caddy/Caddyfile.truoc-cmp`.

Cất tệp `/etc/hitechcloud-cmp/env` ở nơi khác. `CMP_MASTER_KEY` mã hoá mọi bí mật trong cơ sở dữ liệu; mất khoá thì bản sao lưu vẫn khôi phục được nhưng phải nhập lại mật khẩu máy chủ và khoá cổng thanh toán.

Sau khi đăng nhập, trang Tổng quan liệt kê các việc cần làm tiếp: công ty, email, thuế, cổng thanh toán, máy chủ.

## Vận hành

| Việc | Lệnh |
|---|---|
| Cập nhật | `sudo cmpctl update hitechcloud-cmp-X-linux-x86_64.tar.gz` |
| Sao lưu ngay | `sudo cmpctl backup` |
| Khôi phục | `sudo cmpctl restore /var/backups/hitechcloud-cmp/<tệp>.dump` |
| Trạng thái | `sudo cmpctl status` |
| Nhật ký | `journalctl -u cmp-server -f` |

`update` sao lưu trước, rồi chờ bản mới trả lời trong 30 giây. Không được thì quay lại bản cũ và dữ liệu lúc trước khi cập nhật.

Sao lưu nằm cùng máy. Hãy chép `/var/backups/hitechcloud-cmp` sang nơi khác.

## Docker

```bash
cp deploy/.env.example deploy/.env
```

Điền `deploy/.env`, sau đó:

```bash
docker compose -f deploy/docker-compose.yml up -d --build
```

```bash
docker compose -f deploy/docker-compose.yml exec api cmp-server create-admin --email admin@example.com
```

## Nhiều máy chủ API

Chạy thêm tiến trình trỏ cùng cơ sở dữ liệu và cùng `CMP_MASTER_KEY`. Tác vụ nền dùng khoá trong PostgreSQL nên chạy nhiều tiến trình không bị trùng. Đặt `CMP_NO_WORKER=true` cho máy chỉ phục vụ API. Giới hạn tốc độ tính riêng trên từng tiến trình.

## Thêm node

Chép `bin/htc-agent`, `install-agent.sh` và `systemd/` sang node:

```bash
sudo ./install-agent.sh --name node1.example.com --drivers kvm
```

`--drivers` nhận `kvm`, `virtuozzo`, `incus`, `wireguard`, `proxy`, cách nhau bằng dấu phẩy. Chỉ mở cổng 9443 cho IP của máy CMP.

## Biến môi trường

| Tên | Ý nghĩa | Mặc định |
|---|---|---|
| `DATABASE_URL` | PostgreSQL | bắt buộc |
| `CMP_MASTER_KEY` | Khoá mã hoá bí mật | bắt buộc |
| `CMP_BIND` | Địa chỉ lắng nghe | `127.0.0.1:8088` |
| `CMP_API_URL`, `CMP_PORTAL_URL`, `CMP_ADMIN_URL` | Địa chỉ công khai | localhost |
| `CMP_CONNECTORS` | Thư mục module JSON, cách nhau bằng dấu phẩy | `connectors` |
| `CMP_TRUSTED_PROXIES` | Số proxy phía trước | `0` |
| `CMP_NO_WORKER` | Không chạy tác vụ nền | `false` |
| `CMP_RATE_PER_MINUTE` | Yêu cầu mỗi phút cho mỗi phiên hoặc khoá | `600` |
| `CMP_DEMO` | Chặn mọi thao tác ghi | `false` |

Module JSON tự viết đặt trong `/etc/hitechcloud-cmp/connectors` để không mất khi cập nhật.
