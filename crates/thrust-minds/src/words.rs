use thrust_core::{Error, Result};

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Token {
    Word(String),
    Quoted(String),
    Number(f32),
    Sign(&'static str),
    End,
}

const SIGNS: [&str; 16] = [
    "==", "!=", "<=", ">=", "=", "<", ">", "+", "-", "*", "/", "(", ")", "{", "}", ",",
];

pub(crate) fn wrong(line: usize, text: impl std::fmt::Display) -> Error {
    Error::new("minds.text", format!("line {line}: {text}"))
}

pub(crate) struct Words<'t> {
    text: &'t str,
    tokens: Vec<(Token, usize, [usize; 2])>,
    at: usize,
}

impl<'t> Words<'t> {
    pub fn new(text: &'t str) -> Result<Self> {
        let (mut at, mut line, mut tokens) = (0, 1, Vec::new());
        while let Some(first) = text[at..].chars().next() {
            let rest = &text[at..];
            if first.is_whitespace() {
                line += usize::from(first == '\n');
                at += first.len_utf8();
                continue;
            }
            if first == '#' || rest.starts_with("//") {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            let run = |own: fn(char) -> bool| rest.find(|sign| !own(sign)).unwrap_or(rest.len());
            let (token, length) = if first == '"' {
                let end = rest[1..].find(['"', '\n']);
                let end = end.filter(|end| rest[1 + end..].starts_with('"'));
                let end = end.ok_or_else(|| wrong(line, "a text does not end"))?;
                (Token::Quoted(rest[1..=end].to_owned()), end + 2)
            } else if first.is_ascii_digit() {
                let end = run(|sign| sign.is_alphanumeric() || sign == '.');
                let number = rest[..end].parse();
                let number = number.map_err(|_| wrong(line, format!("{} is no number", &rest[..end])))?;
                (Token::Number(number), end)
            } else if first.is_alphabetic() || first == '_' {
                let end = run(|sign| sign.is_alphanumeric() || sign == '_' || sign == '.');
                (Token::Word(rest[..end].to_owned()), end)
            } else {
                let sign = SIGNS.into_iter().find(|sign| rest.starts_with(sign));
                let sign = sign.ok_or_else(|| wrong(line, format!("{first} has no meaning here")))?;
                (Token::Sign(sign), sign.len())
            };
            tokens.push((token, line, [at, at + length]));
            at += length;
        }
        tokens.push((Token::End, line, [text.len(); 2]));
        Ok(Self { text, tokens, at: 0 })
    }

    pub fn peek(&self) -> &Token {
        &self.tokens[self.at].0
    }

    pub fn line(&self) -> usize {
        self.tokens[self.at].1
    }

    pub fn next(&mut self) -> Token {
        let token = self.peek().clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    pub fn sets(&self) -> bool {
        let next = self.tokens.get(self.at + 1).map(|(token, ..)| token);
        matches!(self.peek(), Token::Word(_)) && next == Some(&Token::Sign("="))
    }

    pub fn place(&self) -> usize {
        self.at
    }

    pub fn since(&self, place: usize) -> &'t str {
        let last = self.at.max(place + 1) - 1;
        &self.text[self.tokens[place].2[0]..self.tokens[last].2[1]]
    }

    pub fn is(&self, sign: &str) -> bool {
        match self.peek() {
            Token::Sign(own) => *own == sign,
            Token::Word(own) => own == sign,
            _ => false,
        }
    }

    pub fn take(&mut self, sign: &str) -> bool {
        let found = self.is(sign);
        if found {
            self.next();
        }
        found
    }

    pub fn need(&mut self, sign: &str) -> Result<()> {
        if self.take(sign) {
            return Ok(());
        }
        Err(self.unfit(&format!("{sign} is missing before")))
    }

    pub fn unfit(&self, text: &str) -> Error {
        let shown = match self.peek() {
            Token::End => "the end".to_owned(),
            _ => self.text[self.tokens[self.at].2[0]..self.tokens[self.at].2[1]].to_owned(),
        };
        wrong(self.line(), format!("{text} {shown}"))
    }
}
