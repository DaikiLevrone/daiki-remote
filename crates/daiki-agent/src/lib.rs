//! Candidate native Windows agent protocol contract.
//! No network connection, credential reads, service installation or execution occurs here.
//! This is strictly an isolated parser/serializer until E2E and authorization gates pass.
pub mod operations;
use serde_json::{json, Value};
use url::Url;

pub const MAX_INBOUND_BYTES: usize = 262_144;
pub const MAX_REPLY_BYTES: usize = 900_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    pub request_id: String,
    pub operation: String,
    pub arguments: Value,
}

fn valid_identifier(s: &str, max: usize, with_hyphen: bool) -> bool {
    !s.is_empty() && s.len() <= max &&
        s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || (with_hyphen && c == b'-'))
}

/// Discard unrelated non-"invoke" envelopes, matching the existing .NET agent.
/// Reject malformed and oversized invocation messages before any dispatch.
pub fn parse_invoke(input: &[u8]) -> Result<Option<Invocation>, &'static str> {
    if input.len() > MAX_INBOUND_BYTES {
        return Err("inbound_message_too_large");
    }
    let parsed: Value = serde_json::from_slice(input).map_err(|_| "invalid_json")?;
    let object=parsed.as_object().ok_or("object_required")?;
    if object.get("kind").and_then(Value::as_str) != Some("invoke") {
        return Ok(None);
    }
    let request_id=object.get("request_id").and_then(Value::as_str)
        .ok_or("missing_request_id")?;
    if !valid_identifier(request_id,128,true) { return Err("invalid_request_id"); }
    let operation=object.get("operation").and_then(Value::as_str)
        .ok_or("missing_operation")?;
    if !valid_identifier(operation,128,false) { return Err("invalid_operation"); }
    let arguments=object.get("arguments").ok_or("missing_arguments")?;
    if !arguments.is_object() { return Err("arguments_object_required"); }
    Ok(Some(Invocation {
        request_id:request_id.to_string(),
        operation:operation.to_string(),
        arguments:arguments.clone(),
    }))
}

/// Construct an HTTPS->WSS endpoint with the same fixed path used in .NET.
/// Refuse userinfo and non-HTTPS schemes rather than forwarding credentials in URLs.
pub fn agent_endpoint(server: &str, device_id: &str) -> Result<Url, &'static str> {
    if !valid_identifier(device_id,128,true) {return Err("invalid_device_id");}
    let mut url=Url::parse(server).map_err(|_| "invalid_server")?;
    if url.scheme()!="https" || url.host_str().is_none() ||
        !url.username().is_empty() || url.password().is_some() {
        return Err("invalid_server");
    }
    url.set_scheme("wss").map_err(|_| "invalid_server_scheme")?;
    url.set_path("/api/agent/connect");
    url.set_fragment(None);
    url.set_query(None);
    url.query_pairs_mut().append_pair("device_id",device_id);
    Ok(url)
}

pub fn reply(request_id: &str, result: Option<&str>, error: Option<&str>)
    -> Result<Vec<u8>, &'static str> {
    if !valid_identifier(request_id,128,true) {return Err("invalid_request_id");}
    let envelope=json!({
        "kind":"result",
        "request_id":request_id,
        "result":result,
        "error":error,
    });
    let bytes=serde_json::to_vec(&envelope).map_err(|_| "serialize_failed")?;
    if bytes.len()>MAX_REPLY_BYTES {return Err("reply_too_large");}
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_invoke_envelope_and_argument_object() {
        let payload=br#"{"kind":"invoke","request_id":"abcd-1234","operation":"get_system_metrics","arguments":{"depth":1}}"#;
        let invoke=parse_invoke(payload).unwrap().unwrap();
        assert_eq!(invoke.request_id,"abcd-1234");
        assert_eq!(invoke.operation,"get_system_metrics");
        assert_eq!(invoke.arguments["depth"],1);
    }
    #[test]
    fn rejects_inbound_over_256k_and_invalid_json() {
        let payload=vec![b'x';MAX_INBOUND_BYTES+1];
        assert_eq!(parse_invoke(&payload).unwrap_err(),"inbound_message_too_large");
        assert_eq!(parse_invoke(b"{bad").unwrap_err(),"invalid_json");
    }
    #[test]
    fn rejects_invalid_envelopes_before_dispatch() {
        for input in [
            br#"{"kind":"invoke","request_id":"aa","operation":"run","arguments":[]}"#.as_slice(),
            br#"{"kind":"invoke","request_id":"aa","operation":"run","arguments":null}"#,
            br#"{"kind":"invoke","request_id":"aa","operation":"run shell","arguments":{}}"#,
            br#"{"kind":"invoke","request_id":"../bad","operation":"run","arguments":{}}"#,
            br#"{"kind":"invoke","request_id":"aa","operation":"run"}"#,
        ] {
            assert!(parse_invoke(input).is_err());
        }
        assert!(parse_invoke(br#"{"kind":"keepalive"}"#).unwrap().is_none());
    }
    #[test]
    fn endpoint_requires_https_without_userinfo() {
        let url=agent_endpoint("https://example.test:9443/deployment?secret=bad","daikispc-3eafb810").unwrap();
        assert_eq!(url.as_str(),"wss://example.test:9443/api/agent/connect?device_id=daikispc-3eafb810");
        for bad in [
            "http://example.test","wss://example.test","https://user@invalid.example/",
            "file:///C:/secret","not-a-url",
        ] {
            assert!(agent_endpoint(bad,"dev-1").is_err());
        }
    }
    #[test]
    fn replies_have_existing_kind_request_id_and_null_fields() {
        let bytes=reply("a1",Some("ok"),None).unwrap();
        let parsed: Value=serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed["kind"],"result");
        assert_eq!(parsed["request_id"],"a1");
        assert_eq!(parsed["result"],"ok");
        assert!(parsed["error"].is_null());
        assert_eq!(reply("a1",Some(&"x".repeat(MAX_REPLY_BYTES)),None).unwrap_err(),"reply_too_large");
    }
}


