//! Danh mục dịch vụ HiTechCloud và dữ liệu mẫu để dùng thử.
use crate::{billing::invoice, crypto, error::*, routes::{account, portable}, state::App};
use rust_decimal::Decimal;
use serde_json::{json, Value};

/// Chỉ thêm mục còn thiếu: chạy lại không ghi đè tên, giá hay module bạn đã sửa.
pub async fn catalog(app: &App) -> Res<()> {
    let mut doc: Value = serde_yaml::from_str(include_str!("../../../deploy/catalog.yaml")).map_err(|e| bad(e.to_string()))?;
    for (t, k) in [("product_groups", "slug"), ("products", "slug"), ("tlds", "tld"), ("os_templates", "name")] {
        let have: Vec<String> = sqlx::query_scalar(&format!("SELECT {k} FROM {t}")).fetch_all(&app.db).await?;
        if let Some(a) = doc[t].as_array_mut() { a.retain(|x| !have.iter().any(|h| x[k] == h.as_str())); }
    }
    portable::apply(app, &doc, false).await?;
    Ok(())
}
/// Khách, giá và dịch vụ GIẢ để xem giao diện. Không dùng trên hệ thống thật.
pub async fn demo(app: &App) -> Res<()> {
    if exec!(&app.db, "UPDATE settings SET value=value||'{\"demo\":true}' WHERE key='company' AND NOT value ? 'demo' AND NOT EXISTS(SELECT 1 FROM clients)") == 0 { return Err(bad("dữ liệu mẫu chỉ nạp vào hệ thống chưa có khách hàng")); }
    // Giá mẫu suy từ cấu hình để dễ nhìn, không phải bảng giá của HiTechCloud.
    let h = |m: i64| json!({"VND": {"hourly": {"price": format!("{:.2}", m as f64 / 730.0)}, "monthly": {"price": m}, "quarterly": {"price": m * 3 * 95 / 100}, "annually": {"price": m * 10}}});
    for r in sqlx::query_as::<_, (i64, String, Value)>("SELECT id,type,module_config FROM products").fetch_all(&app.db).await? {
        let n = |k: &str| r.2[k].as_str().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        let p = match r.1.as_str() { "vm" if n("cpu") > 0 => h(n("cpu") * 40_000 + n("ram_mb") / 1024 * 25_000 + n("disk_gb") * 1_000), "ai" if n("tokens") > 0 => { let m = 50_000 + n("tokens") / 1_000_000 * 8_000; if r.2["period"] == "total" { json!({"VND": {"onetime": {"price": m}}}) } else { json!({"VND": {"monthly": {"price": m}, "annually": {"price": m * 10}}}) } }, "hosting" => json!({"VND": {"monthly": {"price": 50_000 + r.0 % 5 * 30_000}, "annually": {"price": 500_000 + r.0 % 5 * 300_000}}}), "baremetal" | "service" | "telecom" => json!({}), "storage" | "kubernetes" | "database" | "network" | "license" | "email" => json!({"VND": {"monthly": {"price": 100_000 + r.0 % 7 * 50_000}, "annually": {"price": (100_000 + r.0 % 7 * 50_000) * 10}}}), _ => json!({}) };
        exec!(&app.db, "UPDATE products SET pricing=$2 WHERE id=$1", r.0, p);
    }
    let gb = json!({"VND": {"hourly": {"price": "2"}, "monthly": {"price": 1_000}, "quarterly": {"price": 3_000}, "annually": {"price": 10_000}}});
    let mb = json!({"VND": {"hourly": {"price": "0.04"}, "monthly": {"price": 25}, "quarterly": {"price": 75}, "annually": {"price": 250}}});
    exec!(&app.db, "UPDATE products SET options=(SELECT jsonb_agg(CASE o->>'key' WHEN 'disk_gb' THEN o||jsonb_build_object('pricing',$1::jsonb) WHEN 'ram_mb' THEN o||jsonb_build_object('pricing',$2::jsonb) ELSE o END) FROM jsonb_array_elements(options) o) WHERE jsonb_array_length(options)>1", gb, mb);
    exec!(&app.db, "UPDATE products p SET upgrade_to=(SELECT coalesce(array_agg(x.id ORDER BY x.sort),'{}') FROM products x WHERE x.group_id=p.group_id AND x.module=p.module AND x.id<>p.id AND jsonb_array_length(x.options)=jsonb_array_length(p.options)) WHERE p.module IN ('kvm','cpanel')");
    exec!(&app.db, "UPDATE tlds SET pricing=jsonb_build_object('VND',jsonb_build_object('register',300000+sort*5000,'renew',350000+sort*5000,'transfer',350000+sort*5000))");
    exec!(&app.db, "UPDATE gateways SET enabled=true,config_enc=$1,instructions='Tài khoản MẪU, đừng chuyển tiền thật.' WHERE code='bank'", app.vault.seal(&json!({"bank_bin": "970436", "bank_name": "Ngân hàng mẫu", "account_number": "0000000000", "account_name": "CONG TY MAU"}).to_string()));
    let sv: i64 = sqlx::query_scalar("INSERT INTO servers(name,module,hostname,location,status,enabled,max_accounts,metrics) VALUES('KVM-HN-01 (mẫu)','kvm','192.0.2.10','Hà Nội','online',false,100,'{\"cpu\":31,\"ram\":58,\"disk\":44}') RETURNING id").fetch_one(&app.db).await?;
    let pool: i64 = sqlx::query_scalar("INSERT INTO ip_pools(name,cidr,gateway) VALUES('Dải mẫu','192.0.2.0/24','192.0.2.1') RETURNING id").fetch_one(&app.db).await?;
    for (i, (e, first, last, co)) in [("demo@example.com", "An", "Nguyễn Văn", "Công ty Mẫu"), ("binh@example.com", "Bình", "Trần", ""), ("chi@example.com", "Chi", "Lê", "Cửa hàng Chi")].into_iter().enumerate() {
        let c = account::create_client(app, &json!({"email": e, "first_name": first, "last_name": last, "company": co}), None, Some("Demo@123456".into())).await?;
        let mut tx = app.db.begin().await?;
        let inv = crate::billing::cycle::topup_invoice(app, &mut tx, c, Decimal::from(5_000_000)).await?;
        invoice::receive(app, &mut tx, inv, "manual", &format!("DEMO-{c}"), Decimal::from(5_000_000), "VND", Decimal::ZERO, json!({})).await?;
        exec!(&mut *tx, "UPDATE clients SET email_verified_at=now() WHERE id=$1", c);
        for (j, slug) in ["cloud-server-2027-m", "cloud-server-amd-epyc-l", "v-hosting-doanh-nghiep"].iter().take(3 - i).enumerate() {
            let vm = !slug.starts_with("v-");
            let ip = format!("192.0.2.{}", 20 + i * 10 + j);
            let s: i64 = sqlx::query_scalar("INSERT INTO services(client_id,product_id,server_id,name,domain,username,password_enc,status,cycle,currency,recurring_amount,next_due_at,ips,power,options,activated_at,last_charged_at,data) SELECT $1,id,$3,name,$4,$5,$6,'active','monthly','VND',(pricing->'VND'->'monthly'->>'price')::numeric,now()+make_interval(days=>$7),$8,$9,'{\"template\":\"ubuntu-24.04\"}',now()-interval '20 days',now(),'{\"demo\":true}' FROM products WHERE slug=$2 RETURNING id").bind(c).bind(slug).bind(vm.then_some(sv)).bind(if vm { format!("web{}.example.com", j + 1) } else { "example.com".into() }).bind(if vm { "root" } else { "demo" }).bind(app.vault.seal(&crypto::token("")[..16])).bind(10 + j as i32 * 5).bind(if vm { vec![ip.clone()] } else { vec![] }).bind(vm.then_some("running")).fetch_one(&mut *tx).await?;
            if vm {
                exec!(&mut *tx, "INSERT INTO ip_addresses(pool_id,address,status,service_id) VALUES($1,$2::inet,'used',$3)", pool, ip, s);
                exec!(&mut *tx, "INSERT INTO metrics(service_id,ts,cpu,ram,disk,net_in,net_out) SELECT $1,t,(30+20*sin(extract(epoch FROM t)/9000)+random()*8)::real,(55+random()*5)::real,42,(sum(3e8+random()*6e8) OVER (ORDER BY t))::bigint,(sum(9e8+random()*9e8) OVER (ORDER BY t))::bigint FROM generate_series(now()-interval '24 hours',now(),interval '5 minutes') t", s);
                exec!(&mut *tx, "INSERT INTO snapshots(service_id,kind,name,size_gb,status) VALUES($1,'snapshot','trước khi nâng cấp',12,'ready')", s);
                exec!(&mut *tx, "INSERT INTO firewall_rules(service_id,protocol,port_from,port_to,source,position) VALUES($1,'tcp',22,22,'203.0.113.0/24',0),($1,'tcp',443,443,'0.0.0.0/0',1)", s);
            }
        }
        exec!(&mut *tx, "INSERT INTO domains(client_id,name,tld,status,currency,recurring_amount,registered_at,expires_at,nameservers) VALUES($1,$2,'vn','active','VND',350000,now()-interval '340 days',now()+interval '25 days','{ns1.example.com,ns2.example.com}')", c, format!("mau{}.vn", i + 1));
        let t: i64 = sqlx::query_scalar("INSERT INTO tickets(number,client_id,department_id,subject,priority) VALUES(nextval('ticket_number_seq')::text,$1,1,'Hỏi về cấu hình tường lửa',$2) RETURNING id").bind(c).bind(if i == 0 { "high" } else { "normal" }).fetch_one(&mut *tx).await?;
        exec!(&mut *tx, "INSERT INTO ticket_messages(ticket_id,author_kind,author_id,author_name,body) VALUES($1,'client',$2,$3,'Tôi muốn chỉ mở cổng 443 cho mọi người và 22 cho văn phòng. Làm thế nào?')", t, c, format!("{last} {first}"));
        tx.commit().await?;
    }
    // AI: nhà cung cấp trỏ tới tên miền ví dụ nên chưa gọi được, chỉ để xem giao diện.
    let pv: i64 = sqlx::query_scalar("INSERT INTO ai_providers(name,base_url,formats) VALUES('Nhà cung cấp mẫu','https://ai.example.com/v1','{chat,messages}') RETURNING id").fetch_one(&app.db).await?;
    exec!(&app.db, "INSERT INTO ai_models(name,label,description,provider_id,upstream,currency,price_in,price_cached,price_out,cost_in,cost_cached,cost_out,context_tokens,max_output,sort) VALUES('mau-nhanh','Mẫu Nhanh','Trả lời nhanh, giá thấp',$1,'fast','VND',8000,800,32000,5000,500,20000,128000,8192,1),('mau-manh','Mẫu Mạnh','Suy luận và viết mã',$1,'pro','VND',80000,8000,320000,55000,5500,220000,200000,16384,2)", pv);
    let sv: i64 = sqlx::query_scalar("INSERT INTO services(client_id,product_id,name,status,cycle,currency,recurring_amount,next_due_at,activated_at,last_charged_at) SELECT (SELECT id FROM clients WHERE email='demo@example.com'),id,name,'active','monthly','VND',(pricing->'VND'->'monthly'->>'price')::numeric,now()+interval '18 days',now()-interval '12 days',now() FROM products WHERE slug='ai-token-thang-s' RETURNING id").fetch_one(&app.db).await?;
    exec!(&app.db, "INSERT INTO ai_usage(client_id,service_id,provider_id,model,tokens_in,cached,tokens_out,credits,cost,currency,upstream_cost,latency_ms,created_at) SELECT s.client_id,CASE WHEN g%5>0 THEN s.id END,$2,CASE WHEN g%3=0 THEN 'mau-manh' ELSE 'mau-nhanh' END,20000+g*97,8000,3000+g*31,CASE WHEN g%5>0 THEN 15800+g*128 ELSE 0 END,CASE WHEN g%5=0 THEN 420+g ELSE 0 END,'VND',190+g,900+g*3,now()-make_interval(hours=>g*2) FROM services s,generate_series(1,130) g WHERE s.id=$1", sv, pv);
    exec!(&app.db, "INSERT INTO kb_articles(title,slug,category,body) VALUES('Kết nối máy chủ bằng SSH','ket-noi-ssh','Cloud Server','Mở terminal và chạy:\n\nssh root@IP_MAY_CHU\n\nMật khẩu nằm trong trang chi tiết dịch vụ.'),('Đổi nameserver cho tên miền','doi-nameserver','Tên miền','Vào Tên miền → chọn tên miền → Nameserver, nhập ít nhất hai máy chủ rồi lưu.') ON CONFLICT DO NOTHING");
    exec!(&app.db, "INSERT INTO announcements(title,body) VALUES('Chào mừng đến với HiTechCloud CMP','Đây là dữ liệu mẫu để bạn xem giao diện.')");
    Ok(())
}
