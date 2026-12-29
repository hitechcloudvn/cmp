//! XML -> JSON đơn giản: thuộc tính thành `@ten`, nội dung thành `#text`, thẻ lặp thành mảng, bỏ tiền tố namespace.
use quick_xml::{events::Event, Reader};
use serde_json::{Map, Value};

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
pub fn parse(s: &str) -> Result<Value, String> {
    let mut r = Reader::from_str(s);
    r.config_mut().trim_text(true);
    let mut stack: Vec<(String, Map<String, Value>)> = vec![(String::new(), Map::new())];
    let start = |e: &quick_xml::events::BytesStart| -> Result<(String, Map<String, Value>), String> {
        let mut m = Map::new();
        for a in e.attributes().flatten() {
            let k = String::from_utf8_lossy(a.key.local_name().as_ref()).to_string();
            m.insert(format!("@{k}"), Value::String(a.unescape_value().map_err(|e| e.to_string())?.to_string()));
        }
        Ok((String::from_utf8_lossy(e.local_name().as_ref()).to_string(), m))
    };
    fn close(stack: &mut Vec<(String, Map<String, Value>)>) -> Result<(), String> {
        if stack.len() < 2 {
            return Err("thẻ đóng thừa".into());
        }
        let (name, mut m) = stack.pop().unwrap();
        let v = if m.is_empty() {
            Value::String(String::new())
        } else if m.len() == 1 && m.contains_key("#text") {
            m.remove("#text").unwrap()
        } else {
            Value::Object(m)
        };
        let parent = &mut stack.last_mut().unwrap().1;
        match parent.get_mut(&name) {
            Some(Value::Array(a)) => a.push(v),
            Some(old) => {
                let prev = old.take();
                *old = Value::Array(vec![prev, v]);
            }
            None => {
                parent.insert(name, v);
            }
        }
        Ok(())
    }
    loop {
        match r.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) => stack.push(start(&e)?),
            Event::Empty(e) => {
                stack.push(start(&e)?);
                close(&mut stack)?;
            }
            Event::End(_) => close(&mut stack)?,
            Event::Text(t) => push_text(&mut stack, t.unescape().map_err(|e| e.to_string())?.to_string()),
            Event::CData(t) => push_text(&mut stack, String::from_utf8_lossy(&t).to_string()),
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err("XML chưa đóng thẻ".into());
    }
    Ok(Value::Object(stack.pop().unwrap().1))
}
fn push_text(stack: &mut [(String, Map<String, Value>)], t: String) {
    if t.is_empty() {
        return;
    }
    let m = &mut stack.last_mut().unwrap().1;
    let cur = m.get("#text").and_then(|v| v.as_str()).unwrap_or("").to_string();
    m.insert("#text".into(), Value::String(cur + &t));
}
/// Luôn trả về danh sách, dù thẻ xuất hiện 0, 1 hay nhiều lần.
pub fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Null => vec![],
        Value::Array(a) => a.clone(),
        o => vec![o.clone()],
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn xml_to_json() {
        let v = super::parse(r#"<a:r x="1"><i>1</i><i>2 &amp; 3</i><e/></a:r>"#).unwrap();
        assert_eq!(v["r"]["i"][1], "2 & 3");
        assert_eq!(v["r"]["@x"], "1");
        assert!(super::parse("<a><b></a>").is_err());
    }
}
