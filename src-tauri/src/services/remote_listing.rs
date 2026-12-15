//! Parsers for the directory listings that the sync orphan sweep reads
//! (CCS-225): a WebDAV `PROPFIND` multistatus and an S3 `ListObjectsV2` page,
//! and the object metadata of a HEAD response.
//!
//! Both are small, flat XML documents, so a minimal scanner is enough: element
//! names are compared without their namespace prefix (`D:`, `d:`, `ns0:` or a
//! default namespace), text is unescaped (predefined and numeric entities,
//! CDATA), and anything malformed ends the scan instead of failing.

use chrono::{DateTime, Utc};

/// What a HEAD response says about an object (WebDAV and S3 alike).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ObjectHead {
    pub etag: Option<String>,
    /// `Content-Length`.
    pub size: Option<u64>,
    /// `Last-Modified`.
    pub last_modified: Option<DateTime<Utc>>,
}

impl ObjectHead {
    pub(crate) fn from_headers(headers: &reqwest::header::HeaderMap) -> Self {
        let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
        Self {
            etag: text(reqwest::header::ETAG).map(str::to_string),
            size: text(reqwest::header::CONTENT_LENGTH).and_then(|v| v.trim().parse().ok()),
            last_modified: text(reqwest::header::LAST_MODIFIED).and_then(parse_http_date),
        }
    }
}

/// One member of a WebDAV collection listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DavMember {
    pub href: String,
    pub last_modified: Option<String>,
    pub is_collection: bool,
}

/// One page of an S3 `ListObjectsV2` response.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ListObjectsPage {
    /// `(key, LastModified)` of every object on the page.
    pub objects: Vec<(String, Option<String>)>,
    /// Set when the listing is truncated and continues with this token.
    pub next_continuation_token: Option<String>,
}

/// Members of a `PROPFIND` (Depth: 1) multistatus response.
pub(crate) fn parse_propfind_members(xml: &str) -> Vec<DavMember> {
    xml_records(xml, "response", &["href", "getlastmodified", "collection"])
        .into_iter()
        .filter_map(|mut fields| {
            let is_collection = fields[2].is_some();
            let last_modified = fields[1].take().filter(|v| !v.is_empty());
            let href = fields[0].take().filter(|v| !v.is_empty())?;
            Some(DavMember {
                href,
                last_modified,
                is_collection,
            })
        })
        .collect()
}

/// Objects and continuation of one `ListObjectsV2` page.
pub(crate) fn parse_list_objects_v2(xml: &str) -> ListObjectsPage {
    let objects = xml_records(xml, "Contents", &["Key", "LastModified"])
        .into_iter()
        .filter_map(|mut fields| {
            let last_modified = fields[1].take().filter(|v| !v.is_empty());
            Some((fields[0].take().filter(|v| !v.is_empty())?, last_modified))
        })
        .collect();
    let next_continuation_token = xml_records(
        xml,
        "ListBucketResult",
        &["IsTruncated", "NextContinuationToken"],
    )
    .into_iter()
    .next()
    .and_then(|mut fields| {
        let truncated = fields[0]
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        fields[1]
            .take()
            .filter(|token| truncated && !token.is_empty())
    });
    ListObjectsPage {
        objects,
        next_continuation_token,
    }
}

