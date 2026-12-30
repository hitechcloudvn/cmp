<p align="center"><img src="docs/presentation/images/banner-vi.png" alt="HiTechCloud CMP: Bán, tính tiền và vận hành dịch vụ hạ tầng ở một chỗ: máy ảo, hosting, tên miền, Kubernetes, AI"></p>

# HiTechCloud CMP

[English](README.md) · **Tiếng Việt**

HiTechCloud CMP vừa là cửa hàng, vừa là hệ thống tính tiền và bảng điều khiển cho nhà cung cấp hosting, cloud. Khách tự mua và quản lý máy ảo, máy chủ vật lý, hosting, tên miền, Kubernetes, lưu trữ, mạng, bản quyền và mô hình AI. Nhân viên lo giá, hoá đơn, phiếu hỗ trợ và các node. Máy chủ viết bằng Rust, hai trang web tách riêng, mọi chức năng đều có REST API.

**Showcase**: [tính năng, luồng xử lý, thành phần](docs/presentation/SHOWCASE.vi.md) · **Bài giới thiệu**: [PowerPoint](docs/presentation/cmp-vi.pptx), [PDF](docs/presentation/cmp-vi.pdf)

<p align="center"><img src="docs/presentation/images/features-vi.png" alt="Làm được những gì: 35 module cấp phát; 81 cổng thanh toán; Tên miền và DNS; Tính tiền; Bán mô hình AI; Ứng dụng"></p>

<p align="center">
<img src="docs/presentation/images/shot-portal-store.png" width="32%" alt="Cổng khách hàng: cửa hàng với danh mục mẫu">
<img src="docs/presentation/images/shot-portal-service.png" width="32%" alt="Một máy ảo mẫu dưới góc nhìn khách hàng">
<img src="docs/presentation/images/shot-admin-home.png" width="32%" alt="Tổng quan quản trị, dữ liệu mẫu">
<img src="docs/presentation/images/shot-admin-services.png" width="32%" alt="Dịch vụ đang chạy của khách hàng mẫu">
<img src="docs/presentation/images/shot-admin-modules.png" width="32%" alt="Danh mục module, mỗi module ghi rõ trạng thái">
</p>

## Cách hoạt động

<p align="center"><img src="docs/presentation/images/flow-vi.png" alt="Khách đặt hàng → Xác nhận tiền về → Tác vụ nền cấp phát → Khách tự quản lý → Gia hạn"></p>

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

## Tài liệu dự án

[Giấy phép](LICENSE) · [Thông báo pháp lý](NOTICE) · [Chính sách bảo mật](SECURITY.md) · [Đóng góp](CONTRIBUTING.md) · [Quy tắc ứng xử](CODE_OF_CONDUCT.md) · [Hỗ trợ](SUPPORT.md) · [Nhật ký thay đổi](CHANGELOG.md)
