-- Số thứ tự khoản trả (cho cổng chỉ nhận mã đơn dạng số) và mốc hỏi lại gần nhất.
ALTER TABLE payments ADD COLUMN num bigserial UNIQUE, ADD COLUMN checked_at timestamptz;

-- Bán mô hình AI: nhiều nhà cung cấp cho một mô hình, giá vốn, token đệm, gói token.
ALTER TABLE ai_providers
  ADD COLUMN formats text[] NOT NULL DEFAULT '{chat}' CHECK (formats <@ '{chat,messages,embeddings}'),
  ADD COLUMN auth text NOT NULL DEFAULT 'bearer' CHECK (auth IN ('bearer','x-api-key')),
  ADD COLUMN down_until timestamptz;
ALTER TABLE ai_models
  ADD COLUMN label text, ADD COLUMN description text, ADD COLUMN context_tokens int,
  -- Trống: token đọc từ bộ đệm tính như token vào.
  ADD COLUMN price_cached numeric(20,6) CHECK (price_cached >= 0),
  ADD COLUMN cost_in numeric(20,6) NOT NULL DEFAULT 0 CHECK (cost_in >= 0), ADD COLUMN cost_cached numeric(20,6) CHECK (cost_cached >= 0), ADD COLUMN cost_out numeric(20,6) NOT NULL DEFAULT 0 CHECK (cost_out >= 0),
  -- Một token vào/ra trừ bao nhiêu token của gói.
  ADD COLUMN weight_in numeric(10,4) NOT NULL DEFAULT 1 CHECK (weight_in >= 0), ADD COLUMN weight_cached numeric(10,4) NOT NULL DEFAULT 0.1 CHECK (weight_cached >= 0), ADD COLUMN weight_out numeric(10,4) NOT NULL DEFAULT 1 CHECK (weight_out >= 0),
  ADD COLUMN pay_as_you_go boolean NOT NULL DEFAULT true, ADD COLUMN sort int NOT NULL DEFAULT 0;
-- Đường dự phòng: thử theo thứ tự khi nhà cung cấp chính lỗi.
CREATE TABLE ai_routes (id bigserial PRIMARY KEY, model_id bigint NOT NULL REFERENCES ai_models(id) ON DELETE CASCADE, provider_id bigint NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE, upstream text NOT NULL, priority int NOT NULL DEFAULT 10,
  cost_in numeric(20,6) NOT NULL DEFAULT 0 CHECK (cost_in >= 0), cost_cached numeric(20,6) CHECK (cost_cached >= 0), cost_out numeric(20,6) NOT NULL DEFAULT 0 CHECK (cost_out >= 0), enabled boolean NOT NULL DEFAULT true, UNIQUE (model_id, provider_id, upstream));
ALTER TABLE ai_keys
  ADD COLUMN source text NOT NULL DEFAULT 'auto' CHECK (source IN ('auto','plan','wallet')),
  ADD COLUMN models text[] NOT NULL DEFAULT '{}', ADD COLUMN ip_allow text[] NOT NULL DEFAULT '{}', ADD COLUMN expires_at timestamptz,
  ADD COLUMN daily_limit numeric(20,6), ADD COLUMN monthly_tokens bigint, ADD COLUMN rpm int;
ALTER TABLE ai_usage
  ADD COLUMN cached bigint NOT NULL DEFAULT 0, ADD COLUMN credits numeric(20,4) NOT NULL DEFAULT 0, ADD COLUMN service_id bigint REFERENCES services(id) ON DELETE SET NULL,
  ADD COLUMN upstream_cost numeric(20,6) NOT NULL DEFAULT 0, ADD COLUMN provider_id bigint REFERENCES ai_providers(id) ON DELETE SET NULL,
  ADD COLUMN latency_ms int, ADD COLUMN status int NOT NULL DEFAULT 200, ADD COLUMN format text NOT NULL DEFAULT 'chat';
CREATE INDEX ai_usage_client ON ai_usage (client_id, created_at DESC);
CREATE INDEX ai_usage_service ON ai_usage (service_id, created_at) WHERE service_id IS NOT NULL;
CREATE INDEX ai_usage_key ON ai_usage (key_id, created_at);
ALTER TABLE ai_holds ADD COLUMN service_id bigint REFERENCES services(id) ON DELETE CASCADE, ADD COLUMN credits numeric(20,4) NOT NULL DEFAULT 0;
ALTER TABLE resellers ADD COLUMN ai_markup_percent numeric(6,2) NOT NULL DEFAULT 0 CHECK (ai_markup_percent BETWEEN 0 AND 500);
