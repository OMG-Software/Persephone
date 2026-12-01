//! Markdown in messages (ADR-0075).
//!
//! * Received: [`blocks`] parses the projected body of a message that the
//!   sender marked as formatted into the page's closed [`TextBlock`] tree.
//!   The event's HTML (`formatted_body`) is never read. HTML in the Markdown
//!   becomes text; an image becomes a link with its alt text; a link keeps
//!   its target only when [`links::checked`] accepts it. Nothing is fetched.
//! * The tree is bounded while it is built: at most [`TEXT_DEPTH_MAX`]
//!   nested quotes and lists (deeper ones are flattened into that level),
//!   [`MAX_TEXT_NODES`] nodes and [`MAX_TEXT_JSON_BYTES`] of estimated JSON.
//!   A body over a limit has no tree, and the page shows it as plain text.
//! * Sent: [`html`] writes the formatted body of the user's text with the
//!   same parser and options, or gives `None` when the text has no
//!   formatting or when the body and the HTML together pass
//!   [`MAX_SENT_TEXT_BYTES`]. The same rules apply: HTML becomes escaped
//!   text, an image a link, and a refused link its text.
//! * A soft line break is a line break both ways, as in other chat clients.

use crate::links;
use persephone_contracts::{TEXT_DEPTH_MAX, TextBlock, TextListItem, TextMark, TextSpan};
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::borrow::Cow;

/// Most blocks, list items and spans in one message's tree.
pub const MAX_TEXT_NODES: usize = 1024;
/// Most bytes one message's tree may take as JSON. Together with the body
/// (at most `views::MAX_BODY_BYTES`, 32 KiB as JSON), one message item
/// stays well inside a page (`views::MAX_PAGE_BYTES`).
pub const MAX_TEXT_JSON_BYTES: usize = 32 * 1024;
/// Most bytes of `body` and `formatted_body` together in a sent message:
/// the plain message limit, so a formatted event is never larger than the
/// largest plain one.
pub const MAX_SENT_TEXT_BYTES: usize = persephone_core_protocol::MAX_MESSAGE_BYTES;

// The JSON a node takes besides its text, at most: the field names, the
// kind, the brackets and a comma. Text and links count twice, because
// JSON writes a quote, a backslash, a tab or a newline with two bytes, and
// a projected body has no other control characters.
const SPAN_JSON_BYTES: usize = 52;
const MARK_JSON_BYTES: usize = 11;
const BREAK_JSON_BYTES: usize = 18;
const BLOCK_JSON_BYTES: usize = 48;
const ITEM_JSON_BYTES: usize = 16;

/// Whether `c` is a control character a body may not keep: all but tab and
/// newline (`views::project_body`).
fn hidden_control(c: char) -> bool {
    c.is_control() && c != '\n' && c != '\t'
}

/// `text` with each control character [`hidden_control`] names replaced by
/// U+FFFD. The body is projected already, but a character reference such
/// as `&#7;` names a control character the parser then writes out.
fn projected(text: &str) -> Cow<'_, str> {
    if text.chars().any(hidden_control) {
        Cow::Owned(
            text.chars()
                .map(|c| if hidden_control(c) { '\u{FFFD}' } else { c })
                .collect(),
        )
    } else {
        Cow::Borrowed(text)
    }
}

/// The one parser setup for both directions: CommonMark with strikethrough.
/// Tables, task lists, footnotes, math and heading attributes stay off, so
/// their text stays as written.
fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH)
}

/// `body` (already projected, see `views::project_body`) as formatted
/// blocks, or `None` when it is empty or over a limit.
pub fn blocks(body: &str) -> Option<Vec<TextBlock>> {
    let mut tree = Tree::default();
    for event in parser(body) {
        tree.event(event).ok()?;
    }
    tree.finish().ok()
}

/// The tree passed a limit.
struct Over;

/// A quote, list or list item that is open.
enum Open {
    Quote(Vec<TextBlock>),
    List {
        start: Option<u32>,
        items: Vec<TextListItem>,
    },
    Item(Vec<TextBlock>),
}

/// The paragraph, heading or code block being filled.
enum Leaf {
    Paragraph(Vec<TextSpan>),
    Heading(u8, Vec<TextSpan>),
    Code(String),
}

