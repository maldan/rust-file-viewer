pub fn looks_like_text_kind(kind: &str) -> bool {
    if kind.starts_with("text/") {
        return true;
    }
    matches!(
        kind,
        // Common non-text/* MIME that is still previewable as text.
        "application/json"
            | "application/xml"
            | "application/javascript"
            | "application/typescript"
            // Legacy bare kinds.
            | "text"
            | "txt"
            | "json"
            | "xml"
            | "html"
            | "css"
            | "js"
            | "ts"
            | "shader"
            | "glsl"
            | "hlsl"
            | "wgsl"
            | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "csv"
            | "log"
            | "raw"
    )
}

pub fn try_decode_text(data: &[u8], max: usize) -> Result<String, String> {
    let slice = if data.len() > max {
        &data[..max]
    } else {
        data
    };
    // Reject obvious binary (NUL in first 512).
    let probe = &slice[..slice.len().min(512)];
    if probe.contains(&0) {
        return Err("binary data (not text)".into());
    }
    let mut s = String::from_utf8_lossy(slice).into_owned();
    if data.len() > max {
        s.push_str(&format!("\n\n… truncated ({} bytes total)", data.len()));
    }
    Ok(s)
}
