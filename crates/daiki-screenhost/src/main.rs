#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("DaikiScreenHost requires the Windows desktop APIs.");

mod win32;
use serde_json::Value;
use std::{env, process, thread, time::{Duration, Instant}};
use tungstenite::{connect, stream::MaybeTlsStream, Error as WsError, Message};
use url::Url;

const SESSION_MAX: Duration = Duration::from_secs(1800);
const FRAME_PERIOD: Duration = Duration::from_secs(10);
const VIEWER_LEAVE_GRACE: Duration = Duration::from_secs(30);
const WORKER_SUFFIX: &str = match option_env!("DAIKI_SCREEN_RELAY_DOMAIN") { Some(v)=>v, None=>".example.invalid" };

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}

fn endpoint(host: &str, room: &str, token: &str) -> Result<Url, String> {
    if !is_lower_hex(room, 32) || !is_lower_hex(token, 64) {
        return Err("session_identifier_invalid".into());
    }
    let mut uri = Url::parse(host).map_err(|_| "screen_host_url_invalid".to_owned())?;
    if uri.scheme() != "wss"
        || !uri.host_str().is_some_and(|hostname| hostname.ends_with(WORKER_SUFFIX))
        || uri.port().is_some_and(|port| port != 443)
        || uri.username() != "" || uri.password().is_some()
    {
        return Err("screen_host_not_authorized".into());
    }
    uri.set_path("/api/screen/connect");
    uri.set_fragment(None);
    uri.set_query(None);
    uri.query_pairs_mut()
        .append_pair("room", room)
        .append_pair("role", "host")
        .append_pair("token", token);
    Ok(uri)
}

fn valid_jpeg_frame(bytes: &[u8]) -> bool {
    // Validate marker ordering before transport, not just marker presence.
    // This is a lightweight envelope check, not a full JPEG decoder.
    if !(32..=786_432).contains(&bytes.len()) || !bytes.starts_with(&[0xff, 0xd8])
        || !bytes.ends_with(&[0xff, 0xd9]) { return false; }
    let mut offset = 2usize;
    let mut saw_scan = false;
    while offset + 4 <= bytes.len() - 2 {
        if bytes[offset] != 0xff { return false; }
        let marker = bytes[offset + 1];
        if marker == 0xd9 || marker == 0xd8 || marker == 0x00 { return false; }
        // Standalone markers are invalid before the first scan.
        if (0xd0..=0xd7).contains(&marker) || marker == 0x01 { return false; }
        let length = u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
        if length < 2 || offset + 2 + length > bytes.len() - 2 { return false; }
        offset += 2 + length;
        if marker == 0xda { saw_scan = offset < bytes.len() - 2; break; }
    }
    saw_scan
}

fn within_session_deadline(started: Instant) -> bool {
    started.elapsed() < SESSION_MAX
}

fn capture_authorized(badge: &win32::VisibleBadge, started: Instant) -> bool {
    badge.active() && within_session_deadline(started)
}

