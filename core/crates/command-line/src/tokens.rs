//! The tokenizer [`words`](crate::words) and [`segments`](crate::segments)
//! both read through.

/// `splitting`: operators and newlines end a segment; otherwise there is one
/// segment and a newline is a space. `comments`: from a word's `#` on, the rest of
/// its line is one.
pub(crate) fn tokens(line: &str, splitting: bool, comments: bool) -> Vec<Vec<String>> {
    let mut read = Reader::default();
    let mut quote = None;
    let mut escaped = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if escaped {
            escaped = false;
            // The line goes on in the next: `terraform \` over `apply`.
            if character != '\n' {
                read.push(character);
            }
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
            '\\' => escaped = true,
            '#' if comments && read.word.is_none() => {
                while characters.next_if(|&it| it != '\n').is_some() {}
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
