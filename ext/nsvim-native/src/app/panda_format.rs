//! Format-on-save for a note's Markdown. Comrak parses the text into a CommonMark AST and
//! renders it back as Markdown, so block spacing, list markers, headings and the trailing newline
//! come from a real spec implementation instead of rules we keep patching. `render.width` wraps
//! prose that has word boundaries (CJK prose without spaces stays on one line).

use comrak::{Arena, Options, format_commonmark, parse_document};

/// Wrap width for formatted prose. `0` would turn wrapping off.
const WRAP_WIDTH: usize = 100;

pub fn format_markdown(text: &str) -> String {
    let mut options = Options::default();
    options.render.width = WRAP_WIDTH;
    // Keep the GFM constructs Panda notes use when they are re-rendered.
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);
    let mut out = String::new();
    if format_commonmark(root, &options, &mut out).is_err() {
        return text.to_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::format_markdown;

    #[test]
    fn adds_the_trailing_newline_and_block_spacing() {
        let formatted = format_markdown("# Title\nSome text\nMore text");
        assert!(formatted.ends_with('\n'), "{formatted:?}");
        assert!(formatted.starts_with("# Title\n\n"), "{formatted:?}");
    }

    #[test]
    fn wraps_long_prose_at_the_width() {
        let words = "hello ".repeat(40);
        let formatted = format_markdown(words.trim());
        assert!(formatted.lines().count() > 1, "{formatted:?}");
        assert!(formatted.lines().all(|line| line.len() <= 100), "{formatted:?}");
    }

    #[test]
    fn keeps_image_links_intact() {
        let url = "https://lab.chenyuhang.cn/panda/api/v1/resources/01a244ec-2417-7130-986d-60323a63cb0c/blob";
        let formatted = format_markdown(&format!("A photo\n\n![label]({url})"));
        assert!(formatted.contains(url), "{formatted:?}");
        assert!(formatted.contains("![label]("), "{formatted:?}");
    }

    #[test]
    fn a_chinese_note_gets_block_spacing_and_one_trailing_newline() {
        let messy = "升级300程序，效果一般。\n\n志航多个项目弄。 需要项目名称。\n\n\n![clipboard image](https://lab.chenyuhang.cn/panda/api/v1/resources/01a244ec-2417-7130-986d-60323a63cb0c/blob)";
        let formatted = format_markdown(messy);
        assert!(formatted.ends_with('\n'), "{formatted:?}");
        assert!(!formatted.contains("\n\n\n"), "extra blank lines are collapsed: {formatted:?}");
        assert!(formatted.contains("升级300程序，效果一般。"), "CJK survives: {formatted:?}");
        assert!(
            formatted.contains("01a244ec-2417-7130-986d-60323a63cb0c/blob"),
            "the blob link stays whole: {formatted:?}"
        );
    }

    #[test]
    fn a_clean_document_is_left_alone() {
        let clean = "# Title\n\nA short paragraph.\n\n- one\n- two\n";
        assert_eq!(format_markdown(clean), clean);
    }
}
