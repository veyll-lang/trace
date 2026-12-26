use anyhow::{bail, Context, Result};
use std::io::{BufRead, Write};

/// Maximum permitted DAP `Content-Length` payload size (16 MiB).
pub const MAX_DAP_CONTENT_LENGTH: usize = 16 * 1024 * 1024;

/// Maximum permitted DAP header lines before `\r\n\r\n`.
pub const MAX_DAP_HEADER_LINES: usize = 64;

/// Read a single DAP message framed with `Content-Length: <n>\r\n\r\n<payload>`.
/// Returns `Ok(None)` on clean EOF.
pub fn read_dap_message<R: BufRead>(reader: &mut R) -> Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    let mut header_lines = 0usize;

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_lines += 1;
        if header_lines > MAX_DAP_HEADER_LINES {
            bail!("DAP header exceeds maximum line limit ({MAX_DAP_HEADER_LINES})");
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("Content-Length") {
                let len = v
                    .trim()
                    .parse::<usize>()
                    .context("Invalid Content-Length header")?;
                if len > MAX_DAP_CONTENT_LENGTH {
                    bail!(
                        "DAP Content-Length {len} exceeds maximum allowed ({MAX_DAP_CONTENT_LENGTH})"
                    );
                }
                content_length = Some(len);
            }
        }
    }

    let len = match content_length {
        Some(l) => l,
        None => bail!("Missing Content-Length header in DAP message"),
    };

    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let payload = String::from_utf8(buf).context("DAP payload is not valid UTF-8")?;
    Ok(Some(payload))
}

/// Write a single DAP JSON message framed with `Content-Length: <n>\r\n\r\n`.
pub fn write_dap_message<W: Write>(writer: &mut W, json: &str) -> Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n{}", json.len(), json)?;
    writer.flush()?;
    Ok(())
}
