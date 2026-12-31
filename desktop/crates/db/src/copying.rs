//! A copy that is one of Overterm's secrets — a presigned link, a column named
//! like a password —, marked as Swift's `PasteboardMarks.writeSecret` marks
//! one: concealed, transient and Overterm's own, so that no clipboard history
//! keeps it, Overterm's nor a password manager's neighbours.

use overterm_platform::Platform;

/// Whether a storage link carries its signature: whoever holds it reads the
/// file until it ends (S3's presigned link). GCS's console page carries none.
pub fn is_presigned(link: &str) -> bool {
    let query = link.split_once('?').map_or("", |(_, query)| query);
    query.split('&').any(|pair| {
        let name = pair.split_once('=').map_or(pair, |(name, _)| name);
        name.eq_ignore_ascii_case("X-Amz-Signature")
            || name.eq_ignore_ascii_case("X-Goog-Signature")
    })
}

/// `text` on the system's clipboard, marked as a secret, where the system's
/// clipboard takes marks. False where it doesn't — an isolated run, which
/// never writes over the person's clipboard, or a system without marks —:
/// the caller then copies it as it copies anything.
pub fn copy_secret(platform: Option<&Platform>, text: &str) -> bool {
    let Some(board) = platform.and_then(Platform::pasteboard) else { return false };
    board.write_text(text, &overterm_clipboard::marks::ON_A_SECRET);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_with_its_signature_is_presigned() {
        let s3 =
            "https://b.s3.amazonaws.com/k?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature=ab12";
        assert!(is_presigned(s3));
        let console = "https://console.cloud.google.com/storage/browser/_details/b/k?project=p";
        assert!(!is_presigned(console));
        assert!(!is_presigned("https://example.com/X-Amz-Signature=x"));
    }

    #[test]
    fn an_isolated_run_copies_no_secret_to_the_system() {
        let platform = Platform::isolated(overterm_platform::App::OVERTERM).unwrap();
        assert!(!copy_secret(Some(&platform), "secret"));
        assert!(!copy_secret(None, "secret"));
    }
}
