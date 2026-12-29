-- HiTechCloud CMP: lược đồ khởi tạo.
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TABLE settings (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE currencies (
  code text PRIMARY KEY, name text NOT NULL, rate numeric(24,10) NOT NULL DEFAULT 1 CHECK (rate > 0),
  decimals int NOT NULL DEFAULT 2 CHECK (decimals BETWEEN 0 AND 6), prefix text NOT NULL DEFAULT '', suffix text NOT NULL DEFAULT '',
  is_default boolean NOT NULL DEFAULT false, enabled boolean NOT NULL DEFAULT true);
CREATE UNIQUE INDEX one_default_currency ON currencies (is_default) WHERE is_default;

CREATE TABLE roles (id bigserial PRIMARY KEY, name text NOT NULL UNIQUE, permissions text[] NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE staff (
  id bigserial PRIMARY KEY, email text NOT NULL, name text NOT NULL, password_hash text NOT NULL, role_id bigint NOT NULL REFERENCES roles(id),
  reseller_id bigint, totp_secret_enc text, totp_enabled boolean NOT NULL DEFAULT false, active boolean NOT NULL DEFAULT true, last_login_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE UNIQUE INDEX staff_email ON staff (lower(email));

CREATE TABLE client_groups (id bigserial PRIMARY KEY, name text NOT NULL, discount_percent numeric(5,2) NOT NULL DEFAULT 0 CHECK (discount_percent BETWEEN 0 AND 100),
  tax_exempt boolean NOT NULL DEFAULT false, no_suspend boolean NOT NULL DEFAULT false, color text, created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE clients (
  id bigserial PRIMARY KEY, reseller_id bigint, group_id bigint REFERENCES client_groups(id) ON DELETE SET NULL,
  email text NOT NULL, password_hash text NOT NULL, first_name text NOT NULL DEFAULT '', last_name text NOT NULL DEFAULT '',
  company text, tax_id text, phone text, address text, city text, state text, country text NOT NULL DEFAULT 'VN', postcode text,
  currency text NOT NULL DEFAULT 'VND' REFERENCES currencies(code), language text NOT NULL DEFAULT 'vi',
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','inactive','closed','fraud')),
  email_verified_at timestamptz, totp_secret_enc text, totp_enabled boolean NOT NULL DEFAULT false,
  referred_by bigint, auto_topup jsonb NOT NULL DEFAULT '{}', quotas jsonb NOT NULL DEFAULT '{}', custom jsonb NOT NULL DEFAULT '{}', notes text,
  marketing_opt_in boolean NOT NULL DEFAULT false, last_login_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE UNIQUE INDEX clients_email ON clients (coalesce(reseller_id,0), lower(email));

CREATE TABLE client_contacts (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, email text NOT NULL, name text NOT NULL,
  phone text, password_hash text, permissions text[] NOT NULL DEFAULT '{}', active boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE UNIQUE INDEX contacts_email ON client_contacts (lower(email));

CREATE TABLE resellers (
  id bigserial PRIMARY KEY, client_id bigint NOT NULL UNIQUE REFERENCES clients(id), name text NOT NULL, domain text UNIQUE, logo_url text, primary_color text NOT NULL DEFAULT '#0b5fff',
  support_email text, discount_percent numeric(5,2) NOT NULL DEFAULT 0 CHECK (discount_percent BETWEEN 0 AND 100), allow_negative boolean NOT NULL DEFAULT false,
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','suspended')), created_at timestamptz NOT NULL DEFAULT now());
ALTER TABLE clients ADD FOREIGN KEY (reseller_id) REFERENCES resellers(id);
ALTER TABLE staff ADD FOREIGN KEY (reseller_id) REFERENCES resellers(id);

CREATE TABLE sessions (token_hash text PRIMARY KEY, kind text NOT NULL CHECK (kind IN ('staff','client')), subject_id bigint NOT NULL, contact_id bigint,
  impersonator_id bigint, ip text, user_agent text, created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL);
CREATE TABLE api_keys (id bigserial PRIMARY KEY, kind text NOT NULL CHECK (kind IN ('staff','client')), subject_id bigint NOT NULL, name text NOT NULL, prefix text NOT NULL,
  key_hash text NOT NULL UNIQUE, scopes text[] NOT NULL DEFAULT '{}', ip_allow text[] NOT NULL DEFAULT '{}', expires_at timestamptz, last_used_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE identities (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, provider text NOT NULL, subject text NOT NULL, created_at timestamptz NOT NULL DEFAULT now(), UNIQUE (provider, subject, client_id));
CREATE TABLE passkeys (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, name text NOT NULL, credential_id text NOT NULL UNIQUE, public_key bytea NOT NULL, counter bigint NOT NULL DEFAULT 0, last_used_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE one_time_tokens (token_hash text PRIMARY KEY, purpose text NOT NULL, subject_id bigint NOT NULL, expires_at timestamptz NOT NULL, data jsonb NOT NULL DEFAULT '{}');
CREATE TABLE login_attempts (id bigserial PRIMARY KEY, key text NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX login_attempts_key ON login_attempts (key, created_at);
CREATE TABLE audit_log (id bigserial PRIMARY KEY, actor_kind text NOT NULL, actor_id bigint, action text NOT NULL, target text, ip text, data jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX audit_time ON audit_log (created_at DESC);

-- Sổ cái kép, chỉ ghi thêm. Số dư ví luôn là tổng các dòng.
CREATE TABLE ledger_entries (
  id bigserial PRIMARY KEY, txn uuid NOT NULL, idem_key text NOT NULL, account text NOT NULL, client_id bigint REFERENCES clients(id),
  currency text NOT NULL, amount numeric(24,6) NOT NULL CHECK (amount <> 0), description text NOT NULL, ref_type text, ref_id bigint, created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (idem_key, account));
CREATE INDEX ledger_client ON ledger_entries (client_id, account, currency);
CREATE FUNCTION ledger_immutable() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'ledger is append-only'; END $$;
CREATE TRIGGER ledger_no_change BEFORE UPDATE OR DELETE ON ledger_entries FOR EACH ROW EXECUTE FUNCTION ledger_immutable();
CREATE FUNCTION ledger_balanced() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN IF (SELECT sum(amount) FROM ledger_entries WHERE txn = NEW.txn) <> 0 THEN RAISE EXCEPTION 'ledger txn % not balanced', NEW.txn; END IF; RETURN NULL; END $$;
CREATE CONSTRAINT TRIGGER ledger_balance AFTER INSERT ON ledger_entries DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION ledger_balanced();

CREATE TABLE server_groups (id bigserial PRIMARY KEY, name text NOT NULL, strategy text NOT NULL DEFAULT 'least_used' CHECK (strategy IN ('least_used','fill','round_robin')), created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE servers (
  id bigserial PRIMARY KEY, name text NOT NULL, group_id bigint REFERENCES server_groups(id) ON DELETE SET NULL, module text NOT NULL, hostname text NOT NULL DEFAULT '', port int,
  username text NOT NULL DEFAULT '', secret_enc text, verify_tls boolean NOT NULL DEFAULT true, ca_pem text, config jsonb NOT NULL DEFAULT '{}', location text,
  max_accounts int, nameservers text[] NOT NULL DEFAULT '{}', enabled boolean NOT NULL DEFAULT true, status text NOT NULL DEFAULT 'unknown', status_detail text,
  metrics jsonb NOT NULL DEFAULT '{}', last_check_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE product_groups (id bigserial PRIMARY KEY, name text NOT NULL, slug text NOT NULL UNIQUE, description text, icon text, sort int NOT NULL DEFAULT 0, hidden boolean NOT NULL DEFAULT false, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE products (
  id bigserial PRIMARY KEY, group_id bigint NOT NULL REFERENCES product_groups(id), name text NOT NULL, slug text NOT NULL UNIQUE, type text NOT NULL DEFAULT 'other',
  description text, features jsonb NOT NULL DEFAULT '[]', module text NOT NULL DEFAULT 'manual', server_group_id bigint REFERENCES server_groups(id), module_config jsonb NOT NULL DEFAULT '{}',
  pricing jsonb NOT NULL DEFAULT '{}', options jsonb NOT NULL DEFAULT '[]', metered jsonb NOT NULL DEFAULT '[]', stock int, hidden boolean NOT NULL DEFAULT false, archived boolean NOT NULL DEFAULT false,
  auto_setup text NOT NULL DEFAULT 'payment' CHECK (auto_setup IN ('order','payment','manual')), requires_domain boolean NOT NULL DEFAULT false, taxable boolean NOT NULL DEFAULT true,
  upgrade_to bigint[] NOT NULL DEFAULT '{}', max_per_client int, quota jsonb NOT NULL DEFAULT '{}', reseller_visible boolean NOT NULL DEFAULT true, sort int NOT NULL DEFAULT 0, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE addons (id bigserial PRIMARY KEY, name text NOT NULL, description text, pricing jsonb NOT NULL DEFAULT '{}', product_ids bigint[] NOT NULL DEFAULT '{}', module_config jsonb NOT NULL DEFAULT '{}', enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE bundles (id bigserial PRIMARY KEY, name text NOT NULL, description text, product_ids bigint[] NOT NULL DEFAULT '{}', discount_percent numeric(5,2) NOT NULL DEFAULT 0 CHECK (discount_percent BETWEEN 0 AND 100), enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE reseller_prices (id bigserial PRIMARY KEY, reseller_id bigint NOT NULL REFERENCES resellers(id) ON DELETE CASCADE, product_id bigint NOT NULL REFERENCES products(id) ON DELETE CASCADE, pricing jsonb NOT NULL DEFAULT '{}', hidden boolean NOT NULL DEFAULT false, UNIQUE (reseller_id, product_id));

CREATE TABLE promotions (id bigserial PRIMARY KEY, code text NOT NULL, type text NOT NULL DEFAULT 'percent' CHECK (type IN ('percent','fixed')), value numeric(20,6) NOT NULL CHECK (value >= 0),
  currency text, cycles text[] NOT NULL DEFAULT '{}', product_ids bigint[] NOT NULL DEFAULT '{}', recurring boolean NOT NULL DEFAULT false, new_clients_only boolean NOT NULL DEFAULT false,
  max_uses int, uses int NOT NULL DEFAULT 0, starts_at timestamptz, ends_at timestamptz, enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE UNIQUE INDEX promo_code ON promotions (upper(code));
CREATE TABLE vouchers (id bigserial PRIMARY KEY, code text NOT NULL UNIQUE, amount numeric(20,6) NOT NULL CHECK (amount > 0), currency text NOT NULL, expires_at timestamptz, used_by bigint REFERENCES clients(id), used_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE taxes (id bigserial PRIMARY KEY, name text NOT NULL, country text, state text, rate numeric(6,3) NOT NULL CHECK (rate >= 0), enabled boolean NOT NULL DEFAULT true);

CREATE SEQUENCE invoice_number_seq; CREATE SEQUENCE order_number_seq START 1001; CREATE SEQUENCE ticket_number_seq START 10001; CREATE SEQUENCE quote_number_seq START 1001; CREATE SEQUENCE credit_note_seq;
CREATE TABLE invoices (
  id bigserial PRIMARY KEY, number text NOT NULL UNIQUE, client_id bigint NOT NULL REFERENCES clients(id), kind text NOT NULL DEFAULT 'invoice' CHECK (kind IN ('invoice','topup','credit_note')),
  status text NOT NULL DEFAULT 'unpaid' CHECK (status IN ('draft','unpaid','paid','cancelled','refunded')), currency text NOT NULL, subtotal numeric(20,6) NOT NULL DEFAULT 0, discount numeric(20,6) NOT NULL DEFAULT 0,
  tax_name text, tax_rate numeric(6,3) NOT NULL DEFAULT 0, tax numeric(20,6) NOT NULL DEFAULT 0, total numeric(20,6) NOT NULL DEFAULT 0, paid numeric(20,6) NOT NULL DEFAULT 0, refunded numeric(20,6) NOT NULL DEFAULT 0,
  due_at timestamptz NOT NULL, paid_at timestamptz, last_reminder int, late_fee_applied boolean NOT NULL DEFAULT false, einvoice jsonb NOT NULL DEFAULT '{}', notes text, created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX invoices_client ON invoices (client_id); CREATE INDEX invoices_due ON invoices (status, due_at);
CREATE TABLE orders (id bigserial PRIMARY KEY, number text NOT NULL UNIQUE, client_id bigint NOT NULL REFERENCES clients(id), invoice_id bigint REFERENCES invoices(id), status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','active','fraud','cancelled')),
  currency text NOT NULL, total numeric(20,6) NOT NULL DEFAULT 0, promo_id bigint REFERENCES promotions(id) ON DELETE SET NULL, ip text, fraud_score int NOT NULL DEFAULT 0, fraud_reasons text[] NOT NULL DEFAULT '{}', notes text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE services (
  id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id), order_id bigint REFERENCES orders(id), product_id bigint NOT NULL REFERENCES products(id), addon_id bigint REFERENCES addons(id), parent_id bigint REFERENCES services(id),
  server_id bigint REFERENCES servers(id), name text NOT NULL, domain text, username text, password_enc text, status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','provisioning','active','suspended','terminating','terminated','cancelled','failed')),
  cycle text NOT NULL, currency text NOT NULL, recurring_amount numeric(20,6) NOT NULL DEFAULT 0, setup_fee numeric(20,6) NOT NULL DEFAULT 0, wholesale_amount numeric(20,6) NOT NULL DEFAULT 0,
  next_due_at timestamptz, last_charged_at timestamptz, usage_billed_to timestamptz, options jsonb NOT NULL DEFAULT '{}', config jsonb NOT NULL DEFAULT '{}', data jsonb NOT NULL DEFAULT '{}', ips text[] NOT NULL DEFAULT '{}',
  auto_renew boolean NOT NULL DEFAULT true, suspend_reason text, suspended_at timestamptz, bandwidth_policy text NOT NULL DEFAULT 'notify', power text, ha_enabled boolean NOT NULL DEFAULT false, notes text,
  activated_at timestamptz, terminated_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX services_client ON services (client_id); CREATE INDEX services_due ON services (status, next_due_at);
CREATE TABLE cancellation_requests (id bigserial PRIMARY KEY, service_id bigint NOT NULL REFERENCES services(id), type text NOT NULL DEFAULT 'end_of_term' CHECK (type IN ('immediate','end_of_term')), reason text, status text NOT NULL DEFAULT 'open' CHECK (status IN ('open','done','withdrawn')), created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE registrars (id bigserial PRIMARY KEY, name text NOT NULL, module text NOT NULL, username text NOT NULL DEFAULT '', hostname text NOT NULL DEFAULT '', secret_enc text, config jsonb NOT NULL DEFAULT '{}', enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE tlds (id bigserial PRIMARY KEY, tld text NOT NULL UNIQUE, registrar_id bigint REFERENCES registrars(id), pricing jsonb NOT NULL DEFAULT '{}', min_years int NOT NULL DEFAULT 1, max_years int NOT NULL DEFAULT 10, category text, featured boolean NOT NULL DEFAULT false, enabled boolean NOT NULL DEFAULT true, sort int NOT NULL DEFAULT 0);
CREATE TABLE domains (
  id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id), order_id bigint REFERENCES orders(id), name text NOT NULL, tld text NOT NULL, registrar_id bigint REFERENCES registrars(id), action text NOT NULL DEFAULT 'register' CHECK (action IN ('register','transfer')),
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','processing','active','expired','transferred_away','cancelled','failed')), years int NOT NULL DEFAULT 1, currency text NOT NULL, recurring_amount numeric(20,6) NOT NULL DEFAULT 0,
  registered_at timestamptz, expires_at timestamptz, auto_renew boolean NOT NULL DEFAULT true, locked boolean NOT NULL DEFAULT true, privacy boolean NOT NULL DEFAULT false, nameservers text[] NOT NULL DEFAULT '{}', contacts jsonb NOT NULL DEFAULT '{}', epp_enc text, data jsonb NOT NULL DEFAULT '{}', last_sync_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE UNIQUE INDEX domains_live ON domains (name) WHERE status IN ('pending','processing','active','expired');
CREATE TABLE dns_zones (id bigserial PRIMARY KEY, client_id bigint REFERENCES clients(id), server_id bigint REFERENCES servers(id), name text NOT NULL UNIQUE, status text NOT NULL DEFAULT 'pending', error text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE dns_records (id bigserial PRIMARY KEY, zone_id bigint NOT NULL REFERENCES dns_zones(id) ON DELETE CASCADE, name text NOT NULL, type text NOT NULL, content text NOT NULL, ttl int NOT NULL DEFAULT 3600 CHECK (ttl BETWEEN 60 AND 604800), prio int);

CREATE TABLE invoice_items (id bigserial PRIMARY KEY, invoice_id bigint NOT NULL REFERENCES invoices(id) ON DELETE CASCADE, kind text NOT NULL DEFAULT 'custom', service_id bigint REFERENCES services(id), domain_id bigint REFERENCES domains(id),
  description text NOT NULL, qty numeric(20,6) NOT NULL DEFAULT 1, unit_price numeric(20,6) NOT NULL, amount numeric(20,6) NOT NULL, taxable boolean NOT NULL DEFAULT true, period_start timestamptz, period_end timestamptz, meta jsonb NOT NULL DEFAULT '{}');
CREATE INDEX items_invoice ON invoice_items (invoice_id); CREATE INDEX items_service ON invoice_items (service_id);
CREATE UNIQUE INDEX items_renew_once ON invoice_items (service_id, period_start) WHERE kind = 'renewal';
CREATE TABLE gateways (id bigserial PRIMARY KEY, code text NOT NULL UNIQUE, module text NOT NULL, name text NOT NULL, config_enc text, currencies text[] NOT NULL DEFAULT '{}', fee_percent numeric(5,2) NOT NULL DEFAULT 0, instructions text, enabled boolean NOT NULL DEFAULT false, sort int NOT NULL DEFAULT 0);
CREATE TABLE payments (id uuid PRIMARY KEY DEFAULT gen_random_uuid(), code text NOT NULL UNIQUE, client_id bigint NOT NULL REFERENCES clients(id), invoice_id bigint NOT NULL REFERENCES invoices(id), gateway text NOT NULL, amount numeric(20,6) NOT NULL CHECK (amount > 0), currency text NOT NULL, status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','paid','failed','refunded','cancelled')), external_id text, data jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now(), paid_at timestamptz);
CREATE TABLE transactions (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id), invoice_id bigint REFERENCES invoices(id), gateway text NOT NULL, reference text NOT NULL, kind text NOT NULL DEFAULT 'payment', amount numeric(20,6) NOT NULL, fee numeric(20,6) NOT NULL DEFAULT 0, currency text NOT NULL, raw jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now(), UNIQUE (gateway, reference, kind));
CREATE TABLE gateway_log (id bigserial PRIMARY KEY, gateway text NOT NULL, ok boolean NOT NULL, detail text, raw jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE quotes (id bigserial PRIMARY KEY, number text NOT NULL UNIQUE DEFAULT 'BG-' || nextval('quote_number_seq'), client_id bigint NOT NULL REFERENCES clients(id), subject text NOT NULL, currency text NOT NULL, items jsonb NOT NULL DEFAULT '[]', status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','sent','accepted','declined','expired')), valid_until timestamptz, invoice_id bigint REFERENCES invoices(id), notes text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE affiliates (id bigserial PRIMARY KEY, client_id bigint NOT NULL UNIQUE REFERENCES clients(id), code text NOT NULL UNIQUE, percent numeric(5,2) NOT NULL DEFAULT 5 CHECK (percent BETWEEN 0 AND 100), clicks int NOT NULL DEFAULT 0, enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE affiliate_commissions (id bigserial PRIMARY KEY, affiliate_id bigint NOT NULL REFERENCES affiliates(id), invoice_id bigint NOT NULL REFERENCES invoices(id) UNIQUE, amount numeric(20,6) NOT NULL, currency text NOT NULL, status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','paid','void')), created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE jobs (id bigserial PRIMARY KEY, kind text NOT NULL, service_id bigint REFERENCES services(id), domain_id bigint REFERENCES domains(id), payload jsonb NOT NULL DEFAULT '{}', status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','running','done','failed','cancelled')), attempts int NOT NULL DEFAULT 0, max_attempts int NOT NULL DEFAULT 5, run_at timestamptz NOT NULL DEFAULT now(), locked_at timestamptz, last_error text, result jsonb NOT NULL DEFAULT '{}', created_by text, created_at timestamptz NOT NULL DEFAULT now(), finished_at timestamptz);
CREATE INDEX jobs_queue ON jobs (status, run_at);
CREATE TABLE usage_records (id bigserial PRIMARY KEY, service_id bigint NOT NULL REFERENCES services(id) ON DELETE CASCADE, metric text NOT NULL, value numeric(24,6) NOT NULL, mode text NOT NULL DEFAULT 'delta' CHECK (mode IN ('delta','gauge')), recorded_at timestamptz NOT NULL DEFAULT now(), invoice_id bigint REFERENCES invoices(id));
CREATE INDEX usage_service ON usage_records (service_id, metric, recorded_at);
CREATE TABLE metrics (service_id bigint NOT NULL REFERENCES services(id) ON DELETE CASCADE, ts timestamptz NOT NULL DEFAULT now(), cpu real, ram real, disk real, net_in bigint, net_out bigint);
CREATE INDEX metrics_service ON metrics (service_id, ts DESC);

CREATE TABLE ip_pools (id bigserial PRIMARY KEY, name text NOT NULL, cidr cidr NOT NULL, gateway inet, vlan int, dns text[] NOT NULL DEFAULT '{}', server_group_id bigint REFERENCES server_groups(id), cooldown_hours int NOT NULL DEFAULT 24, bridge text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ip_addresses (id bigserial PRIMARY KEY, pool_id bigint NOT NULL REFERENCES ip_pools(id) ON DELETE CASCADE, address inet NOT NULL UNIQUE, status text NOT NULL DEFAULT 'free' CHECK (status IN ('free','used','reserved')), service_id bigint REFERENCES services(id), mac text, rdns text, released_at timestamptz, notes text);
CREATE TABLE racks (id bigserial PRIMARY KEY, name text NOT NULL, location text, units int NOT NULL DEFAULT 42, power_kw numeric(8,2), notes text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE devices (id bigserial PRIMARY KEY, rack_id bigint REFERENCES racks(id) ON DELETE SET NULL, name text NOT NULL, type text NOT NULL DEFAULT 'server', u_position int, u_size int NOT NULL DEFAULT 1, brand text, model text, serial text, asset_tag text, server_id bigint REFERENCES servers(id), service_id bigint REFERENCES services(id), status text NOT NULL DEFAULT 'available', specs jsonb NOT NULL DEFAULT '{}', notes text, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE os_templates (id bigserial PRIMARY KEY, name text NOT NULL, family text NOT NULL, version text NOT NULL, arch text NOT NULL DEFAULT 'x86_64', image_url text, sha256 text, min_disk_gb int NOT NULL DEFAULT 10, refs jsonb NOT NULL DEFAULT '{}', enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ssh_keys (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, name text NOT NULL, public_key text NOT NULL, fingerprint text NOT NULL, created_at timestamptz NOT NULL DEFAULT now(), UNIQUE (client_id, fingerprint));
CREATE TABLE vpcs (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id), server_id bigint REFERENCES servers(id), name text NOT NULL, cidr cidr NOT NULL, status text NOT NULL DEFAULT 'pending', data jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE firewall_rules (id bigserial PRIMARY KEY, service_id bigint NOT NULL REFERENCES services(id) ON DELETE CASCADE, direction text NOT NULL DEFAULT 'in' CHECK (direction IN ('in','out')), protocol text NOT NULL DEFAULT 'tcp' CHECK (protocol IN ('tcp','udp','icmp','any')), port_from int CHECK (port_from BETWEEN 1 AND 65535), port_to int CHECK (port_to BETWEEN 1 AND 65535), source cidr NOT NULL DEFAULT '0.0.0.0/0', action text NOT NULL DEFAULT 'accept' CHECK (action IN ('accept','drop')), position int NOT NULL DEFAULT 0);
CREATE TABLE snapshots (id bigserial PRIMARY KEY, service_id bigint NOT NULL REFERENCES services(id) ON DELETE CASCADE, kind text NOT NULL DEFAULT 'snapshot' CHECK (kind IN ('snapshot','backup')), name text NOT NULL, remote_id text, size_gb numeric(12,3), status text NOT NULL DEFAULT 'pending', created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE backup_policies (id bigserial PRIMARY KEY, service_id bigint NOT NULL UNIQUE REFERENCES services(id) ON DELETE CASCADE, kind text NOT NULL DEFAULT 'snapshot' CHECK (kind IN ('snapshot','backup')), every_hours int NOT NULL DEFAULT 24 CHECK (every_hours BETWEEN 1 AND 720), keep int NOT NULL DEFAULT 7 CHECK (keep BETWEEN 1 AND 60), enabled boolean NOT NULL DEFAULT true, last_run_at timestamptz);
CREATE TABLE autoscale_policies (id bigserial PRIMARY KEY, service_id bigint NOT NULL UNIQUE REFERENCES services(id) ON DELETE CASCADE, target_product_id bigint NOT NULL REFERENCES products(id), cpu_percent int NOT NULL DEFAULT 80 CHECK (cpu_percent BETWEEN 10 AND 100), minutes int NOT NULL DEFAULT 10 CHECK (minutes BETWEEN 5 AND 120), enabled boolean NOT NULL DEFAULT true, triggered_at timestamptz);
CREATE TABLE autoscale_groups (id bigserial PRIMARY KEY, name text NOT NULL, client_id bigint NOT NULL REFERENCES clients(id), product_id bigint NOT NULL REFERENCES products(id), options jsonb NOT NULL DEFAULT '{}', min_size int NOT NULL DEFAULT 1 CHECK (min_size >= 0), max_size int NOT NULL DEFAULT 3 CHECK (max_size BETWEEN 1 AND 100), cpu_up int NOT NULL DEFAULT 75, cpu_down int NOT NULL DEFAULT 25, cooldown_minutes int NOT NULL DEFAULT 10, enabled boolean NOT NULL DEFAULT false, last_action_at timestamptz, created_at timestamptz NOT NULL DEFAULT now(), CHECK (max_size >= min_size AND cpu_up > cpu_down));

CREATE TABLE departments (id bigserial PRIMARY KEY, name text NOT NULL, email text, description text, sla_minutes int NOT NULL DEFAULT 240, hidden boolean NOT NULL DEFAULT false, sort int NOT NULL DEFAULT 0);
CREATE TABLE tickets (id bigserial PRIMARY KEY, number text NOT NULL UNIQUE, client_id bigint REFERENCES clients(id), email text, department_id bigint NOT NULL REFERENCES departments(id), service_id bigint REFERENCES services(id), subject text NOT NULL, status text NOT NULL DEFAULT 'open' CHECK (status IN ('open','answered','customer_reply','on_hold','closed')), priority text NOT NULL DEFAULT 'normal' CHECK (priority IN ('low','normal','high','urgent')), assigned_to bigint REFERENCES staff(id), tags text[] NOT NULL DEFAULT '{}', rating int CHECK (rating BETWEEN 1 AND 5), last_reply_at timestamptz NOT NULL DEFAULT now(), first_response_at timestamptz, closed_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ticket_messages (id bigserial PRIMARY KEY, ticket_id bigint NOT NULL REFERENCES tickets(id) ON DELETE CASCADE, author_kind text NOT NULL, author_id bigint, author_name text NOT NULL, body text NOT NULL, internal boolean NOT NULL DEFAULT false, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE canned_responses (id bigserial PRIMARY KEY, title text NOT NULL, body text NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE kb_articles (id bigserial PRIMARY KEY, title text NOT NULL, slug text NOT NULL UNIQUE, category text NOT NULL DEFAULT 'Chung', body text NOT NULL, published boolean NOT NULL DEFAULT true, views int NOT NULL DEFAULT 0, helpful int NOT NULL DEFAULT 0, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE announcements (id bigserial PRIMARY KEY, title text NOT NULL, body text NOT NULL, published boolean NOT NULL DEFAULT true, published_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE incidents (id bigserial PRIMARY KEY, title text NOT NULL, body text NOT NULL DEFAULT '', severity text NOT NULL DEFAULT 'minor' CHECK (severity IN ('maintenance','minor','major','critical')), status text NOT NULL DEFAULT 'investigating' CHECK (status IN ('scheduled','investigating','identified','monitoring','resolved')), server_id bigint REFERENCES servers(id) ON DELETE SET NULL, starts_at timestamptz NOT NULL DEFAULT now(), resolved_at timestamptz);
CREATE TABLE downloads (id bigserial PRIMARY KEY, title text NOT NULL, category text NOT NULL DEFAULT 'Chung', url text NOT NULL, description text, product_ids bigint[] NOT NULL DEFAULT '{}', clients_only boolean NOT NULL DEFAULT false, created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE email_templates (id bigserial PRIMARY KEY, code text NOT NULL, language text NOT NULL DEFAULT 'vi', subject text NOT NULL, body text NOT NULL, enabled boolean NOT NULL DEFAULT true, UNIQUE (code, language));
CREATE TABLE outbox (id bigserial PRIMARY KEY, channel text NOT NULL, recipient text NOT NULL, client_id bigint REFERENCES clients(id), subject text NOT NULL DEFAULT '', body text NOT NULL, status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','sent','failed','skipped')), attempts int NOT NULL DEFAULT 0, sensitive boolean NOT NULL DEFAULT false, error text, run_at timestamptz NOT NULL DEFAULT now(), created_at timestamptz NOT NULL DEFAULT now(), sent_at timestamptz);
CREATE INDEX outbox_queue ON outbox (status, run_at);
CREATE TABLE notifications (id bigserial PRIMARY KEY, client_id bigint REFERENCES clients(id) ON DELETE CASCADE, title text NOT NULL, body text NOT NULL DEFAULT '', link text, read_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE webhooks (id bigserial PRIMARY KEY, url text NOT NULL, secret_enc text, events text[] NOT NULL DEFAULT '{}', enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE webhook_deliveries (id bigserial PRIMARY KEY, webhook_id bigint NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE, event text NOT NULL, payload jsonb NOT NULL, status text NOT NULL DEFAULT 'queued', attempts int NOT NULL DEFAULT 0, response text, run_at timestamptz NOT NULL DEFAULT now(), created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE ai_providers (id bigserial PRIMARY KEY, name text NOT NULL, base_url text NOT NULL, secret_enc text, enabled boolean NOT NULL DEFAULT true, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ai_models (id bigserial PRIMARY KEY, provider_id bigint NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE, name text NOT NULL UNIQUE, upstream text NOT NULL, currency text NOT NULL DEFAULT 'VND', price_in numeric(20,6) NOT NULL DEFAULT 0 CHECK (price_in >= 0), price_out numeric(20,6) NOT NULL DEFAULT 0 CHECK (price_out >= 0), max_output int NOT NULL DEFAULT 4096, enabled boolean NOT NULL DEFAULT true);
CREATE TABLE ai_keys (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, name text NOT NULL, prefix text NOT NULL, key_hash text NOT NULL UNIQUE, monthly_limit numeric(20,6), enabled boolean NOT NULL DEFAULT true, last_used_at timestamptz, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ai_usage (id bigserial PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id), key_id bigint REFERENCES ai_keys(id) ON DELETE SET NULL, model text NOT NULL, tokens_in bigint NOT NULL, tokens_out bigint NOT NULL, cost numeric(20,6) NOT NULL, currency text NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE ai_holds (id uuid PRIMARY KEY, client_id bigint NOT NULL REFERENCES clients(id) ON DELETE CASCADE, currency text NOT NULL, amount numeric(20,6) NOT NULL, expires_at timestamptz NOT NULL);
CREATE INDEX ai_holds_client ON ai_holds (client_id);
CREATE TABLE conversations (id bigserial PRIMARY KEY, kind text NOT NULL CHECK (kind IN ('chat','agent','admin')), client_id bigint REFERENCES clients(id) ON DELETE CASCADE, staff_id bigint REFERENCES staff(id) ON DELETE CASCADE, service_id bigint REFERENCES services(id), mode text NOT NULL DEFAULT 'confirm' CHECK (mode IN ('confirm','auto')), status text NOT NULL DEFAULT 'open' CHECK (status IN ('open','human','closed')), ticket_id bigint REFERENCES tickets(id), running_until timestamptz, created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE conversation_messages (id bigserial PRIMARY KEY, conversation_id bigint NOT NULL REFERENCES conversations(id) ON DELETE CASCADE, role text NOT NULL, content text NOT NULL DEFAULT '', raw jsonb NOT NULL DEFAULT '{}', created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE pending_actions (id uuid PRIMARY KEY DEFAULT gen_random_uuid(), conversation_id bigint NOT NULL REFERENCES conversations(id) ON DELETE CASCADE, call_id text NOT NULL, tool text NOT NULL, args jsonb NOT NULL, summary text NOT NULL, status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','done','rejected','failed')), result text, created_at timestamptz NOT NULL DEFAULT now());

INSERT INTO currencies VALUES ('VND','Việt Nam Đồng',1,0,'','₫',true,true), ('USD','US Dollar',0.000038,2,'$','',false,true);
INSERT INTO roles (name, permissions) VALUES
 ('Quản trị viên','{*}'),
 ('Kinh doanh','{clients.*,orders.*,catalog.read,billing.*,domains.*,services.read,reports.read}'),
 ('Kỹ thuật','{services.*,infra.*,support.*,clients.read,domains.*}'),
 ('Hỗ trợ','{support.*,clients.read,services.read,billing.read}'),
 ('Đại lý','{reseller}');
INSERT INTO departments (name, description, sla_minutes, sort) VALUES ('Kỹ thuật','Hỗ trợ kỹ thuật 24/7',60,1), ('Kinh doanh','Tư vấn dịch vụ, báo giá',240,2), ('Kế toán','Hoá đơn, thanh toán, hoàn tiền',480,3);
INSERT INTO taxes (name, country, rate, enabled) VALUES ('VAT','VN',10,true);
INSERT INTO gateways (code, module, name, currencies, enabled, sort) VALUES ('bank','bank_transfer','Chuyển khoản ngân hàng (VietQR)','{VND}',false,1),
 ('sepay','sepay','SePay (tự động đối soát chuyển khoản)','{VND}',false,2), ('payos','payos','payOS','{VND}',false,3), ('vnpay','vnpay','VNPAY','{VND}',false,4), ('momo','momo','Ví MoMo','{VND}',false,5), ('zalopay','zalopay','ZaloPay','{VND}',false,6),
 ('stripe','stripe','Thẻ quốc tế (Stripe)','{}',false,7), ('paypal','paypal','PayPal','{USD}',false,8), ('btcpay','btcpay','Bitcoin / USDT (BTCPay)','{}',false,9);
INSERT INTO settings (key, value) VALUES
 ('company','{"name":"HiTechCloud","email":"","phone":"","address":"","tax_id":"","logo_url":"","primary_color":"#0b5fff"}'),
 ('billing','{"invoice_prefix":"HTC-","invoice_days_before":14,"reminder_days":[-7,-3,0,3],"suspend_after_days":3,"terminate_after_days":14,"late_fee_percent":0,"late_fee_after_days":5,"auto_apply_wallet":true,"min_topup":{"VND":"50000","USD":"5"},"hourly_min_hours":24,"tax_inclusive":false}'),
 ('orders','{"fraud_review_score":60,"fraud_check":true,"require_email_verified":false}'),
 ('features','{"cloud":true,"baremetal":true,"kubernetes":true,"s3":true,"vpn":true,"proxy":true,"domains":true,"dns":true,"ai_models":true,"ai_chat":false,"ai_agent":false,"affiliate":true,"reseller":true,"registration":true}'),
 ('ai','{"provider_id":null,"model":"","turns_per_day":40}'),
 ('affiliate','{"percent":5}'), ('automation','{"provision":true,"suspend":true,"terminate":false,"domain_sync":true,"ha":false,"ha_wait_seconds":180}');
