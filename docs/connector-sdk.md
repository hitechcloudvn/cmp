# Viết module bằng JSON

Một tệp JSON trong thư mục `connectors` là một module. Không cần dựng lại máy chủ; khởi động lại là nhận. Tệp sai được báo ở **Danh mục module**. Xem `connectors/hetzner.json` để có ví dụ đầy đủ.

```json
{
  "sdk": 1,
  "meta": { "id": "vidu", "name": "Ví dụ", "category": "vm", "description": "",
    "server_fields": [], "product_fields": [{ "key": "plan", "label": "Gói", "type": "text", "required": true }],
    "client_ops": ["start", "stop", "reboot"] },
  "base_url": "https://api.example.com/v1",
  "headers": { "Authorization": "Bearer {{server.secret}}" },
  "error_path": ["error.message"],
  "ops": {
    "test": [{ "path": "/account" }],
    "create": [{ "method": "POST", "path": "/servers", "json": { "name": "htc-{{service.id}}", "plan": "{{config.plan}}" },
      "result": { "data": { "remote_id": "{{response.id}}" }, "ips": ["{{response.ip}}"], "power": "running" } }],
    "terminate": [{ "method": "DELETE", "path": "/servers/{{data.remote_id}}", "ignore_not_found": true }]
  }
}
```

| Biến | Nội dung |
|---|---|
| `server.*` | Máy chủ đã khai: `host`, `username`, `secret` và các trường trong `server_fields` |
| `config.*` | Cấu hình sản phẩm đã trộn với lựa chọn của khách |
| `service.*` | Dịch vụ: `id`, `hostname`, `domain`, `username`, `password` |
| `data.*` | Giá trị do lần gọi trước lưu lại |
| `args.*` | Tham số của thao tác |
| `response.*`, `vars.*` | Phản hồi của bước hiện tại, giá trị `capture` từ bước trước |

Mỗi thao tác là chuỗi bước HTTP. Một bước nhận `method`, `path`, `query`, `headers`, một trong `json`, `form`, `body`; `when` (ra rỗng thì bỏ qua bước), `success`, `capture`, `until` (lặp tới khi đúng, tối đa 5 phút), `ignore_not_found`, `result`.

`form` ở cấp cao nhất trộn vào mọi bước. `format` là `json`, `xml` hoặc `text`.

Thao tác thường dùng: `test`, `create`, `suspend`, `unsuspend`, `terminate`, `change_package`, `start`, `stop`, `reboot`, `reinstall`, `change_password`, `console`, `sso`, `usage`, `status`, `list`, `plans`, `templates`, `snapshot_create`, `backup_create`.

Lưu ý: `create` phải chạy lại được. Tác vụ có thể bị chạy lần hai sau khi mất kết nối, nên đặt tên theo `service.id` để nhà cung cấp từ chối bản trùng.
