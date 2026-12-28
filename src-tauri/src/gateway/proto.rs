use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

/// Minimal protobuf wire encoder for Antigravity's UnifiedStateSync OAuth state.
/// Field numbers taken from the installed IDE's embedded descriptors:
///   Topic { 1: data (Topic.DataEntry) }
///   Topic.DataEntry { 1: key, 2: Row }
///   Row { 1: value (bytes), 2: e_tag }
///   OAuthTokenInfo { 1: access_token, 2: token_type, 3: refresh_token,
///                    4: google.protobuf.Timestamp{1: seconds}, 6: is_gcp_tos }

pub const FAKE_ACCESS_TOKEN: &str = "byok-local-offline-token";
pub const FAKE_REFRESH_TOKEN: &str = "byok-local-offline-refresh";

fn varint(value: u64) -> Vec<u8> {
    let mut v = value;
    let mut out = Vec::new();
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

fn field(field_number: u32, wire_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(((field_number as u64) << 3) | wire_type as u64);
    out.extend_from_slice(payload);
    out
}

fn len_field(field_number: u32, payload: &[u8]) -> Vec<u8> {
    let mut inner = varint(payload.len() as u64);
    inner.extend_from_slice(payload);
    field(field_number, 2, &inner)
}

fn string_field(field_number: u32, text: &str) -> Vec<u8> {
    len_field(field_number, text.as_bytes())
}

fn bool_field(field_number: u32, value: bool) -> Vec<u8> {
    field(field_number, 0, &varint(u64::from(value)))
}

fn encode_oauth_token_info(access_token: &str, refresh_token: &str, expiry_seconds: i64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(string_field(1, access_token));
    out.extend(string_field(2, "Bearer"));
    out.extend(string_field(3, refresh_token));
    out.extend(field(4, 2, &field(1, 0, &varint(expiry_seconds as u64))));
    out.extend(bool_field(6, false));
    out
}

fn encode_data_entry(key: &str, row_value: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    inner.extend(string_field(1, key));
    inner.extend(len_field(2, &len_field(1, row_value)));
    len_field(1, &inner)
}

pub fn signed_in_context() -> Value {
    json!({
        "project": "",
        "showProjectError": false,
        "errorMessage": "",
        "ineligibleMessage": "",
        "verificationUrl": "",
        "isGcpTos": false,
        "browserOpenFailed": false,
        "appealUrl": "",
        "appealLinkText": "",
    })
}

/// Returns base64-encoded `Topic` message suitable for `antigravityUnifiedStateSync.oauthToken`.
pub fn encode_oauth_topic(
    access_token: &str,
    refresh_token: &str,
    expiry_seconds: i64,
    auth_state: &Value,
) -> String {
    let token_info = STANDARD.encode(encode_oauth_token_info(access_token, refresh_token, expiry_seconds));
    let auth_json = serde_json::to_vec(auth_state).unwrap_or_default();
    let mut topic = Vec::new();
    topic.extend(encode_data_entry("oauthTokenInfoSentinelKey", token_info.as_bytes()));
    topic.extend(encode_data_entry("authStateWithContextSentinelKey", &auth_json));
    STANDARD.encode(topic)
}

pub fn topic_contains_token(blob: &str, token: &str) -> bool {
    let Ok(decoded) = STANDARD.decode(blob) else {
        return false;
    };
    let text = String::from_utf8_lossy(&decoded);
    // Decode embedded sentinel base64 payloads and look for the access token.
    for candidate in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '+' && c != '/' && c != '=') {
        if candidate.len() < 20 {
            continue;
        }
        if let Ok(bytes) = STANDARD.decode(candidate) {
            if bytes.windows(token.len()).any(|w| w == token.as_bytes()) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_roundtrip_detects_token() {
        let blob = encode_oauth_topic(
            FAKE_ACCESS_TOKEN,
            FAKE_REFRESH_TOKEN,
            1_900_000_000,
            &json!({"state": "signedIn", "context": signed_in_context()}),
        );
        assert!(topic_contains_token(&blob, FAKE_ACCESS_TOKEN));
        assert!(!topic_contains_token(&blob, "some-other-token"));
    }
}
