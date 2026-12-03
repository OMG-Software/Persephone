//! Links in messages, opened in the user's browser only after the core asks
//! in its own window (ADR-0024).
//!
//! * The page never opens anything: it sends the link's text, and the core
//!   decides. A compromised page can therefore only ask; the user still sees
//!   the core's question with the full address.
//! * Only `http` and `https` links with a host and without a user name or
//!   password are accepted, at most [`MAX_LINK_BYTES`].
//! * The question shows the address as the `url` crate serializes it: an
//!   international host in its ASCII (punycode) form and other non-ASCII
//!   characters percent-encoded, so look-alike letters and bidirectional
//!   controls cannot disguise where the link goes. "No" is the default.

use crate::credentials::{CredentialSource, PromptError};
use persephone_core_protocol::ErrorCode;
use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use url::Url;

/// Longest link either side accepts, in bytes.
pub const MAX_LINK_BYTES: usize = 2048;

/// A character that does not belong in a link: a space, a control, or an
/// invisible or direction-changing character that could disguise one.
fn hidden(c: char) -> bool {
    c.is_control()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// The link as the core would open it, or `None` when it is refused.
pub fn checked(raw: &str) -> Option<Url> {
    if raw.len() > MAX_LINK_BYTES || raw.chars().any(hidden) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let allowed = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none();
    allowed.then_some(url)
}

/// The link a platform opener may hand to the operating system, checked
/// again where it is opened: a link [`checked`] accepts, already in the
/// form the `url` crate serializes it (as the question showed it), and
/// printable ASCII only. Anything else is `None` and opens nothing.
pub fn openable(raw: &str) -> Option<Url> {
    let url = checked(raw)?;
    (url.as_str() == raw && raw.bytes().all(|b| b.is_ascii_graphic())).then_some(url)
}

/// The question asked before a link opens: caption and message. Everything
/// shown is printable ASCII, from the serialized URL.
pub fn question(url: &Url) -> Result<(&'static str, String), PromptError> {
    let address = url.as_str();
    let host = url.host_str().ok_or(PromptError::Invalid)?;
    if !address.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(PromptError::Invalid);
    }
    let international = if host.split('.').any(|label| label.starts_with("xn--")) {
        "\n\nThe server's name uses international letters, shown here in \
         their plain form. Check that it is the site you expect: some \
         letters look alike."
    } else {
        ""
    };
    let plain = if url.scheme() == "http" {
        "\n\nThis link is not encrypted: anyone on the network can see and \
         change what the page shows."
    } else {
        ""
    };
    Ok((
        "Open this link?",
        format!(
            "{address}\n\nIt goes to the server {host}.{international}{plain}\n\n\
             Your browser connects to that server from this computer, so it \
             learns your IP address.\n\n\
             Open the link in your browser?"
        ),
    ))
}

/// Whether the core asks before it opens a checked link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// Ask in the core's own window; open only after an explicit yes.
    Ask,
    /// The account turned the question off: open at once, within the rate
    /// bound of [`Spacing`].
    Skip,
}

/// The shortest time between two links that open without a question. The
/// page is untrusted (ADR-0004), so this bounds the browser tabs a
/// compromised page can open.
pub const MIN_SPACING: Duration = Duration::from_secs(1);

/// Remembers when a link last opened without a question.
#[derive(Debug, Default)]
pub struct Spacing(Mutex<Option<Instant>>);

impl Spacing {
    /// Whether a link may open at `now`. When it may, `now` is recorded.
    /// A clock that went back counts as too soon.
    pub fn admit(&self, now: Instant) -> bool {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let allowed = last.is_none_or(|before| {
            now.checked_duration_since(before)
                .is_some_and(|gap| gap >= MIN_SPACING)
        });
        if allowed {
            *last = Some(now);
        }
        allowed
    }
}

