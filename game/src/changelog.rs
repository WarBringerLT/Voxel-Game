//! In-game changelog data: a strict Markdown subset, parsed lazily.
//!
//! The file lives at `assets/changelog/ingame_changelog.md` and is compiled
//! into the binary. Format contract (see `docs/ux/INGAME_CHANGELOG.md`):
//!
//! ```text
//! ## <build> — <title>          newest release first
//! 2026-12-16                    date on the next non-blank line
//! Summary sentence, wrapped over as many lines as needed.
//!
//! ### What's New?
//! - Bullet, continuation lines are appended to the bullet.
//! ```
//!
//! Parsing is strict: a malformed file is a logged error, not a crash. The
//! document loads a page (20 releases) at a time so a long history stays
//! cheap to open.

use crate::theme::{self, Color};

/// The changelog shipped with the game.
pub const SOURCE: &str = include_str!("../../assets/changelog/ingame_changelog.md");

/// Releases parsed per page.
const PAGE: usize = 20;

/// One bullet group of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    New,
    Changed,
    Removed,
}

impl Category {
    /// The exact `### ` header text this category uses.
    pub fn label(self) -> &'static str {
        match self {
            Category::New => "What's New?",
            Category::Changed => "What has changed?",
            Category::Removed => "What has been removed?",
        }
    }

    /// Header colour: good news, neutral changes, bad news.
    pub fn color(self) -> Color {
        match self {
            Category::New => theme::GOOD,
            Category::Changed => theme::INFO,
            Category::Removed => theme::BAD,
        }
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "What's New?" => Some(Category::New),
            "What has changed?" => Some(Category::Changed),
            "What has been removed?" => Some(Category::Removed),
            _ => None,
        }
    }
}

/// One `## ` release: header, date, summary and bullet groups.
#[derive(Debug, Clone)]
pub struct Release {
    pub build: u32,
    pub title: String,
    pub date: String,
    pub summary: String,
    pub categories: Vec<(Category, Vec<String>)>,
}

/// A parse failure with the 1-based source line it happened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangelogError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ChangelogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "changelog line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ChangelogError {}

fn err(line: usize, message: impl Into<String>) -> ChangelogError {
    ChangelogError {
        line,
        message: message.into(),
    }
}

/// Byte offset and 1-based line number of every `## ` release header.
fn scan_headers(source: &str) -> Vec<(usize, usize)> {
    let mut headers = Vec::new();
    let mut offset = 0usize;
    let mut in_comment = false;
    for (line_no, raw) in (1usize..).zip(source.split_inclusive('\n')) {
        let trimmed = raw.trim();
        if in_comment {
            if trimmed.contains("-->") {
                in_comment = false;
            }
        } else if trimmed.starts_with("<!--") {
            if !trimmed.contains("-->") {
                in_comment = true;
            }
        } else if trimmed.starts_with("## ") {
            headers.push((offset, line_no));
        }
        offset += raw.len();
    }
    headers
}

fn valid_date(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..].iter().all(u8::is_ascii_digit)
}

/// `## <build> — <title>`; the separator may be `—`, ` - ` or `--`.
fn parse_header(rest: &str, line: usize) -> Result<(u32, String), ChangelogError> {
    let mut best: Option<(usize, &str)> = None;
    for sep in ["—", " - ", "--"] {
        if let Some(pos) = rest.find(sep)
            && best.is_none_or(|(found, _)| pos < found)
        {
            best = Some((pos, sep));
        }
    }
    let (pos, sep) = best.ok_or_else(|| {
        err(
            line,
            format!("release header needs a '—', ' - ' or '--' separator: {rest:?}"),
        )
    })?;
    let build: u32 = rest[..pos].trim().parse().map_err(|_| {
        err(
            line,
            format!(
                "release build must be a number, found {:?}",
                rest[..pos].trim()
            ),
        )
    })?;
    let title = rest[pos + sep.len()..].trim();
    if title.is_empty() {
        return Err(err(line, "release header has an empty title"));
    }
    Ok((build, title.to_string()))
}

