use super::{vm_fields, VM_OPS};
use crate::*;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
/// Microsoft Hyper-V qua WinRM HTTPS (Basic), chạy PowerShell và nhận JSON.
pub struct HyperV;
const SHELL: &str = "http://schemas.microsoft.com/wbem/wsman/1/windows/shell/cmd";
const RSP: &str = "http://schemas.microsoft.com/wbem/wsman/1/windows/shell";
/// Chuỗi PowerShell nháy đơn: chỉ cần nhân đôi dấu nháy (kể cả nháy cong mà PowerShell coi là nháy đơn).
fn q(s: &str) -> String {
    let mut o = String::from("'");
    for c in s.chars() { if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') { o.push(c); } o.push(c); }
    o + "'"
}
impl HyperV {
    async fn soap(c: &Ctx, action: &str, sel: &str, opt: &str, body: &str) -> Result<Value> {
        let sel = if sel.is_empty() { String::new() } else { format!(r#"<w:SelectorSet><w:Selector Name="ShellId">{sel}</w:Selector></w:SelectorSet>"#) };
        let env = format!(r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:w="http://schemas.dmtf.org/wbem/wsman/1/wsman.xsd" xmlns:r="{RSP}"><s:Header><a:To>{}/wsman</a:To><a:ReplyTo><a:Address s:mustUnderstand="true">http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous</a:Address></a:ReplyTo><w:MaxEnvelopeSize s:mustUnderstand="true">512000</w:MaxEnvelopeSize><a:MessageID>uuid:{}</a:MessageID><w:OperationTimeout>PT60S</w:OperationTimeout><w:ResourceURI s:mustUnderstand="true">{SHELL}</w:ResourceURI><a:Action s:mustUnderstand="true">{action}</a:Action>{sel}{opt}</s:Header><s:Body>{body}</s:Body></s:Envelope>"#, c.base_url(5986), uuid::Uuid::new_v4());
        let (st, t) = http::text_any(c.http()?.post(format!("{}/wsman", c.base_url(5986))).basic_auth(&c.server.username, Some(&c.server.secret)).header("content-type", "application/soap+xml;charset=UTF-8").body(env)).await?;
        if st.as_u16() == 401 { return Err(remote("WinRM từ chối đăng nhập")); }
        let v = xml::parse(&t).map_err(remote)?;
        let fault = path(&v, "Envelope.Body.Fault");
        if !fault.is_null() { return Err(remote(http::clip(&val_str(path(fault, "Reason.Text.#text"))))); }
        Ok(path(&v, "Envelope.Body").clone())
    }
    async fn ps(c: &Ctx, script: &str) -> Result<Value> {
        let full = format!("$ErrorActionPreference='Stop';$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=[Text.Encoding]::UTF8;try{{{script}}}catch{{[Console]::Error.Write($_.Exception.Message);exit 1}}");
        let enc = B64.encode(full.encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>());
        if enc.len() > 8000 { return Err(cfg_err("lệnh PowerShell quá dài")); }
        let sh = Self::soap(c, "http://schemas.xmlsoap.org/ws/2004/09/transfer/Create", "", r#"<w:OptionSet><w:Option Name="WINRS_NOPROFILE">TRUE</w:Option><w:Option Name="WINRS_CODEPAGE">65001</w:Option></w:OptionSet>"#, "<r:Shell><r:InputStreams>stdin</r:InputStreams><r:OutputStreams>stdout stderr</r:OutputStreams></r:Shell>").await?;
        let sid = val_str(path(&sh, "Shell.ShellId"));
        let run = async {
            let cmd = Self::soap(c, &format!("{RSP}/Command"), &sid, r#"<w:OptionSet><w:Option Name="WINRS_CONSOLEMODE_STDIN">TRUE</w:Option></w:OptionSet>"#, &format!("<r:CommandLine><r:Command>powershell</r:Command><r:Arguments>-NoProfile -NonInteractive -EncodedCommand {enc}</r:Arguments></r:CommandLine>")).await?;
            let cid = val_str(path(&cmd, "CommandResponse.CommandId"));
            let (mut out, mut err) = (vec![], vec![]);
            let end = tokio::time::Instant::now() + std::time::Duration::from_secs(1500);
            loop {
                let r = match Self::soap(c, &format!("{RSP}/Receive"), &sid, "", &format!(r#"<r:Receive><r:DesiredStream CommandId="{cid}">stdout stderr</r:DesiredStream></r:Receive>"#)).await {
                    Err(ModError::Remote(e)) if e.contains("OperationTimeout") || e.contains("cannot be completed within") => { if tokio::time::Instant::now() > end { return Err(ModError::Ambiguous("PowerShell quá thời gian".into())); } continue; }
                    r => r?,
                };
                let r = &r["ReceiveResponse"];
                for s in xml::list(&r["Stream"]) {
                    let b = B64.decode(val_str(&s["#text"])).unwrap_or_default();
                    if s["@Name"] == "stderr" { err.extend(b) } else { out.extend(b) }
                }
                if val_str(path(r, "CommandState.@State")).ends_with("Done") {
                    let code = val_str(path(r, "CommandState.ExitCode"));
                    let (o, e) = (String::from_utf8_lossy(&out).to_string(), String::from_utf8_lossy(&err).to_string());
                    if code != "0" { return Err(if e.contains("unable to find a virtual machine") { ModError::NotFound(http::clip(&e)) } else { remote(http::clip(&e)) }); }
                    return Ok(serde_json::from_str(o.trim_start_matches('\u{feff}').trim()).unwrap_or(json!(o.trim())));
                }
            }
        };
        let r = run.await;
        Self::soap(c, "http://schemas.xmlsoap.org/ws/2004/09/transfer/Delete", &sid, "", "").await.ok();
        r
    }
}
#[async_trait]
impl Module for HyperV {
    fn meta(&self) -> Meta {
        Meta::new("hyperv", "Microsoft Hyper-V", "vm").desc("Máy ảo thế hệ 2 qua WinRM HTTPS 5986 (Basic). Mẫu là tệp VHDX trên máy chủ.").server(vec![f("vm_path", "Thư mục máy ảo").def("C:\\ProgramData\\CMP\\VMs"), f("switch", "Virtual switch").req()])
            .product(vm_fields(vec![f("secure_boot", "Secure Boot").opts(&["MicrosoftWindows", "MicrosoftUEFICertificateAuthority", "off"]).def("MicrosoftUEFICertificateAuthority"), f("ip_count", "Số IPv4").kind("number").def(0)]))
            .ops(&[VM_OPS, &["inventory"]].concat(), &["start", "stop", "shutdown", "reboot", "snapshot_create", "snapshot_restore", "snapshot_delete"])
    }
    async fn call(&self, c: &Ctx, op: &str, a: &Value) -> Result<Outcome> {
        let name = format!("htc-{}", c.service.id);
        let n = q(&name);
        let (cpu, ram, disk) = (c.cfg_i64("cpu", 1), c.cfg_i64("ram_mb", 1024), c.cfg_i64("disk_gb", 20));
        let run = |s: String| async move { Self::ps(c, &s).await };
        Ok(match op {
            "test" => Outcome::view(run("Get-VMHost|Select-Object Name,LogicalProcessorCount,MemoryCapacity|ConvertTo-Json -Compress".into()).await?),
            "inventory" => Outcome::view(run("ConvertTo-Json -Compress @(Get-VM|%{@{remote_id=$_.Id.Guid;name=$_.Name;status=$_.State.ToString();cpu=$_.ProcessorCount;ram_mb=[int]($_.MemoryStartup/1MB)}})".into()).await?),
            "create" => {
                let base = Some(c.srv("vm_path")).filter(|s| !s.is_empty()).unwrap_or("C:\\ProgramData\\CMP\\VMs".into());
                let vh = q(&format!("{base}\\{name}\\{name}.vhdx"));
                let sb = match c.cfg_or("secure_boot", "MicrosoftUEFICertificateAuthority").as_str() { "off" => format!("Set-VMFirmware -VMName {n} -EnableSecureBoot Off;"), t => format!("Set-VMFirmware -VMName {n} -SecureBootTemplate {};", q(t)) };
                let v = run(format!("$v=Get-VM -Name {n} -ErrorAction SilentlyContinue;if(-not $v){{New-Item -ItemType Directory -Force {dir}|Out-Null;Copy-Item {tpl} {vh} -Force;if((Get-VHD {vh}).Size -lt {disk}GB){{Resize-VHD {vh} -SizeBytes {disk}GB}};$v=New-VM -Name {n} -Generation 2 -MemoryStartupBytes {ram}MB -VHDPath {vh} -Path {b} -SwitchName {sw};{sb}Set-VM -Name {n} -ProcessorCount {cpu} -StaticMemory -AutomaticStartAction Start -Notes {note}}};if($v.State -ne 'Running'){{Start-VM -Name {n}}};@{{id=$v.Id.Guid}}|ConvertTo-Json -Compress",
                    dir = q(&format!("{base}\\{name}")), tpl = q(&c.cfg("template")), b = q(&base), sw = q(&c.srv("switch")), note = q(&c.hostname()))).await?;
                Outcome { data: json!({"remote_id": v["id"]}), power: Some("running".into()), ips: c.service.ips.iter().map(|i| i.address.clone()).collect(), ..Default::default() }
            }
            "start" | "unsuspend" => { run(format!("Start-VM -Name {n}")).await?; Outcome::power("running") }
            "stop" | "suspend" => { run(format!("Stop-VM -Name {n} -TurnOff -Force")).await?; Outcome::power("stopped") }
            "shutdown" => { run(format!("Stop-VM -Name {n} -Force")).await?; Outcome::power("stopped") }
            "reboot" => { run(format!("Restart-VM -Name {n} -Force")).await?; Outcome::power("running") }
            "terminate" => { run(format!("$v=Get-VM -Name {n} -ErrorAction SilentlyContinue;if($v){{Stop-VM -Name {n} -TurnOff -Force;$d=Get-VMHardDiskDrive -VMName {n}|%{{$_.Path}};Remove-VM -Name {n} -Force;$d|%{{Remove-Item $_ -Force}}}}")).await?; Outcome::ok() }
            "change_package" => { run(format!("Stop-VM -Name {n} -Force;Set-VM -Name {n} -ProcessorCount {cpu} -MemoryStartupBytes {ram}MB;$d=(Get-VMHardDiskDrive -VMName {n}|Select-Object -First 1).Path;if((Get-VHD $d).Size -lt {disk}GB){{Resize-VHD $d -SizeBytes {disk}GB}};Start-VM -Name {n}")).await?; Outcome::power("running") }
            "status" | "usage" => {
                let v = run(format!("$v=Get-VM -Name {n};@{{state=$v.State.ToString();cpu=$v.CPUUsage;ram=$(if($v.MemoryAssigned){{100*$v.MemoryDemand/$v.MemoryAssigned}}else{{0}});ips=@($v.NetworkAdapters.IPAddresses)}}|ConvertTo-Json -Compress")).await?;
                Outcome { power: Some(if v["state"] == "Running" { "running" } else { "stopped" }.into()), ips: xml::list(&v["ips"]).iter().map(val_str).collect(), view: json!({"cpu": v["cpu"], "ram": v["ram"]}), ..Default::default() }
            }
            "snapshot_create" => { let s = format!("cmp-{}", chrono::Utc::now().timestamp()); run(format!("Checkpoint-VM -Name {n} -SnapshotName {}", q(&s))).await?; Outcome::view(json!({"remote_id": s})) }
            "snapshot_restore" => { run(format!("Restore-VMSnapshot -VMName {n} -Name {} -Confirm:$false;Start-VM -Name {n}", q(&val_str(&a["remote_id"])))).await?; Outcome::power("running") }
            "snapshot_delete" => { run(format!("Remove-VMSnapshot -VMName {n} -Name {}", q(&val_str(&a["remote_id"])))).await?; Outcome::ok() }
            o => return Err(ModError::Unsupported(o.into())),
        })
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn quoting() { assert_eq!(super::q("a'; rm ’x"), "'a''; rm ’’x'"); }
}
