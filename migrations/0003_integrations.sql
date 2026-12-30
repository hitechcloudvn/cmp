-- Webhook của khách hàng: chỉ nhận sự kiện của chính họ. NULL là webhook của nhà cung cấp.
ALTER TABLE webhooks ADD COLUMN client_id bigint REFERENCES clients(id) ON DELETE CASCADE, ADD COLUMN name text NOT NULL DEFAULT '';
CREATE INDEX webhooks_client ON webhooks (client_id);
-- Khách nhận cảnh báo qua Telegram.
ALTER TABLE clients ADD COLUMN telegram_chat_id text;
-- Giảm giá riêng cho từng dịch vụ, áp dụng khi gia hạn và khi trừ tiền theo giờ.
ALTER TABLE services ADD COLUMN discount_percent numeric(6,2) NOT NULL DEFAULT 0 CHECK (discount_percent BETWEEN 0 AND 100), ADD COLUMN discount_until timestamptz;
-- Giám sát website và cổng dịch vụ.
CREATE TABLE monitors (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, name text NOT NULL, kind text NOT NULL CHECK (kind IN ('http','tcp')), target text NOT NULL,
  keyword text NOT NULL DEFAULT '', interval_min int NOT NULL DEFAULT 5 CHECK (interval_min BETWEEN 1 AND 1440), enabled boolean NOT NULL DEFAULT true, status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','up','down')),
  fails int NOT NULL DEFAULT 0, latency_ms int, note text NOT NULL DEFAULT '', changed_at timestamptz, last_check_at timestamptz, next_check_at timestamptz NOT NULL DEFAULT now(), created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX monitors_due ON monitors (next_check_at) WHERE enabled;
CREATE INDEX monitors_client ON monitors (client_id);
CREATE TABLE monitor_checks (monitor_id bigint NOT NULL REFERENCES monitors(id) ON DELETE CASCADE, at timestamptz NOT NULL DEFAULT now(), ok boolean NOT NULL, latency_ms int, PRIMARY KEY (monitor_id, at));
-- Kết quả của yêu cầu có Idempotency-Key, giữ 24 giờ. status NULL: đang xử lý.
CREATE TABLE idempotency (key text PRIMARY KEY, body_hash text NOT NULL, status int, response_enc text, created_at timestamptz NOT NULL DEFAULT now());
