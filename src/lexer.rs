//! Splits a command line into tokens. Whitespace separates tokens, except
//! inside double quotes ("..." or the typographic “...”), which group text
//! into a single token with the quotes removed.

/// One word of user input.
pub struct Token {
    pub text: String,
    /// True if the token was written inside quotation marks.
    pub quoted: bool,
}

/// Tokenizes `line`, or returns an error for an unterminated quote.
pub fn tokenize(line: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();

    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if is_open_quote(c) {
            chars.next();
            let mut text = String::new();
            loop {
                match chars.next() {
                    Some(q) if is_close_quote(q) => break,
                    Some(ch) => text.push(ch),
                    None => return Err("missing closing quotation mark".to_string()),
                }
            }
            tokens.push(Token { text, quoted: true });
        } else {
            let mut text = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || is_open_quote(ch) {
                    break;
                }
                text.push(ch);
                chars.next();
            }
            tokens.push(Token { text, quoted: false });
        }
    }
    Ok(tokens)
}

fn is_open_quote(c: char) -> bool {
    c == '"' || c == '\u{201C}'
}

fn is_close_quote(c: char) -> bool {
    c == '"' || c == '\u{201D}'
}