// Dispatch gate: the caller supplies the explicitly configured operation allowlist.
// No operation is executed by this library.
pub fn authorize_invoke<'a>(
    invocation: &'a Invocation,
    allowed_operations: &[&str],
) -> Result<&'a Invocation, &'static str> {
    if allowed_operations.iter().any(|op| *op == invocation.operation) {
        Ok(invocation)
    } else {
        Err("operation_not_allowed")
    }
}

#[cfg(test)]
mod authorization_tests {
    use super::*;
    #[test]
    fn deny_by_default_even_for_well_formed_invocations() {
        let inv = parse_invoke(br#"{"kind":"invoke","request_id":"r1","operation":"get_system_metrics","arguments":{}}"#)
            .unwrap().unwrap();
        assert_eq!(authorize_invoke(&inv, &[]).unwrap_err(), "operation_not_allowed");
    }
    #[test]
    fn configured_exact_allowlist_does_not_accept_prefixes_or_case_changes() {
        let allowed = ["get_system_metrics"];
        for op in ["get_system_metrics_extra", "Get_system_metrics", "start_process"] {
            let inv = Invocation { request_id: "r2".into(), operation: op.into(), arguments: json!({}) };
            assert_eq!(authorize_invoke(&inv, &allowed).unwrap_err(), "operation_not_allowed");
        }
        let inv = Invocation { request_id: "r3".into(), operation: "get_system_metrics".into(), arguments: json!({}) };
        assert!(authorize_invoke(&inv, &allowed).is_ok());
    }
}

// Regression: boundary-sized envelopes must be handled without relaxing the 256 KiB cap.
#[cfg(test)]
mod inbound_boundary_tests {
    use super::*;
    #[test]
    fn accepts_exact_limit_but_rejects_one_extra_byte() {
        let prefix = r#"{"kind":"invoke","request_id":"r1","operation":"read_file","arguments":{"padding":""#;
        let suffix = r#""}}"#;
        let padding_len = MAX_INBOUND_BYTES - prefix.len() - suffix.len();
        let payload = format!("{}{}{}", prefix, "a".repeat(padding_len), suffix);
        assert_eq!(payload.len(), MAX_INBOUND_BYTES);
        assert!(parse_invoke(payload.as_bytes()).unwrap().is_some());
        let larger = format!("{}{}{}", prefix, "a".repeat(padding_len + 1), suffix);
        assert_eq!(parse_invoke(larger.as_bytes()).unwrap_err(), "inbound_message_too_large");
    }
}

// Pure reconnect policy for a future authorized WSS service; no connections are started.
// Exponential backoff is bounded to avoid both busy loops and unbounded sleeps.
pub fn reconnect_delay_ms(failures: u32) -> u64 {
    const BASE_MS: u64 = 1_000;
    const MAX_MS: u64 = 60_000;
    let exponent = failures.saturating_sub(1).min(6);
    BASE_MS.saturating_mul(1_u64 << exponent).min(MAX_MS)
}

#[cfg(test)]
mod reconnect_tests {
    use super::*;
    #[test]
    fn reconnect_backoff_is_bounded_and_monotonic() {
        assert_eq!(reconnect_delay_ms(0), 1000);
        assert_eq!(reconnect_delay_ms(1), 1000);
        assert_eq!(reconnect_delay_ms(2), 2000);
        assert_eq!(reconnect_delay_ms(3), 4000);
        assert_eq!(reconnect_delay_ms(7), 60000);
        assert_eq!(reconnect_delay_ms(u32::MAX), 60000);
        for n in 0..100 { assert!(reconnect_delay_ms(n+1) >= reconnect_delay_ms(n)); }
    }
}

// Regression QA: malformed UTF-8, JSON root and oversized keepalive are fail-closed.
#[cfg(test)]
mod malformed_frame_tests {
    use super::*;
    #[test]
    fn malformed_utf8_and_nonobject_root_are_rejected() {
        assert_eq!(parse_invoke(&[0xff, 0xfe]).unwrap_err(), "invalid_json");
        assert_eq!(parse_invoke(br#"[]"#).unwrap_err(), "object_required");
    }
    #[test]
    fn oversized_noninvoke_frame_is_rejected_before_kind_filter() {
        let mut payload = br#"{"kind":"keepalive","padding":""#.to_vec();
        payload.extend(std::iter::repeat(b'a').take(MAX_INBOUND_BYTES));
        payload.extend_from_slice(br#""}"#);
        assert_eq!(parse_invoke(&payload).unwrap_err(), "inbound_message_too_large");
    }
}

// QA 024: result envelope must enforce its serialized-byte limit, not only payload length.
#[cfg(test)]
mod reply_boundary_qa024 {
    use super::*;
    #[test]
    fn serialized_reply_limit_is_enforced_at_boundary() {
        let overhead = reply("r1", Some(""), None).unwrap().len();
        assert!(overhead < MAX_REPLY_BYTES);
        let exact = reply("r1", Some(&"a".repeat(MAX_REPLY_BYTES - overhead)), None).unwrap();
        assert_eq!(exact.len(), MAX_REPLY_BYTES);
        assert_eq!(reply("r1", Some(&"a".repeat(MAX_REPLY_BYTES - overhead + 1)), None).unwrap_err(), "reply_too_large");
    }
}