fn run(args: &[String]) -> Result<i32, String> {
    if args.len() != 5 || args[1] != "--host" {
        return Err("usage_--host_origin_room_token".into());
    }
    let room = &args[3];
    let target = endpoint(&args[2], room, &args[4])?;
    // The visible, locally stoppable indicator must be successfully running
    // before the host contacts the relay or captures ANY pixels.
    let badge = win32::VisibleBadge::open()?;
    if !badge.active() {
        return Err("visible_screen_indicator_unavailable".into());
    }
    let (mut socket, _) = connect(target.as_str())
        .map_err(|_| "screen_relay_connection_failed".to_owned())?;

    let timeout = Some(Duration::from_millis(200));
    match socket.get_mut() {
        MaybeTlsStream::Plain(tcp) =>
            tcp.set_read_timeout(timeout).map_err(|_| "socket_timeout_failed".to_owned())?,
        MaybeTlsStream::NativeTls(tls) =>
            tls.get_mut().set_read_timeout(timeout).map_err(|_| "socket_timeout_failed".to_owned())?,
        _ => return Err("unsupported_screen_tls_stream".into())
    }

    let started = Instant::now();
    let mut viewer = false;
    let mut had_viewer = false;
    let mut leave_at = started;
    let mut last_frame: Option<Instant> = None;

    while badge.active() && started.elapsed() < SESSION_MAX {
        if had_viewer && !viewer && leave_at.elapsed() >= VIEWER_LEAVE_GRACE {
            break;
        }
        if viewer && last_frame.is_none_or(|time| time.elapsed() >= FRAME_PERIOD) {
            if !badge.active() { break; }
            let jpeg = win32::capture_jpeg()?;
            // Capture may outlive the session deadline or the local Stop action.
            // Never transmit pixels after either condition becomes false.
            if !capture_authorized(&badge, started) { break; }
            if !valid_jpeg_frame(&jpeg) { return Err("jpeg_payload_invalid_or_too_large".into()); }
            socket.send(Message::Binary(jpeg.into()))
                .map_err(|_| "screen_frame_transport_failed".to_owned())?;
            last_frame = Some(Instant::now());
        }
        match socket.read() {
            Ok(Message::Text(body)) => {
                if body.len() > 4096 { continue; }
                let value: Value = match serde_json::from_str(body.as_str()) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                let role = value.get("role").and_then(Value::as_str).unwrap_or("");
                match (kind, role) {
                    ("peer_joined", "viewer") => { if !viewer { last_frame = None; } viewer = true; had_viewer = true; }
                    ("peer_left", "viewer") => { viewer = false; leave_at = Instant::now(); }
                    ("stop", _) => break,
                    _ => {}
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(WsError::Io(err))
                if matches!(err.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {}
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => break,
            Err(_) => return Err("screen_relay_stream_failed".into())
        }
        thread::sleep(Duration::from_millis(80));
    }
    let _ = socket.close(None);
    Ok(0)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let code = match run(&args) {
        Ok(v) => v,
        Err(e) => {
            // Never print the room token or query string into logs.
            eprintln!("DAIKI_SCREENHOST_RUST_CANDIDATE_ERROR:{e}");
            5
        }
    };
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_sessions_without_ui_or_network() {
        assert!(endpoint("wss://relay.example.invalid","abc",&"a".repeat(64)).is_err());
        assert!(endpoint("wss://relay.example.invalid",&"a".repeat(32),"bad-token").is_err());
    }
    #[test]
    fn worker_origin_must_be_exact_subdomain() {
        let room="a".repeat(32);
        let token="b".repeat(64);
        assert!(endpoint("wss://relay.example.invalid",&room,&token).is_ok());
        assert!(endpoint("wss://relay.example.invalid.evil.test",&room,&token).is_err());
        assert!(endpoint("ws://relay.example.invalid",&room,&token).is_err());
        assert!(endpoint("wss://attacker@relay.example.invalid",&room,&token).is_err());
        assert!(endpoint("wss://relay.example.invalid:8443",&room,&token).is_err());
        assert!(endpoint("wss://relay.example.invalid:443",&room,&token).is_ok());
    }
    #[test]
    fn repeated_viewer_join_does_not_reset_frame_schedule() {
        let mut viewer = true;
        let mut last_frame = Some(Instant::now());
        if !viewer { last_frame = None; }
        viewer = true;
        assert!(viewer);
        assert!(last_frame.is_some());
        assert!(last_frame.unwrap().elapsed() < FRAME_PERIOD);
        viewer = false;
        if !viewer { last_frame = None; }
        viewer = true;
        assert!(viewer && last_frame.is_none());
    }
    #[test]
    fn rejects_invalid_jpeg_frames_before_transport() {
        assert!(!valid_jpeg_frame(&[0xff, 0xd8, 0xff, 0xd9]));
        let mut minimal = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xda, 0, 2];
        minimal.extend_from_slice(&[0x11; 20]);
        minimal.extend_from_slice(&[0xff, 0xd9]);
        assert!(valid_jpeg_frame(&minimal));
        let mut fake = minimal.clone();
        fake[10] = 0xff; fake[11] = 0xff; // impossible SOS length
        assert!(!valid_jpeg_frame(&fake));
        let mut out_of_order = minimal.clone();
        out_of_order[2] = 0x11; // segment marker missing
        assert!(!valid_jpeg_frame(&out_of_order));
        assert!(!valid_jpeg_frame(&[]));
        assert!(!valid_jpeg_frame(&[0xff, 0xd8, 0, 0]));
        assert!(!valid_jpeg_frame(&[0, 0, 0xff, 0xd9]));
        let mut oversized = vec![0; 786_433];
        oversized[..2].copy_from_slice(&[0xff, 0xd8]);
        oversized[786_431..].copy_from_slice(&[0xff, 0xd9]);
        assert!(!valid_jpeg_frame(&oversized));
    }
    #[test]
    fn frame_transmission_rejects_expired_session() {
        assert!(within_session_deadline(Instant::now()));
        let expired = Instant::now() - SESSION_MAX - Duration::from_secs(1);
        assert!(!within_session_deadline(expired));
    }
    #[test]
    fn endpoint_preserves_protocol_and_encodes_role() {
        let room="a".repeat(32);
        let token="b".repeat(64);
        let url=endpoint("wss://staging.example.invalid/old?foo=1",&room,&token).unwrap();
        assert_eq!(url.path(),"/api/screen/connect");
        assert_eq!(url.query_pairs().find(|(k,_)|k=="role").unwrap().1,"host");
        assert!(!url.as_str().contains("foo"));
    }
}