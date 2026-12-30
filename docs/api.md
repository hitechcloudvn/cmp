# REST API

Tài liệu đầy đủ nằm ngay trên hệ thống: trang **REST API** ở cổng khách (`/developers`) và trang quản trị. Bản máy đọc: `GET /api/openapi.json`.

## Xác thực

```
Authorization: Bearer cmpk_...
```

Khách tạo khoá ở **Tài khoản, Khoá API**; nhân viên tạo ở **Tài khoản** của trang quản trị. Khoá chỉ có quyền được chọn, có thể đặt hạn và giới hạn IP. Khoá gọi mô hình AI là loại riêng (`sk-htc-...`), xem [ai.md](ai.md).

## Lỗi

```json
{ "error": { "code": "not_found", "message": "không có dữ liệu này" } }
```

Lập trình theo `code` và mã HTTP. `message` là câu tiếng Việt để hiển thị và có thể đổi.

| HTTP | Nghĩa |
|---|---|
| 400, 422 | Dữ liệu gửi lên chưa đúng |
| 401 | Thiếu khoá, khoá sai hoặc hết hạn |
| 403 | Khoá không có quyền này |
| 404 | Không có, hoặc không thuộc tài khoản của bạn |
| 409 | Yêu cầu cùng `Idempotency-Key` còn đang chạy |
| 429 | Gọi quá nhanh, chờ `retry-after` giây |

## Gửi lại an toàn

Lệnh POST nhận `Idempotency-Key` (tối đa 24 giờ). Gửi lại cùng khoá và cùng nội dung thì nhận kết quả của lần đầu, kèm tiêu đề `idempotent-replayed: true`. Cùng khoá mà khác nội dung thì nhận 422.

Hãy lấy khoá từ mã giao dịch của bạn, ví dụ `don-hang-1234`, để chương trình chạy lại cũng không đặt hai đơn.

## Việc lâu

Thao tác với hạ tầng trả về mã tác vụ rồi chạy nền. Hỏi lại dịch vụ, hoặc đăng ký webhook để được báo.

## Webhook

Đăng ký ở **Tài khoản, Webhook** hoặc `POST /api/client/webhooks`. Mỗi lượt gửi có:

| Tiêu đề | Nội dung |
|---|---|
| `X-CMP-Delivery` | Mã lượt gửi, dùng để bỏ lượt trùng |
| `X-CMP-Timestamp` | Giây Unix lúc gửi |
| `X-CMP-Signature` | HMAC-SHA256 dạng hex của `timestamp + "." + thân` |

Trả mã 2xx là đã nhận. Mã khác thì gửi lại tối đa 8 lần, thưa dần.

## Thư viện

```python
from hcmp import Hcmp, verify_webhook
c = Hcmp("https://my.example.com", "cmpk_...")
for s in c.get("/api/client/services"):
    print(s["name"], s["status"])
```

```ts
import { Hcmp } from './hcmp.ts'
const c = new Hcmp({ url: 'https://my.example.com', key: process.env.HCMP_KEY! })
await c.post('/api/client/wallet/topup', { amount: 500000 }, 'nap-2027-01')
```

```php
require 'Hcmp.php';
$ok = Hcmp::verifyWebhook($secret, $_SERVER['HTTP_X_CMP_TIMESTAMP'], file_get_contents('php://input'), $_SERVER['HTTP_X_CMP_SIGNATURE']);
```

Ba thư viện là một tệp trong thư mục `sdk`, không cần cài thêm gì. Dòng lệnh: `hcmp login https://my.example.com`, rồi `hcmp --help`. Trợ lý AI nối qua MCP tại `/mcp` bằng cùng khoá API.
