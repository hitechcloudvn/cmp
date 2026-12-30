<p align="center"><img src="images/banner-vi.png" alt="HiTechCloud CMP"></p>

# Showcase: HiTechCloud CMP

[English](SHOWCASE.md) · **Tiếng Việt** · [Về README](../../README.vi.md)

Bán, tính tiền và vận hành dịch vụ hạ tầng ở một chỗ: máy ảo, hosting, tên miền, Kubernetes, AI.

Tải về: [PowerPoint](cmp-vi.pptx) · [PDF](cmp-vi.pdf)

## Vì sao gom vào một hệ thống

| Trước đây | Với dự án này |
| --- | --- |
| Tính tiền, cấp phát, hỗ trợ nằm ở ba công cụ khác nhau | Đơn hàng, dịch vụ, hoá đơn và phiếu hỗ trợ nằm chung một cơ sở dữ liệu |
| Thêm nhà cung cấp là phải viết mã rồi triển khai lại | Module và cổng thanh toán mới khai báo được bằng tệp JSON |
| Rời hệ thống tính tiền cũ nhiều rủi ro | Có đường chuyển từ HostBill, WHMCS và danh sách những gì còn thiếu |

## Làm được những gì

<img src="images/features-vi.png" alt="35 module cấp phát; 81 cổng thanh toán; Tên miền và DNS; Tính tiền; Bán mô hình AI; Ứng dụng">

## Hình ảnh thực tế

**Cổng khách hàng: cửa hàng với danh mục mẫu**

<img src="../../docs/presentation/images/shot-portal-store.png" alt="Cổng khách hàng: cửa hàng với danh mục mẫu">

**Một máy ảo mẫu dưới góc nhìn khách hàng**

<img src="../../docs/presentation/images/shot-portal-service.png" alt="Một máy ảo mẫu dưới góc nhìn khách hàng">

**Tổng quan quản trị, dữ liệu mẫu**

<img src="../../docs/presentation/images/shot-admin-home.png" alt="Tổng quan quản trị, dữ liệu mẫu">

**Dịch vụ đang chạy của khách hàng mẫu**

<img src="../../docs/presentation/images/shot-admin-services.png" alt="Dịch vụ đang chạy của khách hàng mẫu">

**Danh mục module, mỗi module ghi rõ trạng thái**

<img src="../../docs/presentation/images/shot-admin-modules.png" alt="Danh mục module, mỗi module ghi rõ trạng thái">

## Từ đơn hàng tới dịch vụ đang chạy

<img src="images/flow-vi.png" alt="Khách đặt hàng → Xác nhận tiền về → Tác vụ nền cấp phát → Khách tự quản lý → Gia hạn">

## Bố cục mã nguồn

| Thành phần | Nhiệm vụ |
| --- | --- |
| crates/server | API, tác vụ nền, tính tiền |
| crates/modules, connectors | Module hạ tầng, cổng thanh toán, nhà đăng ký |
| crates/agent | Agent chạy trên node KVM, Virtuozzo, Incus, WireGuard, proxy |
| crates/cli | Dòng lệnh hcmp |
| frontend | Cổng khách hàng và trang quản trị |
| apps | Ứng dụng Tauri và ứng dụng HarmonyOS |
| sdk | Thư viện gọi API cho TypeScript, Python, PHP, giấy phép MIT |

## Cài và chạy thử

1. Trỏ hai tên miền về một máy Ubuntu 24.04 hoặc Debian 13 mới cài
2. Giải nén gói phát hành rồi chạy cmpctl install như trên
3. Làm hết danh sách việc cần cài đặt ở trang chủ quản trị
4. Nối một máy chủ thử, thử từng thao tác trước khi mở bán

```bash
# server: Ubuntu 24.04 or Debian 13
sudo ./cmpctl install --portal my.example.com \
  --admin admin.example.com --email admin@example.com

# development: Rust, Node 22, PostgreSQL 16
export DATABASE_URL=postgres://cmp:cmp@localhost/cmp
export CMP_MASTER_KEY=$(openssl rand -hex 32)
cargo run -p htc-server -- seed --demo
cargo run -p htc-server -- serve
cd frontend && npm ci && npm run dev:portal
```

## Cần kiểm tra trước

- **Module chưa chạy với tài khoản thật.** Module viết theo tài liệu công khai và mới kiểm thử với máy chủ giả lập.
- **Chưa thay được hết HostBill.** Đối chiếu các module HostBill bạn đang bật với docs/coverage.md trước khi chuyển.
- **Bản HarmonyOS chưa dựng.** Mới có mã nguồn, chưa biên dịch và chưa chạy trên máy thật.
- **Lỗi từ máy chủ chỉ có tiếng Việt.** Giao diện có tiếng Việt và tiếng Anh; câu báo lỗi do máy chủ trả về mới có tiếng Việt.

## Xem trước bài giới thiệu

[<img src="images/deck-vi.png" alt="Xem trước bài giới thiệu">](cmp-vi.pdf)