/// Parses one release from `source[start..end]`; `header_line` is its 1-based
/// line number. `end` is the next release header (or EOF), so the slice never
/// crosses into another release.
fn parse_release(
    source: &str,
    start: usize,
    end: usize,
    header_line: usize,
) -> Result<Release, ChangelogError> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    for (line_no, raw) in (header_line..).zip(source[start..end].split_inclusive('\n')) {
        lines.push((line_no, raw.trim_end_matches(['\r', '\n'])));
    }
    let mut it = lines.into_iter().peekable();
    let (_, header) = it
        .next()
        .ok_or_else(|| err(header_line, "missing release header"))?;
    let rest = header
        .trim()
        .strip_prefix("## ")
        .ok_or_else(|| err(header_line, "release header must start with '## '"))?;
    let (build, title) = parse_header(rest, header_line)?;

    // The date is the next non-blank line after the header.
    let date = loop {
        let Some(&(ln, text)) = it.peek() else {
            return Err(err(header_line + 1, "release has no date line"));
        };
        if text.trim().is_empty() {
            it.next();
            continue;
        }
        it.next();
        let text = text.trim();
        if !valid_date(text) {
            return Err(err(ln, format!("expected date YYYY-MM-DD, found {text:?}")));
        }
        break text.to_string();
    };

    let mut summary: Vec<&str> = Vec::new();
    let mut categories: Vec<(Category, Vec<String>)> = Vec::new();
    // (category, bullets, header line) of the open section.
    let mut current: Option<(Category, Vec<String>, usize)> = None;
    for (ln, raw) in it {
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        if text.starts_with("## ") {
            break; // Defensive: a release ends at the next header.
        }
        if let Some(cat) = text.strip_prefix("### ") {
            let category = Category::from_label(cat.trim())
                .ok_or_else(|| err(ln, format!("unknown category header {cat:?}")))?;
            if let Some((prev, bullets, header)) = current.take() {
                if bullets.is_empty() {
                    return Err(err(
                        header,
                        format!("category {:?} has no bullets", prev.label()),
                    ));
                }
                categories.push((prev, bullets));
            }
            current = Some((category, Vec::new(), ln));
            continue;
        }
        if let Some(rest) = text.strip_prefix("- ") {
            let bullet = rest.trim().to_string();
            match &mut current {
                Some((_, bullets, _)) => bullets.push(bullet),
                // Before any category header the line is summary text.
                None => summary.push(text),
            }
            continue;
        }
        match &mut current {
            Some((_, bullets, _)) if !bullets.is_empty() => {
                let last = bullets.last_mut().expect("non-empty");
                last.push(' ');
                last.push_str(text);
            }
            Some((_, _, _)) => {
                return Err(err(ln, "expected a bullet or a category header"));
            }
            None => summary.push(text),
        }
    }
    if let Some((cat, bullets, header)) = current {
        if bullets.is_empty() {
            return Err(err(
                header,
                format!("category {:?} has no bullets", cat.label()),
            ));
        }
        categories.push((cat, bullets));
    }
    Ok(Release {
        build,
        title,
        date,
        summary: summary.join(" "),
        categories,
    })
}

/// The changelog document: release headers are scanned once, release bodies
/// are parsed a page at a time.
#[derive(Debug)]
pub struct ChangelogDoc {
    source: &'static str,
    headers: Vec<(usize, usize)>,
    releases: Vec<Release>,
    error: Option<ChangelogError>,
}

impl Default for ChangelogDoc {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangelogDoc {
    /// The shipped changelog.
    pub fn new() -> Self {
        Self::from_source(SOURCE)
    }

    /// A document over arbitrary text (tests use inline fixtures).
    pub fn from_source(source: &'static str) -> Self {
        Self {
            source,
            headers: scan_headers(source),
            releases: Vec::new(),
            error: None,
        }
    }

    /// Parses the first page. Returns how many releases were parsed.
    pub fn load_initial(&mut self) -> Result<usize, ChangelogError> {
        self.load_page()
    }

    /// Parses the next page. Returns how many releases were parsed.
    pub fn load_more(&mut self) -> Result<usize, ChangelogError> {
        self.load_page()
    }

    fn load_page(&mut self) -> Result<usize, ChangelogError> {
        if self.error.is_some() {
            return Ok(0);
        }
        let mut loaded = 0;
        while loaded < PAGE && self.releases.len() < self.headers.len() {
            let index = self.releases.len();
            let (start, line) = self.headers[index];
            let end = self
                .headers
                .get(index + 1)
                .map_or(self.source.len(), |(next, _)| *next);
            match parse_release(self.source, start, end, line) {
                Ok(release) => {
                    if let Some(previous) = self.releases.last()
                        && release.build >= previous.build
                    {
                        let message = if release.build == previous.build {
                            format!("duplicate build {}", release.build)
                        } else {
                            format!(
                                "builds must be strictly descending, found {} after {}",
                                release.build, previous.build
                            )
                        };
                        let error = err(line, message);
                        self.error = Some(error.clone());
                        return Err(error);
                    }
                    self.releases.push(release);
                    loaded += 1;
                }
                Err(error) => {
                    self.error = Some(error.clone());
                    return Err(error);
                }
            }
        }
        Ok(loaded)
    }

