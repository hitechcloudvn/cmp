# Bán mô hình AI

1. **AI, Nhà cung cấp**: nhập địa chỉ và khoá của nơi bạn mua. Nhận định dạng OpenAI (`/chat/completions`, `/embeddings`) và Anthropic (`/messages`).
2. Mở nhà cung cấp, bấm **Lấy danh sách mô hình**, chọn mô hình và mức lãi. Mô hình mới thêm ở trạng thái tắt để bạn kiểm tra giá.
3. **AI, Đường dự phòng**: thêm nơi thứ hai cho cùng tên bán. Khi nơi đầu lỗi hoặc quá tải, yêu cầu chuyển sang nơi kế tiếp trước khi có chữ đầu tiên trả về.

## Cách tính tiền

| Cách | Thiết lập |
|---|---|
| Trả theo lượng dùng | Giá cho 1 triệu token vào, đọc bộ đệm và ra, trừ thẳng vào ví |
| Gói token | Sản phẩm dùng module **Gói token AI**: số token mỗi kỳ, đặt lại theo ngày hoặc tháng, hoặc dùng tới khi hết |
| Kết hợp | Dùng gói trước, hết gói thì trừ ví; tắt được theo từng gói và từng khoá |

Hệ số gói cho phép mô hình đắt trừ gói nhanh hơn: hệ số ra bằng 4 nghĩa là một token trả lời trừ bốn token của gói. Gói cũng giới hạn được số token trong mỗi vài giờ để tránh dùng dồn.

Khách đặt cho từng khoá: mức trừ ví tối đa theo ngày và tháng, số token, số yêu cầu mỗi phút, danh sách mô hình.

## Khách gọi thế nào

```bash
curl https://my.example.com/v1/chat/completions -H "Authorization: Bearer sk-htc-..." -H "Content-Type: application/json" -d '{"model":"TEN_MO_HINH","messages":[{"role":"user","content":"Xin chào"}]}'
```

Thư viện `openai` đặt `base_url` là `https://my.example.com/v1`; thư viện `anthropic` đặt là `https://my.example.com`. Nội dung tin nhắn không được lưu, chỉ lưu số token, thời gian và tiền.

Trước khi mở bán, hãy đọc điều khoản của nhà cung cấp: nhiều nơi không cho bán lại hoặc yêu cầu thoả thuận riêng.