/// A link or image that is open.
struct OpenLink {
    /// The checked target; `None` when refused or inside another link.
    target: Option<String>,
    /// The sender's target as written, shown when the link has no text.
    written: String,
    /// The spans written before it opened.
    spans_before: usize,
}

#[derive(Default)]
struct Tree {
    root: Vec<TextBlock>,
    /// Open containers, outermost first.
    open: Vec<Open>,
    /// One entry for each quote, list or item started and not ended: true
    /// when it is in `open`, false when it was flattened.
    kept: Vec<bool>,
    leaf: Option<Leaf>,
    strong: usize,
    emphasis: usize,
    strike: usize,
    links: Vec<OpenLink>,
    /// Text spans written so far, to see whether a link had any text.
    spans: usize,
    /// An HTML line ended: the next text in the leaf starts a new line.
    pending_break: bool,
    nodes: usize,
    json_bytes: usize,
}

impl Tree {
    fn event(&mut self, event: Event<'_>) -> Result<(), Over> {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(end) => self.end(end),
            Event::Text(text) => self.text(&text, false),
            Event::Code(text) => self.text(&text, true),
            Event::Html(text) | Event::InlineHtml(text) => self.html(&text),
            Event::SoftBreak | Event::HardBreak => self.line_break(),
            Event::Rule => {
                self.close_leaf()?;
                self.push_block(TextBlock::Rule {})
            }
            // Not enabled; kept as text should the parser give them.
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => {
                self.text(&text, false)
            }
            Event::TaskListMarker(done) => self.text(if done { "[x] " } else { "[ ] " }, false),
        }
    }

    fn start(&mut self, tag: Tag<'_>) -> Result<(), Over> {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => self.open_leaf(Leaf::Paragraph(Vec::new())),
            Tag::Heading { level, .. } => self.open_leaf(Leaf::Heading(level as u8, Vec::new())),
            Tag::CodeBlock(_) => self.open_leaf(Leaf::Code(String::new())),
            Tag::BlockQuote(_) => self.open_container(Open::Quote(Vec::new())),
            Tag::List(start) => self.open_container(Open::List {
                start: start.map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
                items: Vec::new(),
            }),
            Tag::Item => self.open_container(Open::Item(Vec::new())),
            Tag::Emphasis => {
                self.emphasis += 1;
                Ok(())
            }
            Tag::Strong => {
                self.strong += 1;
                Ok(())
            }
            Tag::Strikethrough => {
                self.strike += 1;
                Ok(())
            }
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                // A link inside a link (an image in a link) takes the outer
                // one's target, so one piece of text never has two.
                let target = if self.links.is_empty() {
                    links::checked(&dest_url).map(|_| dest_url.to_string())
                } else {
                    None
                };
                self.charge(0, 2 * dest_url.len())?;
                self.links.push(OpenLink {
                    target,
                    written: dest_url.to_string(),
                    spans_before: self.spans,
                });
                Ok(())
            }
            // Not enabled: tables, footnotes, definition lists, metadata,
            // superscript and subscript. Their content stays in place.
            _ => Ok(()),
        }
    }

    fn end(&mut self, end: TagEnd) -> Result<(), Over> {
        match end {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::HtmlBlock => {
                self.close_leaf()
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item => {
                self.close_leaf()?;
                self.close_container()
            }
            TagEnd::Emphasis => {
                self.emphasis = self.emphasis.saturating_sub(1);
                Ok(())
            }
            TagEnd::Strong => {
                self.strong = self.strong.saturating_sub(1);
                Ok(())
            }
            TagEnd::Strikethrough => {
                self.strike = self.strike.saturating_sub(1);
                Ok(())
            }
            TagEnd::Link | TagEnd::Image => {
                let Some(link) = self.links.pop() else {
                    return Ok(());
                };
                // A link or image with no text shows its target as written,
                // with the target it would have had (pushed back for that).
                if self.spans == link.spans_before && !link.written.is_empty() {
                    let written = link.written.clone();
                    self.links.push(link);
                    self.text(&written, false)?;
                    self.links.pop();
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Adds one node of `json` bytes and `text` bytes of text.
    fn charge(&mut self, json: usize, text: usize) -> Result<(), Over> {
        self.nodes += usize::from(json > 0);
        self.json_bytes = self.json_bytes.saturating_add(json).saturating_add(text);
        if self.nodes > MAX_TEXT_NODES || self.json_bytes > MAX_TEXT_JSON_BYTES {
            Err(Over)
        } else {
            Ok(())
        }
    }

    fn marks(&self, code: bool) -> Vec<TextMark> {
        [
            (self.strong > 0, TextMark::Strong),
            (self.emphasis > 0, TextMark::Emphasis),
            (self.strike > 0, TextMark::Strike),
            (code, TextMark::Code),
        ]
        .into_iter()
        .filter_map(|(on, mark)| on.then_some(mark))
        .collect()
    }

    fn text(&mut self, text: &str, code: bool) -> Result<(), Over> {
        if text.is_empty() {
            return Ok(());
        }
        // Counted and stored as projected, so the JSON estimate holds.
        let text = &*projected(text);
        if let Some(Leaf::Code(code_text)) = &mut self.leaf {
            code_text.push_str(text);
            return self.charge(0, 2 * text.len());
        }
        if self.pending_break {
            self.pending_break = false;
            self.line_break()?;
        }
        let marks = self.marks(code);
        let link = self.links.first().and_then(|link| link.target.clone());
        self.spans += 1;
        let spans = self.leaf_spans()?;
        if let Some(TextSpan::Text {
            text: last,
            marks: last_marks,
            link: last_link,
        }) = spans.last_mut()
            && *last_marks == marks
            && *last_link == link
        {
            last.push_str(text);
            return self.charge(0, 2 * text.len());
        }
        let json = SPAN_JSON_BYTES + MARK_JSON_BYTES * marks.len();
        let link_bytes = link.as_ref().map_or(0, |link| 2 * link.len());
        spans.push(TextSpan::Text {
            text: text.to_owned(),
            marks,
            link,
        });
        self.charge(json, 2 * text.len() + link_bytes)
    }

    /// HTML from the sender: kept as the text they typed, line by line.
    fn html(&mut self, text: &str) -> Result<(), Over> {
        let (text, ends_line) = match text.strip_suffix('\n') {
            Some(line) => (line, true),
            None => (text, false),
        };
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                self.line_break()?;
            }
            self.text(line, false)?;
        }
        self.pending_break = ends_line;
        Ok(())
    }

    fn line_break(&mut self) -> Result<(), Over> {
        self.pending_break = false;
        if let Some(Leaf::Code(code)) = &mut self.leaf {
            code.push('\n');
            return self.charge(0, 2);
        }
        self.leaf_spans()?.push(TextSpan::Break {});
        self.charge(BREAK_JSON_BYTES, 0)
    }

    /// The spans of the open paragraph or heading; text outside one (a
    /// tight list item) opens a paragraph.
    fn leaf_spans(&mut self) -> Result<&mut Vec<TextSpan>, Over> {
        if !matches!(self.leaf, Some(Leaf::Paragraph(_) | Leaf::Heading(..))) {
            self.open_leaf(Leaf::Paragraph(Vec::new()))?;
        }
        match &mut self.leaf {
            Some(Leaf::Paragraph(spans) | Leaf::Heading(_, spans)) => Ok(spans),
            _ => Err(Over),
        }
    }

    fn open_leaf(&mut self, leaf: Leaf) -> Result<(), Over> {
        self.close_leaf()?;
        self.leaf = Some(leaf);
        Ok(())
    }

    fn close_leaf(&mut self) -> Result<(), Over> {
        self.pending_break = false;
        let block = match self.leaf.take() {
            None => return Ok(()),
            Some(Leaf::Paragraph(mut spans)) => {
                trim_breaks(&mut spans);
                if spans.is_empty() {
                    return Ok(());
                }
                TextBlock::Paragraph { spans }
            }
            Some(Leaf::Heading(level, mut spans)) => {
                trim_breaks(&mut spans);
                TextBlock::Heading {
                    level: level.clamp(1, 6),
                    spans,
                }
            }
            Some(Leaf::Code(mut text)) => {
                if text.ends_with('\n') {
                    text.pop();
                }
                TextBlock::Code { text }
            }
        };
        self.push_block(block)
    }

    fn depth(&self) -> usize {
        self.open
            .iter()
            .filter(|open| matches!(open, Open::Quote(_) | Open::List { .. }))
            .count()
    }

    fn open_container(&mut self, open: Open) -> Result<(), Over> {
        self.close_leaf()?;
        let keep = match open {
            // An item belongs in the list that holds it; when that list was
            // flattened, so is the item.
            Open::Item(_) => matches!(self.open.last(), Some(Open::List { .. })),
            _ => self.depth() < TEXT_DEPTH_MAX,
        };
        self.kept.push(keep);
        if keep {
            let json = match open {
                Open::Item(_) => ITEM_JSON_BYTES,
                _ => BLOCK_JSON_BYTES,
            };
            self.open.push(open);
            self.charge(json, 0)?;
        }
        Ok(())
    }

    fn close_container(&mut self) -> Result<(), Over> {
        if self.kept.pop() != Some(true) {
            return Ok(());
        }
        match self.open.pop() {
            Some(Open::Quote(blocks)) => self.attach(TextBlock::Quote { blocks }),
            Some(Open::List { start, items }) => self.attach(TextBlock::List { start, items }),
            Some(Open::Item(blocks)) => {
                if let Some(Open::List { items, .. }) = self.open.last_mut() {
                    items.push(TextListItem { blocks });
                }
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Adds a finished leaf block where it belongs.
    fn push_block(&mut self, block: TextBlock) -> Result<(), Over> {
        self.charge(BLOCK_JSON_BYTES, 0)?;
        self.attach(block)
    }

    /// Puts a block, already counted, into the innermost open container.
    fn attach(&mut self, block: TextBlock) -> Result<(), Over> {
        match self.open.last_mut() {
            None => self.root.push(block),
            Some(Open::Quote(blocks) | Open::Item(blocks)) => blocks.push(block),
            // The parser puts blocks in items; a block straight in a list
            // gets an item of its own.
            Some(Open::List { items, .. }) => {
                items.push(TextListItem {
                    blocks: vec![block],
                });
                return self.charge(ITEM_JSON_BYTES, 0);
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<TextBlock>, Over> {
        self.close_leaf()?;
        while !self.kept.is_empty() {
            self.close_container()?;
        }
        if self.root.is_empty() {
            Err(Over)
        } else {
            Ok(self.root)
        }
    }
}

/// Removes line breaks at the end of a paragraph or heading.
fn trim_breaks(spans: &mut Vec<TextSpan>) {
    while matches!(spans.last(), Some(TextSpan::Break {})) {
        spans.pop();
    }
}

/// The formatted body (HTML) to send with `body`, or `None` when the text
/// has no formatting or the two together pass [`MAX_SENT_TEXT_BYTES`].
pub fn html(body: &str) -> Option<String> {
    if is_plain(body) {
        return None;
    }
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, sendable(body).into_iter());
    let out = out.trim_end_matches('\n');
    // Text that is only link reference definitions writes no HTML.
    (!out.trim().is_empty() && body.len().saturating_add(out.len()) <= MAX_SENT_TEXT_BYTES)
        .then(|| out.to_owned())
}

/// Whether `body` reads the same as Markdown and as plain text: only
/// paragraphs, line breaks, and text that is its own source, with nothing
/// but white space between them. (A backslash escape is left out of the
/// text's source, so it shows as a gap.)
fn is_plain(body: &str) -> bool {
    let blank = |from: usize, to: usize| {
        to <= from || body.get(from..to).is_some_and(|gap| gap.trim().is_empty())
    };
    // The end of the last text, break or paragraph read. A paragraph's
    // start event spans the whole paragraph, so it does not move it.
    let mut end = 0;
    let events_plain = parser(body)
        .into_offset_iter()
        .all(|(event, range)| match event {
            Event::Start(Tag::Paragraph) => blank(end, range.start),
            Event::End(TagEnd::Paragraph) => {
                let joined = blank(end, range.end);
                end = end.max(range.end);
                joined
            }
            Event::SoftBreak | Event::HardBreak | Event::Text(_) => {
                let joined = blank(end, range.start);
                let same = match &event {
                    Event::Text(text) => body.get(range.clone()) == Some(&**text),
                    Event::HardBreak => body
                        .get(range.clone())
                        .is_some_and(|source| !source.contains('\\')),
                    _ => true,
                };
                end = end.max(range.end);
                joined && same
            }
            _ => false,
        });
    events_plain && blank(end, body.len())
}

/// The parser's events for `body`, changed so that the HTML writer writes
/// no HTML from the sender, no image and no refused link.
fn sendable(body: &str) -> Vec<Event<'_>> {
    struct Sent<'a> {
        kept: bool,
        at: usize,
        written: CowStr<'a>,
    }
    let mut out = Vec::new();
    let mut links: Vec<Sent<'_>> = Vec::new();
    let mut pending_break = false;
    for event in parser(body) {
        match event {
            Event::Html(text) | Event::InlineHtml(text) => {
                let (text, ends_line) = match text.strip_suffix('\n') {
                    Some(line) => (line.to_owned(), true),
                    None => (text.to_string(), false),
                };
                for (at, line) in text.split('\n').enumerate() {
                    if pending_break || at > 0 {
                        out.push(Event::HardBreak);
                        pending_break = false;
                    }
                    if !line.is_empty() {
                        out.push(Event::Text(CowStr::from(line.to_owned())));
                    }
                }
                pending_break = ends_line;
                continue;
            }
            Event::SoftBreak => out.push(Event::HardBreak),
            Event::Start(Tag::HtmlBlock) => out.push(Event::Start(Tag::Paragraph)),
            Event::End(TagEnd::HtmlBlock) => out.push(Event::End(TagEnd::Paragraph)),
            Event::Start(Tag::Link {
                dest_url, title, ..
            })
            | Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let kept = links.is_empty() && links::checked(&dest_url).is_some();
                if kept {
                    out.push(Event::Start(Tag::Link {
                        link_type: LinkType::Inline,
                        dest_url: dest_url.clone(),
                        title,
                        id: CowStr::Borrowed(""),
                    }));
                }
                links.push(Sent {
                    kept,
                    at: out.len(),
                    written: dest_url,
                });
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some(link) = links.pop() {
                    if out.len() == link.at && !link.written.is_empty() {
                        out.push(Event::Text(link.written));
                    }
                    if link.kept {
                        out.push(Event::End(TagEnd::Link));
                    }
                }
            }
            Event::Text(text) if text.chars().any(hidden_control) => {
                out.push(Event::Text(CowStr::from(projected(&text).into_owned())));
            }
            Event::Code(text) if text.chars().any(hidden_control) => {
                out.push(Event::Code(CowStr::from(projected(&text).into_owned())));
            }
            other => out.push(other),
        }
        pending_break = false;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> TextSpan {
        TextSpan::Text {
            text: text.into(),
            marks: Vec::new(),
            link: None,
        }
    }

    fn marked(text: &str, marks: &[TextMark]) -> TextSpan {
        TextSpan::Text {
            text: text.into(),
            marks: marks.to_vec(),
            link: None,
        }
    }

    fn linked(text: &str, link: &str) -> TextSpan {
        TextSpan::Text {
            text: text.into(),
            marks: Vec::new(),
            link: Some(link.into()),
        }
    }

    fn paragraph(spans: Vec<TextSpan>) -> TextBlock {
        TextBlock::Paragraph { spans }
    }

    /// GIVEN everyday chat Markdown WHEN it is parsed THEN each construct
    /// becomes its block or mark.
    #[test]
    fn given_chat_markdown_then_blocks_and_marks_follow_it() {
        let body = "# Plan\n\n**bold** _it_ ~~gone~~ `x < y`\n\n> quoted\n\n1. one\n2. two\n\n- a\n- b\n\n```rust\nfn main() {}\n```\n\n---";
        assert_eq!(
            blocks(body).unwrap(),
            vec![
                TextBlock::Heading {
                    level: 1,
                    spans: vec![text("Plan")],
                },
                paragraph(vec![
                    marked("bold", &[TextMark::Strong]),
                    text(" "),
                    marked("it", &[TextMark::Emphasis]),
                    text(" "),
                    marked("gone", &[TextMark::Strike]),
                    text(" "),
                    marked("x < y", &[TextMark::Code]),
                ]),
                TextBlock::Quote {
                    blocks: vec![paragraph(vec![text("quoted")])],
                },
                TextBlock::List {
                    start: Some(1),
                    items: vec![
                        TextListItem {
                            blocks: vec![paragraph(vec![text("one")])],
                        },
                        TextListItem {
                            blocks: vec![paragraph(vec![text("two")])],
                        },
                    ],
                },
                TextBlock::List {
                    start: None,
                    items: vec![
                        TextListItem {
                            blocks: vec![paragraph(vec![text("a")])],
                        },
                        TextListItem {
                            blocks: vec![paragraph(vec![text("b")])],
                        },
                    ],
                },
                TextBlock::Code {
                    text: "fn main() {}".into(),
                },
                TextBlock::Rule {},
            ]
        );
    }

    /// GIVEN nested marks WHEN parsed THEN a span carries each mark once.
    #[test]
    fn given_nested_marks_then_each_mark_shows_once() {
        assert_eq!(
            blocks("***both*** **a *b***").unwrap(),
            vec![paragraph(vec![
                marked("both", &[TextMark::Strong, TextMark::Emphasis]),
                text(" "),
                marked("a ", &[TextMark::Strong]),
                marked("b", &[TextMark::Strong, TextMark::Emphasis]),
            ])]
        );
    }

    /// GIVEN lines typed one under the other WHEN parsed THEN each new line
    /// is a line break, as in other chat clients.
    #[test]
    fn given_typed_lines_then_they_stay_lines() {
        assert_eq!(
            blocks("one\ntwo  \nthree").unwrap(),
            vec![paragraph(vec![
                text("one"),
                TextSpan::Break {},
                text("two"),
                TextSpan::Break {},
                text("three"),
            ])]
        );
    }

    /// GIVEN HTML in the Markdown, inline and as a block WHEN parsed THEN it
    /// stays text, line by line; nothing becomes markup.
    #[test]
    fn given_html_then_it_stays_text() {
        assert_eq!(
            blocks("a <img src=x onerror=alert(1)> b").unwrap(),
            vec![paragraph(vec![text("a <img src=x onerror=alert(1)> b")])]
        );
        assert_eq!(
            blocks("<div>\n<script>alert(1)</script>\n</div>").unwrap(),
            vec![paragraph(vec![
                text("<div>"),
                TextSpan::Break {},
                text("<script>alert(1)</script>"),
                TextSpan::Break {},
                text("</div>"),
            ])]
        );
    }

    /// GIVEN links WHEN parsed THEN a web link keeps its target, and a link
    /// the core would not open keeps only its text.
    #[test]
    fn given_links_then_only_checked_targets_are_kept() {
        assert_eq!(
            blocks("[site](https://example.org/a) <https://example.org/b>").unwrap(),
            vec![paragraph(vec![
                linked("site", "https://example.org/a"),
                text(" "),
                linked("https://example.org/b", "https://example.org/b"),
            ])]
        );
        for refused in [
            "[x](javascript:alert(1))",
            "[x](file:///etc/passwd)",
            "[x](https://user:pass@example.org/)",
            "[x](relative/path)",
            "[x](mxc://example.org/media)",
            "<user@example.org>",
        ] {
            let tree = blocks(refused).unwrap();
            let [TextBlock::Paragraph { spans }] = &tree[..] else {
                panic!("{refused}: {tree:?}");
            };
            assert!(
                spans
                    .iter()
                    .all(|span| matches!(span, TextSpan::Text { link: None, .. })),
                "{refused}: {spans:?}"
            );
        }
    }

    /// GIVEN an image WHEN parsed THEN it is a link with its alt text, or
    /// with its address when the alt text is empty; nothing is fetched.
    #[test]
    fn given_an_image_then_it_is_a_link_to_open_on_request() {
        assert_eq!(
            blocks("![a cat](https://example.org/cat.png) ![](https://example.org/dog.png)")
                .unwrap(),
            vec![paragraph(vec![
                linked("a cat", "https://example.org/cat.png"),
                text(" "),
                linked("https://example.org/dog.png", "https://example.org/dog.png"),
            ])]
        );
        // An image in a link takes the link's target.
        assert_eq!(
            blocks("[![logo](https://example.org/logo.png)](https://example.org/)").unwrap(),
            vec![paragraph(vec![linked("logo", "https://example.org/")])]
        );
    }

    /// GIVEN quotes nested deeper than the limit WHEN parsed THEN the depth
    /// stops at the limit and all the text is kept.
    #[test]
    fn given_deep_nesting_then_it_is_flattened_at_the_limit() {
        let body = format!("{} deep", ">".repeat(TEXT_DEPTH_MAX + 20));
        let tree = blocks(&body).unwrap();
        let mut depth = 0;
        let mut level = &tree;
        while let [TextBlock::Quote { blocks }] = &level[..] {
            depth += 1;
            level = blocks;
        }
        assert_eq!(depth, TEXT_DEPTH_MAX);
        assert_eq!(level, &vec![paragraph(vec![text("deep")])]);

        let lists = format!("{}item", "- ".repeat(TEXT_DEPTH_MAX + 20));
        fn list_depth(blocks: &[TextBlock]) -> usize {
            blocks
                .iter()
                .map(|block| match block {
                    TextBlock::List { items, .. } => {
                        1 + items
                            .iter()
                            .map(|item| list_depth(&item.blocks))
                            .max()
                            .unwrap_or(0)
                    }
                    TextBlock::Quote { blocks } => 1 + list_depth(blocks),
                    _ => 0,
                })
                .max()
                .unwrap_or(0)
        }
        let tree = blocks(&lists).unwrap();
        assert_eq!(list_depth(&tree), TEXT_DEPTH_MAX);
        assert!(format!("{tree:?}").contains("\"item\""));
    }

    /// GIVEN a body whose tree passes a limit WHEN parsed THEN there is no
    /// tree, so the page shows the body as plain text.
    #[test]
    fn given_too_many_nodes_or_bytes_then_there_is_no_tree() {
        let many = "- a\n".repeat(MAX_TEXT_NODES);
        assert!(blocks(&many).is_none());
        // One link target repeated in many spans counts every time.
        let link = format!("https://example.org/{}", "a".repeat(1500));
        let repeated = format!("[{}]({link})", "*x* ".repeat(200));
        assert!(blocks(&repeated).is_none());
        assert!(blocks("").is_none());
        assert!(blocks("   \n\n").is_none());
    }

    /// GIVEN any tree under the limits WHEN it is written as JSON THEN it
    /// fits the estimate the limit is checked against.
    #[test]
    fn given_trees_under_the_limits_then_their_json_fits_the_estimate() {
        let link = "https://example.org/\"q\"";
        for body in [
            "# h\n\n**\"b\"** _i_ ~~s~~ `c`\n\n> q\n\n1. a\n2. b\n\n```\n\"\\\n```\n\n---"
                .to_owned(),
            format!("[{}]({link})", "*\"x\"* ".repeat(60)),
            "- a\n".repeat(200),
            "> \\\" \t\"\n".repeat(150),
        ] {
            let tree = blocks(&body).unwrap();
            let json = serde_json::to_vec(&tree).unwrap();
            assert!(json.len() <= MAX_TEXT_JSON_BYTES, "{}", json.len());
        }
    }

    /// GIVEN character references that name control characters WHEN parsed
    /// or sent THEN each becomes U+FFFD, as in a projected body, and many of
    /// them still fit the JSON estimate.
    #[test]
    fn given_references_to_control_characters_then_they_are_replaced() {
        assert_eq!(
            blocks("a&#7;b `&#x1b;` &#10;").unwrap(),
            vec![paragraph(vec![
                text("a\u{FFFD}b "),
                marked("&#x1b;", &[TextMark::Code]),
                text(" \n"),
            ])]
        );
        let sent = html("*a*&#7;&#x9f;").unwrap();
        assert!(!sent.chars().any(hidden_control), "{sent:?}");
        assert!(sent.contains("\u{FFFD}\u{FFFD}"), "{sent:?}");

        let many = "&#7;".repeat(4000);
        if let Some(tree) = blocks(&many) {
            let json = serde_json::to_vec(&tree).unwrap();
            assert!(json.len() <= MAX_TEXT_JSON_BYTES, "{}", json.len());
        }
    }

    /// GIVEN plain text WHEN it is sent THEN no formatted body is added.
    #[test]
    fn given_plain_text_then_it_is_sent_plain() {
        for body in [
            "hello",
            "line one\nline two",
            "para one\n\npara two",
            "snake_case_name and 2 * 3 = 6",
            "https://example.org/a_b",
            "indented\n    next line",
        ] {
            assert_eq!(html(body), None, "{body}");
        }
    }

    /// GIVEN a backslash escape WHEN it is sent THEN it counts as
    /// formatting, so other clients show the character without the
    /// backslash; text that writes no HTML goes plain.
    #[test]
    fn given_an_escape_then_it_is_sent_formatted() {
        assert_eq!(html(r"\*not emphasis\*").unwrap(), "<p>*not emphasis*</p>");
        assert_eq!(html(r"1\. not a list").unwrap(), "<p>1. not a list</p>");
        assert_eq!(html("[a]: https://example.org/"), None);
    }

    /// GIVEN Markdown WHEN it is sent THEN the formatted body has the
    /// formatting, and line breaks stay breaks.
    #[test]
    fn given_markdown_then_it_is_sent_with_html() {
        assert_eq!(
            html("**bold** and `code`\nnext").unwrap(),
            "<p><strong>bold</strong> and <code>code</code><br />\nnext</p>"
        );
        assert_eq!(
            html("> quote\n\n- [site](https://example.org/?a=1&b=2)").unwrap(),
            "<blockquote>\n<p>quote</p>\n</blockquote>\n<ul>\n<li><a href=\"https://example.org/?a=1&amp;b=2\">site</a></li>\n</ul>"
        );
        assert_eq!(html("a &amp; b").unwrap(), "<p>a &amp; b</p>");
    }

    /// GIVEN HTML, images and refused links in the user's text WHEN it is
    /// sent THEN the formatted body has no HTML of theirs, no image and no
    /// refused link.
    #[test]
    fn given_html_images_and_bad_links_then_none_reach_the_formatted_body() {
        let sent = html(
            "*hi* <img src=x onerror=alert(1)>\n\n<script>\nalert(1)\n</script>\n\n![cat](https://example.org/cat.png) [x](javascript:alert(1)) ![](https://example.org/d.png)",
        )
        .unwrap();
        assert!(!sent.contains("<img"), "{sent}");
        assert!(!sent.contains("<script"), "{sent}");
        assert!(!sent.contains("javascript:"), "{sent}");
        assert!(
            sent.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{sent}"
        );
        assert!(
            sent.contains("<p>&lt;script&gt;<br />\nalert(1)<br />\n&lt;/script&gt;</p>"),
            "{sent}"
        );
        assert!(
            sent.contains("<a href=\"https://example.org/cat.png\">cat</a>"),
            "{sent}"
        );
        assert!(
            sent.contains("<a href=\"https://example.org/d.png\">https://example.org/d.png</a>"),
            "{sent}"
        );
        assert!(sent.contains(" x "), "{sent}");
    }

    /// GIVEN formatted text whose HTML would pass the message limit WHEN it
    /// is sent THEN it goes as plain text.
    #[test]
    fn given_a_large_formatted_message_then_it_is_sent_plain() {
        let small = "**b** ".repeat(100);
        assert!(html(&small).is_some());
        let large = "**b** ".repeat(MAX_SENT_TEXT_BYTES / 6);
        assert!(large.len() <= MAX_SENT_TEXT_BYTES);
        assert_eq!(html(&large), None);
    }

    /// GIVEN what is sent WHEN the receiver parses the body THEN it shows
    /// the same formatting the sender saw.
    #[test]
    fn given_a_sent_body_then_the_receiver_reads_the_same_tree() {
        let body = "**bold** [site](https://example.org/)\nnext";
        assert!(html(body).is_some());
        assert_eq!(
            blocks(body).unwrap(),
            vec![paragraph(vec![
                marked("bold", &[TextMark::Strong]),
                text(" "),
                linked("site", "https://example.org/"),
                TextSpan::Break {},
                text("next"),
            ])]
        );
    }
}
