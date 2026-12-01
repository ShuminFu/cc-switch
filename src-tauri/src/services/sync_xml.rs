//! Minimal XML record extraction for WebDAV `PROPFIND` multistatus and S3
//! `ListObjectsV2` responses (FEAT-07 shared projects).
//!
//! Namespace prefixes are ignored (only local names are compared): servers use
//! `D:`, `d:`, `lp1:` or a default namespace interchangeably.

use std::collections::BTreeMap;

use quick_xml::events::Event;
use quick_xml::Reader;

/// One element named `record` (by local name), with the text of the listed
/// descendant `fields`. An empty field element (`<collection/>`) is recorded
/// with an empty string, so presence checks work.
pub(crate) type XmlRecord = BTreeMap<String, String>;

pub(crate) fn records(xml: &[u8], record: &str, fields: &[&str]) -> Result<Vec<XmlRecord>, String> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut depth: usize = 0;
    // Depth of the record element we are inside (None = outside any record)
    let mut record_depth: Option<usize> = None;
    let mut current = XmlRecord::new();
    // Field whose text is being collected, with its element depth
    let mut field: Option<(String, usize)> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Err(e) => return Err(format!("invalid XML at {}: {e}", reader.buffer_position())),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                depth += 1;
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if record_depth.is_none() {
                    if name == record {
                        record_depth = Some(depth);
                        current = XmlRecord::new();
                    }
                } else if field.is_none() && fields.contains(&name.as_str()) {
                    current.entry(name.clone()).or_default();
                    field = Some((name, depth));
                }
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if record_depth.is_some() {
                    if fields.contains(&name.as_str()) {
                        current.entry(name).or_default();
                    }
                } else if name == record {
                    out.push(XmlRecord::new());
                }
            }
            Ok(Event::End(_)) => {
                if matches!(&field, Some((_, d)) if *d == depth) {
                    field = None;
                }
                if record_depth == Some(depth) {
                    record_depth = None;
                    let done = std::mem::take(&mut current)
                        .into_iter()
                        .map(|(k, v)| (k, v.trim().to_string()))
                        .collect();
                    out.push(done);
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Text(t)) => {
                if let Some((name, _)) = &field {
                    let text = t.decode().map_err(|e| format!("invalid XML text: {e}"))?;
                    current.entry(name.clone()).or_default().push_str(&text);
                }
            }
            Ok(Event::CData(t)) => {
                if let Some((name, _)) = &field {
                    let text = t.decode().map_err(|e| format!("invalid XML CDATA: {e}"))?;
                    current.entry(name.clone()).or_default().push_str(&text);
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((name, _)) = &field {
                    let resolved = match r.resolve_char_ref() {
                        Ok(Some(ch)) => ch.to_string(),
                        _ => {
                            let raw = r.decode().map_err(|e| format!("invalid XML: {e}"))?;
                            quick_xml::escape::unescape(&format!("&{raw};"))
                                .map(|c| c.into_owned())
                                .unwrap_or_default()
                        }
                    };
                    current.entry(name.clone()).or_default().push_str(&resolved);
                }
            }
            Ok(_) => {}
        }
        buf.clear();
    }
    if depth != 0 {
        return Err("invalid XML: unexpected end of document".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_records_ignoring_namespace_prefixes() {
        let xml = br#"<?xml version="1.0"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/shared-projects/</D:href>
    <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
  </D:response>
  <response xmlns="DAV:">
    <href>/dav/shared-projects/Team%20A.json</href>
    <propstat><prop>
      <resourcetype/>
      <getcontentlength>42</getcontentlength>
      <getlastmodified>Tue, 01 Dec 2026 10:00:00 GMT</getlastmodified>
    </prop></propstat>
  </response>
</D:multistatus>"#;
        let recs = records(
            xml,
            "response",
            &["href", "collection", "getcontentlength", "getlastmodified"],
        )
        .unwrap();
        assert_eq!(recs.len(), 2);
        assert!(recs[0].contains_key("collection"));
        assert_eq!(recs[1]["href"], "/dav/shared-projects/Team%20A.json");
        assert_eq!(recs[1]["getcontentlength"], "42");
        assert!(!recs[1].contains_key("collection"));
    }

    #[test]
    fn resolves_entities_and_keeps_inner_spaces() {
        let xml = b"<r><Contents><Key>a &amp; b&#x21;.json</Key></Contents><IsTruncated>false</IsTruncated></r>";
        let recs = records(xml, "Contents", &["Key"]).unwrap();
        assert_eq!(recs[0]["Key"], "a & b!.json");
        let top = records(xml, "r", &["IsTruncated", "NextContinuationToken"]).unwrap();
        assert_eq!(top[0]["IsTruncated"], "false");
        assert!(!top[0].contains_key("NextContinuationToken"));
    }

    #[test]
    fn malformed_xml_is_an_error() {
        assert!(records(b"<a><b></a>", "b", &[]).is_err());
        assert!(records(b"<a><b>", "b", &[]).is_err());
    }
}