/// Opens a checked link in the default browser: `true` when opened, `false`
/// when the user said no or closed the question. With [`Confirm::Ask`],
/// nothing opens without an explicit yes. With [`Confirm::Skip`], no
/// question is asked and a link that comes less than [`MIN_SPACING`] after
/// the last one is refused with `LimitExceeded`.
pub fn open(
    source: &dyn CredentialSource,
    url: &Url,
    confirm: Confirm,
    spacing: &Spacing,
    now: Instant,
) -> Result<bool, ErrorCode> {
    // The opener's own check, here for every platform: without the question
    // nothing else checks the printable ASCII form before the Windows shell.
    if openable(url.as_str()).is_none() {
        return Err(ErrorCode::InvalidArgument);
    }
    match confirm {
        Confirm::Ask => {
            let (caption, message) = question(url).map_err(|_| ErrorCode::InvalidArgument)?;
            match source.confirm_open_link(caption, &message) {
                Ok(true) => {}
                Ok(false) | Err(PromptError::Cancelled) => return Ok(false),
                Err(PromptError::Unsupported) => return Err(ErrorCode::Unavailable),
                Err(_) => return Err(ErrorCode::Internal),
            }
        }
        Confirm::Skip => {
            if !spacing.admit(now) {
                return Err(ErrorCode::LimitExceeded);
            }
        }
    }
    source
        .open_link(url.as_str())
        .map(|()| true)
        .map_err(|_| ErrorCode::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::Credentials;
    use std::sync::Mutex;

    /// Answers the question with `answer` and records what it asked and
    /// opened.
    struct Asker {
        answer: Result<bool, PromptError>,
        asked: Mutex<Vec<String>>,
        opened: Mutex<Vec<String>>,
    }

    impl Asker {
        fn new(answer: Result<bool, PromptError>) -> Self {
            Self {
                answer,
                asked: Mutex::default(),
                opened: Mutex::default(),
            }
        }
    }

    impl CredentialSource for Asker {
        fn ask(&self, _: &str) -> Result<Credentials, PromptError> {
            Err(PromptError::Unsupported)
        }

        fn confirm_open_link(&self, _: &str, message: &str) -> Result<bool, PromptError> {
            self.asked.lock().unwrap().push(message.to_owned());
            self.answer
        }

        fn open_link(&self, url: &str) -> Result<(), PromptError> {
            self.opened.lock().unwrap().push(url.to_owned());
            Ok(())
        }
    }

    /// GIVEN each answer to the question WHEN a link is opened THEN it opens
    /// only after an explicit yes, always after being asked, and a platform
    /// without a question opens nothing.
    #[test]
    fn given_each_answer_then_a_link_opens_only_after_yes() {
        let url = checked("https://example.org/page").unwrap();
        for (answer, expected) in [
            (Ok(true), Ok(true)),
            (Ok(false), Ok(false)),
            (Err(PromptError::Cancelled), Ok(false)),
            (Err(PromptError::Failed), Err(ErrorCode::Internal)),
            (Err(PromptError::Unsupported), Err(ErrorCode::Unavailable)),
        ] {
            let asker = Asker::new(answer);
            assert_eq!(
                open(
                    &asker,
                    &url,
                    Confirm::Ask,
                    &Spacing::default(),
                    Instant::now()
                ),
                expected,
                "{answer:?}"
            );
            assert_eq!(asker.asked.lock().unwrap().len(), 1);
            let opened = asker.opened.lock().unwrap().clone();
            if expected == Ok(true) {
                assert_eq!(opened, ["https://example.org/page"]);
            } else {
                assert!(opened.is_empty(), "{answer:?} opened {opened:?}");
            }
        }
    }

    /// GIVEN the question is off WHEN a checked link is opened THEN it opens
    /// and nothing is asked.
    #[test]
    fn given_the_question_off_then_a_link_opens_without_asking() {
        let asker = Asker::new(Ok(false));
        let url = checked("https://example.org/page").unwrap();
        let result = open(
            &asker,
            &url,
            Confirm::Skip,
            &Spacing::default(),
            Instant::now(),
        );
        assert_eq!(result, Ok(true));
        assert!(asker.asked.lock().unwrap().is_empty());
        assert_eq!(*asker.opened.lock().unwrap(), ["https://example.org/page"]);
    }

    /// GIVEN the question is off WHEN two links come less than a second
    /// apart THEN the second opens nothing and is refused, and one a second
    /// after the first opens.
    #[test]
    fn given_the_question_off_then_links_open_at_most_once_a_second() {
        let asker = Asker::new(Ok(false));
        let spacing = Spacing::default();
        let url = checked("https://example.org/page").unwrap();
        let start = Instant::now();
        let go = |at| open(&asker, &url, Confirm::Skip, &spacing, at);
        assert_eq!(go(start), Ok(true));
        assert_eq!(go(start), Err(ErrorCode::LimitExceeded));
        let almost = start + MIN_SPACING - Duration::from_millis(1);
        assert_eq!(go(almost), Err(ErrorCode::LimitExceeded));
        assert_eq!(asker.opened.lock().unwrap().len(), 1);
        // A refused request does not restart the wait.
        assert_eq!(go(start + MIN_SPACING), Ok(true));
        assert_eq!(asker.opened.lock().unwrap().len(), 2);
        assert!(asker.asked.lock().unwrap().is_empty());
    }

    /// GIVEN the question is on WHEN links come at once THEN the rate bound
    /// does not apply and each is asked.
    #[test]
    fn given_the_question_on_then_the_rate_bound_does_not_apply() {
        let asker = Asker::new(Ok(true));
        let spacing = Spacing::default();
        let url = checked("https://example.org/page").unwrap();
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(open(&asker, &url, Confirm::Ask, &spacing, now), Ok(true));
        }
        assert_eq!(asker.asked.lock().unwrap().len(), 3);
    }

    /// GIVEN the question is off WHEN a refused link is checked THEN no URL
    /// reaches the opener, so nothing opens.
    #[test]
    fn given_the_question_off_then_refused_links_never_reach_the_opener() {
        for bad in ["javascript:alert(1)", "https://user@example.org/"] {
            assert!(checked(bad).is_none(), "{bad}");
        }
    }

    /// GIVEN links of each kind WHEN checked THEN only http and https links
    /// with a host and no credentials, without spaces or controls and within
    /// the limit, are accepted.
    #[test]
    fn given_links_then_only_plain_web_links_are_accepted() {
        for good in [
            "https://example.org/a?b=c#d",
            "http://example.org",
            "https://[2001:db8::1]/",
        ] {
            assert!(checked(good).is_some(), "{good}");
        }
        for bad in [
            "javascript:alert(1)",
            "file:///C:/Windows/System32/calc.exe",
            "mxc://example.org/abc",
            "data:text/html,<b>x</b>",
            "https://user:secret@example.org/",
            "https://user@example.org/",
            "https://",
            "https://example.org/a b",
            "https://example.org/\u{202E}",
            "ms-settings:privacy",
            "",
        ] {
            assert!(checked(bad).is_none(), "{bad:?}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK_BYTES));
        assert!(checked(&long).is_none());
    }

    /// GIVEN links handed to an opener WHEN checked again THEN only a
    /// checked link in its serialized, printable ASCII form is opened; the
    /// raw text of an international or unnormalized link, and every link
    /// `checked` refuses, are not.
    #[test]
    fn given_links_at_the_opener_then_only_serialized_checked_links_open() {
        for good in [
            "https://example.org/a?b=c#d",
            "http://example.org/",
            "https://xn--pple-43d.com/login",
            "https://example.org/caf%C3%A9",
        ] {
            assert_eq!(openable(good).map(String::from), Some(good.to_owned()));
        }
        // What `links::open` and OIDC sign-in hand over: a serialized URL.
        let serialized = checked("https://\u{0430}pple.com/caf\u{e9}").unwrap();
        assert!(openable(serialized.as_str()).is_some());
        for bad in [
            "https://\u{0430}pple.com/login",
            "https://example.org/caf\u{e9}",
            "HTTPS://EXAMPLE.ORG/",
            "https://example.org",
            "https://example.org/a b",
            "https://example.org/\u{202E}",
            "https://user@example.org/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "",
        ] {
            assert!(openable(bad).is_none(), "{bad:?}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK_BYTES));
        assert!(openable(&long).is_none());
    }

    /// GIVEN a look-alike international host and a plain-HTTP link WHEN the
    /// question is made THEN the address shows in ASCII, punycode host
    /// included, with a warning for each, and nothing non-ASCII is shown.
    #[test]
    fn given_disguised_links_then_the_question_shows_their_plain_form() {
        // "аpple.com" with a Cyrillic "а".
        let url = checked("https://\u{0430}pple.com/login").unwrap();
        let (caption, message) = question(&url).unwrap();
        assert_eq!(caption, "Open this link?");
        assert!(
            message.starts_with("https://xn--pple-43d.com/login"),
            "{message}"
        );
        assert!(message.contains("server xn--pple-43d.com"));
        assert!(message.contains("international letters"));
        assert!(message.is_ascii());

        let (_, message) = question(&checked("http://example.org/caf\u{e9}").unwrap()).unwrap();
        assert!(message.contains("http://example.org/caf%C3%A9"));
        assert!(message.contains("not encrypted"));

        let (_, message) = question(&checked("https://example.org/").unwrap()).unwrap();
        assert!(!message.contains("international") && !message.contains("not encrypted"));
    }
}
