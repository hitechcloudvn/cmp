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

## Giấy phép

Thư viện gọi API trong `sdk/` dùng [giấy phép MIT](sdk/LICENSE): ai cũng được dùng, kể cả thương mại. Toàn bộ phần còn lại theo [PolyForm Noncommercial 1.0.0](LICENSE). PolyForm Noncommercial không phải giấy phép mã nguồn mở:

- **Được:** xem, chạy thử, sửa và chia sẻ cho mục đích phi thương mại, như học tập, nghiên cứu, dùng cá nhân; trường học, tổ chức từ thiện và cơ quan nhà nước cũng được dùng.
- **Không được:** dùng cho hoạt động kinh doanh, bán, bán lại, hoặc cung cấp thành dịch vụ có thu tiền.

Muốn dùng thương mại, hãy liên hệ HiTechCloud để có giấy phép riêng. Phần tóm tắt này chỉ để dễ đọc; nội dung trong tệp `LICENSE` mới có hiệu lực.

Thư viện của bên thứ ba giữ giấy phép riêng của chúng.
