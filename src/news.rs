use std::io::Read;

use anyhow::{Context, Result, ensure};

const MAX_INPUT_BYTES: u64 = 16 * 1024;

pub(super) fn read_news(input: impl Read) -> Result<String> {
    let mut text = String::new();
    input
        .take(MAX_INPUT_BYTES + 1)
        .read_to_string(&mut text)
        .context("reading UTF-8 news text from stdin")?;
    ensure!(
        text.len() as u64 <= MAX_INPUT_BYTES,
        "news text is too long"
    );
    let text = text.trim();
    ensure!(!text.is_empty(), "news text is empty");
    ensure!(text.encode_utf16().count() <= 4096, "news text is too long");
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_one_nonempty_bounded_utf8_message() {
        assert_eq!(read_news("  Новость\n".as_bytes()).unwrap(), "Новость");
        assert!(read_news(&b" \n"[..]).is_err());
        assert!(read_news(&[0xff][..]).is_err());
        assert!(read_news("🦀".repeat(2048).as_bytes()).is_ok());
        assert!(read_news("🦀".repeat(2049).as_bytes()).is_err());
    }
}