/// HTTP-date (`getlastmodified`, e.g. `Tue, 15 Dec 2026 09:52:01 GMT`).
pub(crate) fn parse_http_date(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc2822(value.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// ISO 8601 timestamp (`LastModified`, e.g. `2026-12-15T09:52:45.000Z`).
pub(crate) fn parse_iso_date(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Decode `%XX` escapes (a malformed escape is kept as is), lossily as UTF-8.
pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// For every `record` element, the text of the first descendant element named
/// like each of `fields` (`Some("")` for an empty or self-closing one).
fn xml_records(xml: &str, record: &str, fields: &[&str]) -> Vec<Vec<Option<String>>> {
    let mut records = Vec::new();
    let mut current: Option<Vec<Option<String>>> = None;
    let mut capture: Option<(usize, String)> = None;
    let mut rest = xml;

    while let Some(lt) = rest.find('<') {
        if let Some((_, text)) = capture.as_mut() {
            text.push_str(&unescape(&rest[..lt]));
        }
        rest = &rest[lt..];

        if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else { break };
            rest = &after[end + 3..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let Some(end) = after.find("]]>") else { break };
            if let Some((_, text)) = capture.as_mut() {
                text.push_str(&after[..end]);
            }
            rest = &after[end + 3..];
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }

        let closing = tag.starts_with('/');
        let self_closing = !closing && tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .trim_end_matches('/')
            .split(|c: char| c.is_ascii_whitespace())
            .next()
            .unwrap_or_default();
        let local = name.rsplit(':').next().unwrap_or(name);

        if local == record {
            if closing {
                if let Some(done) = current.take() {
                    records.push(done);
                }
                capture = None;
            } else if self_closing {
                records.push(vec![None; fields.len()]);
            } else {
                current = Some(vec![None; fields.len()]);
                capture = None;
            }
            continue;
        }
        let Some(values) = current.as_mut() else {
            continue;
        };
        let Some(index) = fields.iter().position(|field| *field == local) else {
            continue;
        };
        if closing {
            if let Some((open, text)) = capture.take() {
                if open == index && values[index].is_none() {
                    values[index] = Some(text.trim().to_string());
                } else {
                    capture = Some((open, text));
                }
            }
        } else if self_closing {
            values[index].get_or_insert_with(String::new);
        } else if capture.is_none() && values[index].is_none() {
            capture = Some((index, String::new()));
        }
    }
    records
}

/// Replace the predefined and numeric character references.
fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').and_then(|semi| {
            let entity = &rest[1..semi];
            let ch = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| entity.strip_prefix('#')?.parse::<u32>().ok())
                    .and_then(char::from_u32),
            };
            ch.map(|ch| (ch, semi))
        });
        match decoded {
            Some((ch, semi)) => {
                out.push(ch);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propfind_members_are_read_with_any_namespace_prefix() {
        // WsgiDAV style: `ns0:` prefix, `<collection />` with a space.
        let wsgidav = r#"<?xml version="1.0" encoding="utf-8" ?>
<ns0:multistatus xmlns:ns0="DAV:"><ns0:response><ns0:href>/dav/artifacts/</ns0:href>
<ns0:propstat><ns0:prop><ns0:resourcetype><ns0:collection /></ns0:resourcetype>
<ns0:getlastmodified>Tue, 15 Dec 2026 09:52:01 GMT</ns0:getlastmodified></ns0:prop>
<ns0:status>HTTP/1.1 200 OK</ns0:status></ns0:propstat></ns0:response>
<ns0:response><ns0:href>/dav/artifacts/a%20b.sql</ns0:href><ns0:propstat><ns0:prop>
<ns0:resourcetype/><ns0:getlastmodified>Mon, 14 Dec 2026 08:00:00 GMT</ns0:getlastmodified>
</ns0:prop></ns0:propstat></ns0:response></ns0:multistatus>"#;
        assert_eq!(
            parse_propfind_members(wsgidav),
            vec![
                DavMember {
                    href: "/dav/artifacts/".to_string(),
                    last_modified: Some("Tue, 15 Dec 2026 09:52:01 GMT".to_string()),
                    is_collection: true,
                },
                DavMember {
                    href: "/dav/artifacts/a%20b.sql".to_string(),
                    last_modified: Some("Mon, 14 Dec 2026 08:00:00 GMT".to_string()),
                    is_collection: false,
                },
            ]
        );

        // Apache/Nextcloud style: `D:`/`d:` prefixes, a default namespace,
        // a comment, an entity and a CDATA section.
        let mixed = r#"<d:multistatus xmlns:d="DAV:"><!-- listing -->
<d:response><d:href>https://h/x/a&amp;b.zip</d:href><d:propstat><d:prop>
<d:getlastmodified><![CDATA[Mon, 14 Dec 2026 08:00:00 GMT]]></d:getlastmodified>
</d:prop></d:propstat></d:response>
<response xmlns="DAV:"><href>/x/c.zip</href></response></d:multistatus>"#;
        let members = parse_propfind_members(mixed);
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].href, "https://h/x/a&b.zip");
        assert_eq!(
            members[0].last_modified.as_deref(),
            Some("Mon, 14 Dec 2026 08:00:00 GMT")
        );
        assert_eq!(members[1].href, "/x/c.zip");
        assert_eq!(members[1].last_modified, None);
        assert!(!members[1].is_collection);
    }

    #[test]
    fn list_objects_pages_carry_keys_dates_and_continuation() {
        let page = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>b</Name>
<IsTruncated>true</IsTruncated>
<Contents><Key>root/artifacts/1.sql</Key><LastModified>2026-12-15T09:52:45.000Z</LastModified>
<ETag>&quot;e&quot;</ETag><Size>1</Size><Owner><ID>o</ID></Owner></Contents>
<Contents><Key>root/artifacts/a&lt;b&#x26;c&#39;.zip</Key></Contents>
<NextContinuationToken>tok/+=</NextContinuationToken></ListBucketResult>"#;
        assert_eq!(
            parse_list_objects_v2(page),
            ListObjectsPage {
                objects: vec![
                    (
                        "root/artifacts/1.sql".to_string(),
                        Some("2026-12-15T09:52:45.000Z".to_string())
                    ),
                    ("root/artifacts/a<b&c'.zip".to_string(), None),
                ],
                next_continuation_token: Some("tok/+=".to_string()),
            }
        );

        let last = "<ListBucketResult><IsTruncated>false</IsTruncated>\
                    <NextContinuationToken>stale</NextContinuationToken></ListBucketResult>";
        assert_eq!(parse_list_objects_v2(last).next_continuation_token, None);
    }

    #[test]
    fn malformed_listings_end_the_scan_without_panicking() {
        for xml in [
            "",
            "<",
            "<multistatus><response><href>/a",
            "<response><href>/a</href><!-- unterminated",
            "<response><href><![CDATA[/a</href></response>",
            "<Contents><Key>a&#xFFFFFFFF;b&#;c&bogus;</Key></Contents>",
            "<<<>>>",
        ] {
            let _ = parse_propfind_members(xml);
            let _ = parse_list_objects_v2(xml);
        }
        assert_eq!(
            parse_list_objects_v2("<Contents><Key>a&#xFFFFFFFF;b&#;c&bogus;</Key></Contents>")
                .objects,
            vec![("a&#xFFFFFFFF;b&#;c&bogus;".to_string(), None)]
        );
    }

    #[test]
    fn percent_decoding_keeps_malformed_escapes() {
        assert_eq!(percent_decode("/a%20b/%E4%BD%A0%2Fc"), "/a b/你/c");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%41%"), "A%");
    }

    #[test]
    fn listing_dates_parse_in_both_formats() {
        let expected = DateTime::parse_from_rfc3339("2026-12-15T09:52:01Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            parse_http_date("Tue, 15 Dec 2026 09:52:01 GMT"),
            Some(expected)
        );
        assert_eq!(parse_iso_date("2026-12-15T09:52:01.000Z"), Some(expected));
        assert_eq!(parse_http_date("yesterday"), None);
        assert_eq!(parse_iso_date(""), None);
    }

    #[test]
    fn head_metadata_is_read_from_the_response_headers() {
        use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH, ETAG, LAST_MODIFIED};
        let mut headers = HeaderMap::new();
        headers.insert(ETAG, HeaderValue::from_static("\"abc\""));
        headers.insert(CONTENT_LENGTH, HeaderValue::from_static(" 42 "));
        headers.insert(
            LAST_MODIFIED,
            HeaderValue::from_static("Tue, 15 Dec 2026 09:52:01 GMT"),
        );
        let head = ObjectHead::from_headers(&headers);
        assert_eq!(head.etag.as_deref(), Some("\"abc\""));
        assert_eq!(head.size, Some(42));
        assert_eq!(
            head.last_modified,
            parse_http_date("Tue, 15 Dec 2026 09:52:01 GMT")
        );
        assert!(head.last_modified.is_some());

        headers.insert(LAST_MODIFIED, HeaderValue::from_static("soon"));
        headers.remove(CONTENT_LENGTH);
        let head = ObjectHead::from_headers(&headers);
        assert_eq!((head.size, head.last_modified), (None, None));
        assert_eq!(
            ObjectHead::from_headers(&HeaderMap::new()),
            ObjectHead::default()
        );
    }
}
