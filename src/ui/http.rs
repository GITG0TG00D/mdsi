use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use crate::error::MdsiError;

const MAX_BODY_BYTES: usize = 262_144;

/// Minimal parsed HTTP/1.1 request for the loopback-only setup UI.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

/// Reads a single HTTP/1.1 request from `stream`, capping request bodies at `256 KiB`.
pub fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, MdsiError> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line)?;
    if n == 0 {
        return Ok(None);
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();

    let mut headers = BTreeMap::new();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        let bytes = reader.read_line(&mut line)?;
        if bytes == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse::<usize>().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }

    if content_length > MAX_BODY_BYTES {
        return Err(MdsiError::PayloadTooLarge {
            size: content_length,
            max: MAX_BODY_BYTES,
        });
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

/// HTTP/1.1 response payload for the loopback setup UI.
pub struct HttpResponse<'a> {
    pub status: u16,
    pub reason: &'static str,
    pub content_type: &'static str,
    pub body: &'a [u8],
}

/// Writes an HTTP/1.1 response with strict local security headers and closes the connection.
pub fn write_http_response(
    stream: &mut TcpStream,
    resp: HttpResponse<'_>,
) -> Result<(), MdsiError> {
    let header = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'self' 'unsafe-inline'\r\n\
         Connection: close\r\n\r\n",
        resp.status,
        resp.reason,
        resp.content_type,
        resp.body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(resp.body)?;
    stream.flush()?;
    Ok(())
}