    /// True when more releases exist beyond the loaded page.
    pub fn has_more(&self) -> bool {
        self.error.is_none() && self.releases.len() < self.headers.len()
    }

    /// Total number of releases in the file.
    pub fn total(&self) -> usize {
        self.headers.len()
    }

    /// Number of releases parsed so far.
    pub fn loaded(&self) -> usize {
        self.releases.len()
    }

    pub fn releases(&self) -> &[Release] {
        &self.releases
    }

    /// The first parse error, if loading stopped on one.
    pub fn error(&self) -> Option<&ChangelogError> {
        self.error.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_from(source: &str) -> ChangelogDoc {
        // `from_source` needs `&'static str`; leaking is fine in tests.
        ChangelogDoc::from_source(Box::leak(source.to_string().into_boxed_str()))
    }

    const ONE: &str = "\
## 118 — Windows gamepad and steering-wheel support
2026-12-16
Gamepads and steering wheels can now drive tractors,
with rebinding and calibration.

### What's New?
- Windows gamepad support: left stick drives and steers.
- Steering-wheel support with binding, calibration
  and force feedback on Windows.

### What has changed?
- Controller and Steering Wheel tabs in Settings.
";

    #[test]
    fn category_labels_and_colors_are_the_contract() {
        assert_eq!(Category::New.label(), "What's New?");
        assert_eq!(Category::Changed.label(), "What has changed?");
        assert_eq!(Category::Removed.label(), "What has been removed?");
        assert_eq!(Category::New.color(), theme::GOOD);
        assert_eq!(Category::Changed.color(), theme::INFO);
        assert_eq!(Category::Removed.color(), theme::BAD);
        assert!(Category::from_label("What's New?").is_some());
        assert!(Category::from_label("nope").is_none());
    }

    #[test]
    fn parses_a_well_formed_release() {
        let mut doc = doc_from(ONE);
        assert_eq!(doc.total(), 1);
        assert_eq!(doc.load_initial().unwrap(), 1);
        let release = &doc.releases()[0];
        assert_eq!(release.build, 118);
        assert_eq!(release.title, "Windows gamepad and steering-wheel support");
        assert_eq!(release.date, "2026-12-16");
        assert_eq!(
            release.summary,
            "Gamepads and steering wheels can now drive tractors, with rebinding and calibration."
        );
        assert_eq!(release.categories.len(), 2);
        assert_eq!(release.categories[0].0, Category::New);
        assert_eq!(
            release.categories[0].1,
            vec![
                "Windows gamepad support: left stick drives and steers.".to_string(),
                // The continuation line is appended with a space.
                "Steering-wheel support with binding, calibration and force feedback on Windows."
                    .to_string(),
            ]
        );
        assert_eq!(release.categories[1].0, Category::Changed);
        assert!(!doc.has_more());
    }

    #[test]
    fn header_separators_dash_and_double_dash_work() {
        let mut doc =
            doc_from("## 5 - Dash title\n2026-01-01\nSummary.\n\n### What's New?\n- One.\n");
        doc.load_initial().unwrap();
        assert_eq!(doc.releases()[0].title, "Dash title");
        let mut doc2 = doc_from(
            "## 4 -- Double dash title\n2026-01-01\nSummary.\n\n### What's New?\n- One.\n",
        );
        doc2.load_initial().unwrap();
        assert_eq!(doc2.releases()[0].title, "Double dash title");
    }

    #[test]
    fn leading_comments_and_blank_lines_are_skipped() {
        let source = "\
<!-- In-game changelog data. Newest release first.
     Format contract: docs/ux/INGAME_CHANGELOG.md. -->

## 9 — Commented header
2026-02-02
Summary.

### What's New?
- One.
";
        let mut doc = doc_from(source);
        assert_eq!(doc.total(), 1);
        doc.load_initial().unwrap();
        assert_eq!(doc.releases()[0].build, 9);
    }

    #[test]
    fn pages_load_lazily() {
        let mut source = String::new();
        for build in (1..=25).rev() {
            source.push_str(&format!(
                "## {build} — Release {build}\n2026-01-01\nSummary {build}.\n\n### What's New?\n- Bullet {build}.\n\n"
            ));
        }
        let mut doc = doc_from(&source);
        assert_eq!(doc.total(), 25);
        assert_eq!(doc.loaded(), 0);
        assert_eq!(doc.load_initial().unwrap(), 20);
        assert_eq!(doc.loaded(), 20);
        assert!(doc.has_more());
        assert_eq!(doc.load_more().unwrap(), 5);
        assert_eq!(doc.loaded(), 25);
        assert!(!doc.has_more());
        assert_eq!(doc.load_more().unwrap(), 0);
    }

    #[test]
    fn duplicate_builds_are_an_error() {
        let source = "\
## 10 — First
2026-01-01
Summary.

### What's New?
- One.

## 10 — Again
2026-01-02
Summary.

### What's New?
- Two.
";
        let mut doc = doc_from(source);
        // Both releases fit one page, so the duplicate fails the first load.
        let error = doc.load_initial().unwrap_err();
        assert_eq!(error.line, 8);
        assert!(error.message.contains("duplicate build 10"), "{error}");
        assert!(!doc.has_more());
    }

    #[test]
    fn ascending_builds_are_an_error() {
        let source = "\
## 10 — First
2026-01-01
Summary.

### What's New?
- One.

## 11 — Older number
2026-01-02
Summary.

### What's New?
- Two.
";
        let mut doc = doc_from(source);
        let error = doc.load_initial().unwrap_err();
        assert!(error.message.contains("strictly descending"), "{error}");
    }

    #[test]
    fn a_category_without_bullets_is_an_error() {
        let source = "\
## 10 — Empty category
2026-01-01
Summary.

### What's New?
";
        let mut doc = doc_from(source);
        let error = doc.load_initial().unwrap_err();
        assert_eq!(error.line, 5);
        assert!(error.message.contains("no bullets"), "{error}");
    }

    #[test]
    fn unknown_category_headers_are_an_error() {
        let source = "\
## 10 — Bad category
2026-01-01
Summary.

### What is new?
- One.
";
        let mut doc = doc_from(source);
        let error = doc.load_initial().unwrap_err();
        assert_eq!(error.line, 5);
        assert!(error.message.contains("unknown category"), "{error}");
    }

    #[test]
    fn a_missing_or_malformed_date_is_an_error() {
        let mut doc = doc_from("## 10 — No date\nSummary.\n\n### What's New?\n- One.\n");
        let error = doc.load_initial().unwrap_err();
        assert!(error.message.contains("date"), "{error}");

        let mut doc2 =
            doc_from("## 10 — Bad date\nyesterday\nSummary.\n\n### What's New?\n- One.\n");
        let error = doc2.load_initial().unwrap_err();
        assert_eq!(error.line, 2);
        assert!(error.message.contains("YYYY-MM-DD"), "{error}");
    }

    #[test]
    fn a_header_without_a_separator_is_an_error() {
        let mut doc =
            doc_from("## 10 No separator\n2026-01-01\nSummary.\n\n### What's New?\n- One.\n");
        let error = doc.load_initial().unwrap_err();
        assert_eq!(error.line, 1);
        assert!(error.message.contains("separator"), "{error}");
    }

    #[test]
    fn an_empty_document_has_no_releases() {
        let mut doc = doc_from("");
        assert_eq!(doc.total(), 0);
        assert_eq!(doc.load_initial().unwrap(), 0);
        assert!(!doc.has_more());
        assert!(doc.releases().is_empty());
    }

    /// The shipped file must parse end to end (lazy pages hide late errors
    /// from the first load), and its newest release must be the current
    /// build — the contract in `docs/ux/INGAME_CHANGELOG.md`.
    #[test]
    fn the_shipped_changelog_parses_completely() {
        let mut doc = ChangelogDoc::new();
        assert!(doc.load_initial().is_ok(), "first page: {:?}", doc.error());
        assert!(doc.total() > 0);
        while doc.has_more() {
            assert!(doc.load_more().is_ok(), "page: {:?}", doc.error());
        }
        assert_eq!(doc.loaded(), doc.total());
        assert_eq!(
            doc.releases()[0].build,
            crate::version::BUILD,
            "newest release must be the current build"
        );
    }
}
