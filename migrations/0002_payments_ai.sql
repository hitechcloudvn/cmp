-- Số thứ tự khoản trả (cho cổng chỉ nhận mã đơn dạng số) và mốc hỏi lại gần nhất.
ALTER TABLE payments ADD COLUMN num bigserial UNIQUE, ADD COLUMN checked_at timestamptz;
