use std::io::Read;

pub struct Request {
    pub method: String,
    /// パーセントデコード済みで、クエリを含まない。
    pub path: String,
    pub query: Vec<(String, String)>,
    /// 名前は小文字にそろえてある。
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        for (key, value) in &self.headers {
            if key == name {
                return Some(value.as_str());
            }
        }
        None
    }

    pub fn query_param(&self, name: &str) -> Option<&str> {
        for (key, value) in &self.query {
            if key == name {
                return Some(value.as_str());
            }
        }
        None
    }

    pub fn body_text(&self) -> Option<&str> {
        std::str::from_utf8(&self.body).ok()
    }
}

#[derive(Debug, PartialEq)]
pub enum RequestError {
    /// 何も送らずに閉じられた。応答は返さない。
    Closed,
    TooLarge,
    Malformed(&'static str),
    Io,
}

const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 100;
const MAX_BODY: usize = 1024 * 1024;

pub fn read_request<R: Read>(stream: &mut R) -> Result<Request, RequestError> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(end) = find_head_end(&buffer) {
            break end;
        }
        if buffer.len() > MAX_HEAD {
            return Err(RequestError::TooLarge);
        }
        let count = match stream.read(&mut chunk) {
            Ok(count) => count,
            Err(_) => return Err(RequestError::Io),
        };
        if count == 0 {
            if buffer.is_empty() {
                return Err(RequestError::Closed);
            }
            return Err(RequestError::Malformed("リクエストが途中で切れた"));
        }
        buffer.extend_from_slice(&chunk[..count]);
    };

    let head = match std::str::from_utf8(&buffer[..head_end]) {
        Ok(head) => head,
        Err(_) => return Err(RequestError::Malformed("ヘッダがUTF-8でない")),
    };
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    if method.is_empty()
        || !target.starts_with('/')
        || !version.starts_with("HTTP/1.")
        || parts.next().is_some()
    {
        return Err(RequestError::Malformed("リクエスト行が正しくない"));
    }

    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = match line.split_once(':') {
            Some(pair) => pair,
            None => return Err(RequestError::Malformed("ヘッダ行に:が無い")),
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        if headers.len() > MAX_HEADERS {
            return Err(RequestError::TooLarge);
        }
    }

    let mut request = Request {
        method: method.to_string(),
        path: String::new(),
        query: Vec::new(),
        headers,
        body: Vec::new(),
    };
    // chunkedを読まずにContent-Lengthだけで本文を切ると、残りが次のリクエストとして解釈される危険がある。
    if request.header("transfer-encoding").is_some() {
        return Err(RequestError::Malformed("Transfer-Encodingには対応していない"));
    }
    let length = match request.header("content-length") {
        None => 0,
        Some(text) => match text.parse::<usize>() {
            Ok(length) => length,
            Err(_) => return Err(RequestError::Malformed("Content-Lengthが数値でない")),
        },
    };
    if length > MAX_BODY {
        return Err(RequestError::TooLarge);
    }

    let mut body: Vec<u8> = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let count = match stream.read(&mut chunk) {
            Ok(count) => count,
            Err(_) => return Err(RequestError::Io),
        };
        if count == 0 {
            return Err(RequestError::Malformed("本文が途中で切れた"));
        }
        body.extend_from_slice(&chunk[..count]);
    }
    body.truncate(length);
    request.body = body;

    let (raw_path, raw_query) = match target.split_once('?') {
        Some(pair) => pair,
        None => (target, ""),
    };
    request.path = match percent_decode(raw_path, false) {
        Some(path) => path,
        None => return Err(RequestError::Malformed("パスのエンコードが正しくない")),
    };
    request.query = parse_query(raw_query)?;
    Ok(request)
}

fn find_head_end(buffer: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at + 4 <= buffer.len() {
        if &buffer[at..at + 4] == b"\r\n\r\n" {
            return Some(at);
        }
        at += 1;
    }
    None
}

fn parse_query(raw: &str) -> Result<Vec<(String, String)>, RequestError> {
    let mut pairs = Vec::new();
    for part in raw.split('&') {
        if part.is_empty() {
            continue;
        }
        let (name, value) = match part.split_once('=') {
            Some(pair) => pair,
            None => (part, ""),
        };
        match (percent_decode(name, true), percent_decode(value, true)) {
            (Some(name), Some(value)) => pairs.push((name, value)),
            _ => return Err(RequestError::Malformed("クエリのエンコードが正しくない")),
        }
    }
    Ok(pairs)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `plus_as_space`はクエリ文字列のときだけ使う。パスの+は空白ではない。
pub fn percent_decode(text: &str, plus_as_space: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte == b'%' {
            let high = hex_digit(*bytes.get(at + 1)?)?;
            let low = hex_digit(*bytes.get(at + 2)?)?;
            out.push(high * 16 + low);
            at += 3;
        } else if byte == b'+' && plus_as_space {
            out.push(b' ');
            at += 1;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_post() {
        let text =
            b"POST /api/x%20y?a=1&b=%E3%81%82+c HTTP/1.1\r\nHost: h\r\nContent-Length: 4\r\n\r\nbody";
        let request = read_request(&mut &text[..]).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/api/x y");
        assert_eq!(request.query_param("b"), Some("あ c"));
        assert_eq!(request.header("host"), Some("h"));
        assert_eq!(request.body, b"body".to_vec());
    }

    #[test]
    fn refuses_bad_requests() {
        assert_eq!(read_request(&mut &b""[..]).err(), Some(RequestError::Closed));
        let chunked = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert!(read_request(&mut &chunked[..]).is_err());
        let short = b"POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc";
        assert!(read_request(&mut &short[..]).is_err());
        assert_eq!(percent_decode("%zz", false), None);
    }
}
