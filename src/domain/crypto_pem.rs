use sha2::{Digest, Sha256};

use crate::error::MdsiError;

const BEGIN_CERT: &str = "-----BEGIN CERTIFICATE-----";
const END_CERT: &str = "-----END CERTIFICATE-----";

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64_clean(input: &str) -> Result<Vec<u8>, MdsiError> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(MdsiError::Protocol(
            "invalid base64 certificate length".into(),
        ));
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = b64_val(chunk[0])
            .ok_or_else(|| MdsiError::Protocol("invalid base64 character".into()))?;
        let b = b64_val(chunk[1])
            .ok_or_else(|| MdsiError::Protocol("invalid base64 character".into()))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])
                .ok_or_else(|| MdsiError::Protocol("invalid base64 character".into()))?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])
                    .ok_or_else(|| MdsiError::Protocol("invalid base64 character".into()))?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

/// Computes the lowercase colon-delimited SHA-256 fingerprint of an X.509 PEM certificate.
pub fn pem_sha256_fingerprint(pem: &str) -> Result<String, MdsiError> {
    let start = pem
        .find(BEGIN_CERT)
        .ok_or_else(|| MdsiError::Protocol("missing PEM BEGIN CERTIFICATE header".into()))?;
    let after_start = &pem[start + BEGIN_CERT.len()..];
    let end = after_start
        .find(END_CERT)
        .ok_or_else(|| MdsiError::Protocol("missing PEM END CERTIFICATE footer".into()))?;
    let der = decode_base64_clean(&after_start[..end])?;
    let digest = Sha256::digest(&der);
    let parts: Vec<String> = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(parts.join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_pem_sha256_fingerprint_and_rejects_bad_pem() {
        // Base64("hello") == "aGVsbG8="
        let pem = "-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n";
        let fp = pem_sha256_fingerprint(pem).unwrap_or_else(|e| panic!("fp: {e}"));
        assert_eq!(
            fp,
            "2c:f2:4d:ba:5f:b0:a3:0e:26:e8:3b:2a:c5:b9:e2:9e:1b:16:1e:5c:1f:a7:42:5e:73:04:33:62:93:8b:98:24"
        );
        assert!(pem_sha256_fingerprint("not a cert").is_err());
    }
}
