//! Sổ cái kép chỉ ghi thêm. `wallet` dương nghĩa là khách đang có tiền.
use crate::error::*;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use uuid::Uuid;

pub struct Entry<'a> { pub account: &'a str, pub client_id: Option<i64>, pub amount: Decimal }
pub fn e(account: &str, client_id: Option<i64>, amount: Decimal) -> Entry<'_> { Entry { account, client_id, amount } }

/// Ghi một bút toán cân bằng. Trả `false` nếu khoá `idem` đã được ghi trước đó (không ghi lại).
pub async fn post(c: &mut PgConnection, idem: &str, currency: &str, desc: &str, r: Option<(&str, i64)>, entries: &[Entry<'_>]) -> Res<bool> {
    let entries: Vec<_> = entries.iter().filter(|e| !e.amount.is_zero()).collect();
    debug_assert!(entries.iter().map(|e| e.amount).sum::<Decimal>().is_zero());
    if entries.is_empty() { return Ok(true); }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 7))").bind(idem).execute(&mut *c).await?;
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM ledger_entries WHERE idem_key=$1)").bind(idem).fetch_one(&mut *c).await? { return Ok(false); }
    let txn = Uuid::new_v4();
    for e in entries {
        sqlx::query("INSERT INTO ledger_entries(txn,idem_key,account,client_id,currency,amount,description,ref_type,ref_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(txn).bind(idem).bind(e.account).bind(e.client_id).bind(currency).bind(e.amount).bind(desc).bind(r.map(|r| r.0)).bind(r.map(|r| r.1)).execute(&mut *c).await?;
    }
    Ok(true)
}
/// Khoá dòng khách hàng: mọi lần trừ ví của một khách phải đi qua đây để không chi quá số dư.
pub async fn lock(c: &mut PgConnection, client: i64) -> Res<()> {
    sqlx::query("SELECT 1 FROM clients WHERE id=$1 FOR UPDATE").bind(client).fetch_one(c).await?;
    Ok(())
}
pub async fn balance(c: &mut PgConnection, client: i64, currency: &str) -> Res<Decimal> {
    Ok(sqlx::query_scalar("SELECT coalesce(sum(amount),0) FROM ledger_entries WHERE client_id=$1 AND account='wallet' AND currency=$2").bind(client).bind(currency).fetch_one(c).await?)
}
/// Tổng tiền thật khách đã nạp (không tính quà tặng, phiếu), dùng cho hạn mức.
pub async fn deposited(c: &mut PgConnection, client: i64, currency: &str) -> Res<Decimal> {
    Ok(sqlx::query_scalar("SELECT coalesce(sum(w.amount),0) FROM ledger_entries w JOIN ledger_entries k ON k.txn=w.txn AND k.account LIKE 'cash:%' WHERE w.client_id=$1 AND w.account='wallet' AND w.currency=$2").bind(client).bind(currency).fetch_one(c).await?)
}
