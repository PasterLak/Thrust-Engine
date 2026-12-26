use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Compare {
    Less,
    LessOrEqual,
    More,
    MoreOrEqual,
    Equal,
    Different,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Term {
    Variable(String),
    Name(String),
    Number(i64),
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Atom {
    pub relation: String,
    pub terms: Vec<Term>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Literal {
    Holds(Atom),
    Fails(Atom),
    Compares(Compare, [Term; 2]),
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Clause {
    pub head: Atom,
    pub body: Vec<Literal>,
    pub line: usize,
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Word(String),
    Variable(String),
    Quoted(String),
    Number(i64),
    Sign(&'static str),
}

const SIGNS: [&str; 12] = [":-", "<=", ">=", "!=", "(", ")", ",", ".", "<", ">", "=", "_"];

pub(crate) fn wrong(line: usize, text: impl std::fmt::Display) -> Error {
    Error::new("rules.text", format!("line {line}: {text}"))
}

fn tokens(text: &str) -> Result<Vec<(Token, usize)>> {
    let (mut rest, mut line, mut found) = (text, 1, Vec::new());
    while let Some(first) = rest.chars().next() {
        let word = |start: usize| {
            let other = |letter: char| !(letter.is_alphanumeric() || letter == '_');
            rest[start..].find(other).map_or(rest.len(), |end| end + start)
        };
        let negative = first == '-' && rest[1..].starts_with(|next: char| next.is_ascii_digit());
        let (token, length) = if first.is_whitespace() {
            line += usize::from(first == '\n');
            rest = &rest[first.len_utf8()..];
            continue;
        } else if first == '%' {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
            continue;
        } else if first == '\'' {
            let end = rest[1..]
                .find(['\'', '\n'])
                .filter(|end| rest[1 + end..].starts_with('\''));
            let end = end.ok_or_else(|| wrong(line, "a quoted name does not end"))?;
            (Token::Quoted(rest[1..=end].into()), end + 2)
        } else if first.is_ascii_digit() || negative {
            let end = word(1);
            let number = rest[..end].parse();
            let number = number.map_err(|_| wrong(line, format!("{} is no number", &rest[..end])))?;
            (Token::Number(number), end)
        } else if first.is_alphabetic() || first == '_' {
            let end = word(0);
            let name = rest[..end].to_owned();
            let variable = first == '_' || first.is_uppercase();
            let kind = if variable { Token::Variable } else { Token::Word };
            (kind(name), end)
        } else {
            let sign = SIGNS.into_iter().find(|sign| rest.starts_with(sign));
            let sign = sign.ok_or_else(|| wrong(line, format!("{first} has no meaning here")))?;
            (Token::Sign(sign), sign.len())
        };
        found.push((token, line));
        rest = &rest[length..];
    }
    Ok(found)
}

struct Reader {
    tokens: Vec<(Token, usize)>,
    next: usize,
}

impl Reader {
    fn line(&self) -> usize {
        let at = self.next.min(self.tokens.len().saturating_sub(1));
        self.tokens.get(at).map_or(1, |(_, line)| *line)
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.next).map(|(token, _)| token)
    }

    fn take(&mut self, sign: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Sign(other)) if *other == sign);
        self.next += usize::from(found);
        found
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        if self.take(sign) {
            return Ok(());
        }
        Err(wrong(self.line(), format!("{sign} is missing")))
    }

    fn term(&mut self) -> Result<Term> {
        let term = match self.peek() {
            Some(Token::Variable(name)) => Term::Variable(name.clone()),
            Some(Token::Word(name) | Token::Quoted(name)) => Term::Name(name.clone()),
            Some(Token::Number(number)) => Term::Number(*number),
            _ => return Err(wrong(self.line(), "a name, a number or a variable is missing")),
        };
        self.next += 1;
        Ok(term)
    }

    fn atom(&mut self) -> Result<Atom> {
        let Some(Token::Word(relation)) = self.peek() else {
            return Err(wrong(self.line(), "the name of a relation is missing"));
        };
        let relation = relation.clone();
        self.next += 1;
        let mut terms = Vec::new();
        if self.take("(") {
            loop {
                terms.push(self.term()?);
                if !self.take(",") {
                    break;
                }
            }
            self.need(")")?;
        }
        Ok(Atom { relation, terms })
    }

    fn literal(&mut self) -> Result<Literal> {
        let after = self.tokens.get(self.next + 1).map(|(token, _)| token);
        match (self.peek(), after) {
            (Some(Token::Word(word)), Some(Token::Word(_))) if word == "not" => {
                self.next += 1;
                return Ok(Literal::Fails(self.atom()?));
            }
            (_, Some(Token::Sign("<" | "<=" | ">" | ">=" | "=" | "!="))) => {}
            _ => return Ok(Literal::Holds(self.atom()?)),
        }
        let left = self.term()?;
        let compare = match self.peek() {
            Some(Token::Sign("<")) => Compare::Less,
            Some(Token::Sign("<=")) => Compare::LessOrEqual,
            Some(Token::Sign(">")) => Compare::More,
            Some(Token::Sign(">=")) => Compare::MoreOrEqual,
            Some(Token::Sign("=")) => Compare::Equal,
            _ => Compare::Different,
        };
        self.next += 1;
        Ok(Literal::Compares(compare, [left, self.term()?]))
    }

    fn clause(&mut self) -> Result<Clause> {
        let line = self.line();
        let head = self.atom()?;
        let mut body = Vec::new();
        if self.take(":-") {
            loop {
                body.push(self.literal()?);
                if !self.take(",") {
                    break;
                }
            }
        }
        self.need(".")?;
        Ok(Clause { head, body, line })
    }
}

pub(crate) fn read(text: &str) -> Result<Vec<Clause>> {
    let mut reader = Reader {
        tokens: tokens(text)?,
        next: 0,
    };
    let mut clauses = Vec::new();
    while reader.peek().is_some() {
        clauses.push(reader.clause()?);
    }
    Ok(clauses)
}
