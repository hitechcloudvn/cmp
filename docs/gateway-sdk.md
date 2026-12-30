# Viết cổng thanh toán bằng JSON

Mỗi tệp trong `connectors/gateways` là một cổng. Xem `mollie.json` (gọi API rồi chuyển trang), `robokassa.json` (gửi biểu mẫu, có chữ ký), `wechat_pay.json` (mã QR).

Tiền chỉ được ghi nhận theo hai cách: `query` hỏi lại cổng bằng khoá của bạn, hoặc `callback` có chữ ký đúng. Tham số mà trình duyệt mang về không bao giờ đủ để ghi nhận.

| Trường | Ý nghĩa |
|---|---|
| `fields` | Ô cấu hình trong trang quản trị |
| `base`, `sandbox_base` | Địa chỉ API thật và thử |
| `headers`, `basic` | Tiêu đề hoặc xác thực Basic cho mọi bước |
| `start` | Các bước tạo giao dịch |
| `redirect`, `post`, `qr` | Chuyển trang, gửi biểu mẫu POST, hoặc hiện mã QR |
| `external_id` | Mã giao dịch phía cổng |
| `query` + `paid` | Hỏi lại và cách đọc trạng thái, số tiền, loại tiền |
| `callback` | Đọc và kiểm tra chữ ký thông báo từ cổng |
| `refund`, `refund_id` | Hoàn tiền |
| `exponent` | Số chữ số thập phân khi cổng nhận đơn vị nhỏ nhất |

Biến: `cfg.*`, `external_id`, `reference`, `response.*`, `vars.*` và

| `charge.*` | Nội dung |
|---|---|
| `code`, `num` | Mã khoản thanh toán, dạng chữ và dạng số |
| `amount`, `fixed` | Số tiền, dạng gọn và dạng đủ số lẻ |
| `currency`, `description`, `email`, `ip` | Thông tin khoản tiền |
| `return_url`, `cancel_url`, `notify_url` | Địa chỉ quay về và nhận thông báo |

`sign` tính chữ ký trước khi dựng thân, `sign_body` tính trên thân đã dựng. Mỗi mục có `name`, `alg`, `key`, `data`, `enc` (`hex`, `HEX`, `base64`).

Hệ thống đối chiếu số tiền và loại tiền trước khi ghi nhận, và mỗi `reference` chỉ được ghi một lần.
