//! Word classes for Vim motions and text objects.

use std::sync::OnceLock;

use jieba_rs::{Jieba, TokenizeMode};
use unicode_script::{Script, UnicodeScript};

use crate::buffer::{Buffer, Pos};

use super::motion::char_cls;

static JIEBA: OnceLock<Jieba> = OnceLock::new();

fn is_han(ch: char) -> bool {
    !ch.is_ascii() && ch.script() == Script::Han
}

/// 0 is whitespace, 1 is punctuation and 2 is a keyword. Each segmented Han word
/// has its own class so adjacent words stay distinct even without a space.
pub(super) fn line_classes(line: &str, big: bool) -> Vec<usize> {
    let mut classes = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if big || !is_han(ch) {
            classes.push(char_cls(ch, big) as usize);
            continue;
        }
        while chars.next_if(|&(_, ch)| is_han(ch)).is_some() {}
        let end = chars.peek().map_or(line.len(), |&(byte, _)| byte);
        for token in JIEBA.get_or_init(Jieba::new).tokenize(&line[start..end], TokenizeMode::Default, true) {
            let class = 3 + classes.len();
            classes.extend(std::iter::repeat_n(class, token.word.chars().count()));
        }
    }
    classes
}

/// Segment each visited line at most once in a motion. Skip the allocation entirely
/// for uppercase WORD motions and for lines where the motion visits no Han characters.
pub(super) struct WordClasses<'a> {
    buf: &'a Buffer,
    big: bool,
    segmented: Option<(usize, Vec<usize>)>,
}

impl<'a> WordClasses<'a> {
    pub(super) fn new(buf: &'a Buffer, big: bool) -> Self {
        Self { buf, big, segmented: None }
    }

    pub(super) fn at(&mut self, pos: Pos) -> usize {
        if let Some((line, classes)) = &self.segmented
            && *line == pos.line
        {
            return classes.get(pos.col).copied().unwrap_or(0);
        }
        let Some(ch) = self.buf.char_at(pos) else { return 0 };
        if self.big || !is_han(ch) {
            return char_cls(ch, self.big) as usize;
        }
        let classes = line_classes(&self.buf.line(pos.line), false);
        let class = classes[pos.col];
        self.segmented = Some((pos.line, classes));
        class
    }
}
