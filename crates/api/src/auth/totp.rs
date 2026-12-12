//! TOTP (RFC 6238): the six digits an authenticator app shows for a shared secret.
//!
//! SHA-1, 6 digits, a 30-second step, and one step of drift either way — what every
//! authenticator app assumes by default, so the `otpauth://` URI can leave those
//! three parameters out of the user's hands.

use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use sha1::Sha1;

const DIGITS: u32 = 6;
const STEP: u64 = 30;
/// RFC 4648 base32, no padding: what the `secret=` parameter expects.
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// A fresh shared secret: 20 random bytes, base32.
pub fn secret() -> String {
    let mut bytes = [0u8; 20];
    OsRng.fill_bytes(&mut bytes);
    base32(&bytes)
}

/// What the QR code holds. `issuer` is the app's name, `account` the email.
pub fn uri(issuer: &str, account: &str, secret: &str) -> String {
    let issuer = encode_component(issuer);
    let account = encode_component(account);
    format!(
        "otpauth://totp/{issuer}:{account}?secret={secret}&issuer={issuer}&algorithm=SHA1&digits={DIGITS}&period={STEP}"
    )
}

/// Ten single-use recovery codes, `XXXX-XXXX`. The caller stores hashes of these.
pub fn recovery_codes() -> Vec<String> {
    (0..10)
        .map(|_| {
            let mut bytes = [0u8; 4];
            OsRng.fill_bytes(&mut bytes);
            let hex = hex::encode(bytes).to_uppercase();
            format!("{}-{}", &hex[..4], &hex[4..])
        })
        .collect()
}

/// Ignore case, spaces and dashes: codes are typed off a screen.
pub fn normalise(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Is `code` the one for this step, the step before, or the step after?
pub fn verify(secret: &str, code: &str, unix_secs: u64) -> bool {
    let Some(key) = unbase32(secret) else {
        return false;
    };
    let code = normalise(code);
    if code.len() != DIGITS as usize {
        return false;
    }
    let step = unix_secs / STEP;
    (step.saturating_sub(1)..=step + 1).any(|counter| hotp(&key, counter) == code)
}

fn hotp(key: &[u8], counter: u64) -> String {
    // HMAC accepts a key of any length, so `new_from_slice` cannot fail here.
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key).expect("any key length is allowed");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = u32::from_be_bytes([
        digest[offset],
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]) & 0x7fff_ffff;
    format!(
        "{:0width$}",
        binary % 10u32.pow(DIGITS),
        width = DIGITS as usize
    )
}

fn base32(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in bytes {
        buffer = (buffer << 8) | *byte as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

fn unbase32(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for c in text.chars().filter(|c| *c != '=') {
        let value = ALPHABET
            .iter()
            .position(|b| *b as char == c.to_ascii_uppercase())?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// Percent-encode what a URI component cannot hold: a label, a query value, a
/// fragment.
pub fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::session;

    /// RFC 6238's own vector for SHA-1: the secret "12345678901234567890" and the
    /// code for T = 59.
    #[test]
    fn the_rfc_vector_verifies_and_the_next_step_does_not() {
        let secret = base32(b"12345678901234567890");
        let key = unbase32(&secret).unwrap();
        assert_eq!(hotp(&key, 1), "287082");
        assert!(verify(&secret, "287082", 59));
        // One step of drift is tolerated, two is not.
        assert!(verify(&secret, "287082", 59 + STEP));
        assert!(!verify(&secret, "287082", 59 + 2 * STEP));
        // A wrong code, a short code, and a secret that is not base32 are all false.
        assert!(!verify(&secret, "287083", 59));
        assert!(!verify(&secret, "28708", 59));
        assert!(!verify("not base32!", "287082", 59));
    }

    #[test]
    fn a_secret_round_trips_through_base32() {
        let bytes: Vec<u8> = (0..=255u8).collect();
        assert_eq!(unbase32(&base32(&bytes)).unwrap(), bytes);
        assert_eq!(base32(&[]), "");
    }

    #[test]
    fn codes_are_typed_the_way_they_are_read() {
        assert_eq!(normalise(" ab-cd 12 "), "ABCD12");
        let codes = recovery_codes();
        assert_eq!(codes.len(), 10);
        assert!(
            codes
                .iter()
                .all(|c| c.len() == 9 && c.as_bytes()[4] == b'-')
        );
        assert_eq!(
            session::hash(&normalise("abcd-1234")),
            session::hash("ABCD1234")
        );
    }

    #[test]
    fn a_uri_carries_the_secret_and_a_safe_label() {
        let uri = uri("lazypock", "ada@example.com", "ABC234");
        assert!(uri.starts_with("otpauth://totp/lazypock:ada%40example.com?secret=ABC234"));
        assert!(uri.contains("issuer=lazypock"));
    }
}
