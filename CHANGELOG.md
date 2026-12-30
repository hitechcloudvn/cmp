# Nhật ký thay đổi

## 0.2.2 (30/12/2026)

- Thêm giấy phép PolyForm Noncommercial 1.0.0: cấm dùng thương mại và bán lại. Riêng thư viện trong `sdk/` theo giấy phép MIT.
- Bảo mật: nâng thư viện SSH `russh` từ 0.54 lên 0.67, vá các lỗ hổng làm máy chủ có thể bị treo hoặc hết bộ nhớ khi trợ lý AI chạy lệnh trên máy ảo có máy SSH độc hại.

## 0.2.1 (30/12/2026)

- Sửa ứng dụng macOS có thể báo "bị hỏng" khi mở trên máy Apple Silicon: cả gói nay có chữ ký tạm. Chưa công chứng, nên lần đầu mở vẫn phải bấm **Vẫn mở**.
- Trang phát hành không còn kèm nhầm công cụ dựng AppImage.

Máy chủ và các ứng dụng khác không đổi tính năng so với 0.2.0.

## 0.2.0 (30/12/2026)

Bản dùng thử đầu tiên. Module, cổng thanh toán và nhà cung cấp AI mới kiểm thử với máy chủ giả lập; hãy chạy thử với tài khoản thật trước khi nhận tiền của khách.

**REST API**
- Tài liệu OpenAPI 3.1 sinh từ máy chủ đang chạy, có trang gọi thử và ví dụ cURL, JavaScript, Python, PHP.
- `Idempotency-Key` cho lệnh POST, giới hạn tốc độ theo khoá, thư viện TypeScript, Python, PHP.
- Khách tự đăng ký webhook có chữ ký, xem lượt gửi và gửi lại.

**Tính năng**
- Giám sát website và cổng TCP, báo tin khi hỏng.
- Khách nhận thông báo qua Telegram.
- Trang điều khoản, quyền riêng tư, hoàn tiền, SLA soạn ngay trong quản trị.
- Danh sách việc cần làm sau khi cài.
- Giảm giá riêng cho từng dịch vụ, có thời hạn.
- Tự cấp chứng chỉ cho tên miền riêng của đại lý.
- Chế độ demo chỉ xem.
- Giao diện tiếng Việt và tiếng Anh.

**Bán AI**
- Gói token theo tháng hoặc dùng tới khi hết, trả theo lượng dùng, hoặc kết hợp.
- API tương thích OpenAI và Anthropic, tự chuyển nhà cung cấp khi lỗi, báo cáo lãi lỗ.

**Thanh toán**
- 81 cổng, trong đó 72 cổng khai báo bằng JSON.

**Ứng dụng**
- Windows, macOS, Linux, Android, iOS và mã nguồn cho HarmonyOS. Quét mã QR để nối, khoá bằng vân tay hoặc khuôn mặt.

**Vận hành**
- `cmpctl` cài đặt, cập nhật, sao lưu, khôi phục; tự quay lại bản cũ khi cập nhật hỏng.
- Docker Compose, đơn vị systemd, bộ cài agent.
