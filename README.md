# HiTechCloud CMP

Nền tảng bán và vận hành dịch vụ hạ tầng: máy ảo, máy chủ vật lý, hosting, tên miền, Kubernetes, lưu trữ, mạng, bản quyền và mô hình AI. Máy chủ viết bằng Rust, giao diện web tách riêng, có ứng dụng cho máy tính và điện thoại, mọi chức năng đều có REST API.

| Thành phần | Thư mục |
|---|---|
| API, tác vụ nền, tính tiền | `crates/server` |
| Module hạ tầng, cổng thanh toán, nhà đăng ký | `crates/modules`, `connectors` |
| Agent chạy trên node (KVM, Virtuozzo, Incus, WireGuard, proxy) | `crates/agent` |
| Dòng lệnh `hcmp` | `crates/cli` |
| Cổng khách hàng và trang quản trị | `frontend` |
| Ứng dụng Windows, macOS, Linux, Android, iOS | `apps/tauri` |
| Ứng dụng HarmonyOS | `apps/harmony` |
| Thư viện gọi API cho TypeScript, Python, PHP | `sdk` |
| Bộ cài | `deploy` |

## Cài đặt

Tải gói phát hành, giải nén rồi chạy trên Ubuntu 24.04 hoặc Debian 13. Trỏ sẵn hai tên miền về máy.

```bash
sudo ./cmpctl install --portal my.example.com --admin admin.example.com --email admin@example.com
```

Dùng Docker, cập nhật, sao lưu, thêm node: xem [docs/install.md](docs/install.md).

## Chạy khi phát triển

Cần Rust, Node 22 và PostgreSQL 16.

```bash
export DATABASE_URL=postgres://cmp:cmp@localhost/cmp CMP_MASTER_KEY=$(openssl rand -hex 32)
```

```bash
cargo run -p htc-server -- seed --demo
```

```bash
cargo run -p htc-server -- serve
```

```bash
cd frontend && npm ci && npm run dev:portal
```

Kiểm thử: `cargo test --workspace` và `cd frontend && npm test && npm run check`.

## Tài liệu

- [Cài đặt và vận hành](docs/install.md)
- [REST API](docs/api.md)
- [Bán mô hình AI](docs/ai.md)
- [Ứng dụng](docs/apps.md)
- [Chuyển từ HostBill, WHMCS](docs/migration.md)
- [Viết module mới bằng JSON](docs/connector-sdk.md)
- [Viết cổng thanh toán bằng JSON](docs/gateway-sdk.md)
- [Đã có gì, còn thiếu gì](docs/coverage.md)
