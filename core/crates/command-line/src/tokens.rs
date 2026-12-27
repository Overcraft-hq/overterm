//! The tokenizer [`words`](crate::words) and [`segments`](crate::segments)
//! both read through.

/// `splitting`: operators and newlines end a segment; otherwise there is one
/// segment and a newline is a space.
pub(crate) fn tokens(line: &str, splitting: bool) -> Vec<Vec<String>> {
    let mut read = Reader::default();
    let mut quote = None;
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            read.push(character);
            escaped = false;
            continue;
        }
        if let Some(open) = quote {
            match character {
                it if it == open => quote = None,
                '\\' if open == '"' => escaped = true,
                it => read.push(it),
            }
            continue;
        }
        match character {
            '\\' => {
                escaped = true;
                read.word.get_or_insert_default();
            }
            '\'' | '"' => {
                quote = Some(character);
                read.word.get_or_insert_default();
            }
            ' ' | '\t' | '\r' => read.end_word(),
            '\n' if splitting => read.end_segment(),
            '\n' => read.end_word(),
            '|' | '&' | ';' | '(' | ')' if splitting => read.end_segment(),
            it => read.push(it),
        }
    }
    read.end_segment();
    read.segments
}

#[derive(Default)]
struct Reader {
    segments: Vec<Vec<String>>,
    words: Vec<String>,
    /// None between words: `''` is a word, and nothing isn't.
    word: Option<String>,
}

impl Reader {
    fn push(&mut self, character: char) {
        self.word.get_or_insert_default().push(character);
    }

    fn end_word(&mut self) {
        self.words.extend(self.word.take());
    }

    fn end_segment(&mut self) {
        self.end_word();
        if !self.words.is_empty() {
            self.segments.push(std::mem::take(&mut self.words));
        }
    }
}
