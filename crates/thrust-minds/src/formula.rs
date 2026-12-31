use crate::Host;
use crate::words::{Token, Words, wrong};
use thrust_core::Result;

pub const UNRESOLVED: u32 = u32::MAX;
const DEEPEST: usize = 16;
const NESTED: usize = 32;
const KEYWORDS: [&str; 5] = ["and", "or", "not", "true", "false"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sum {
    Add,
    Subtract,
    Multiply,
    Divide,
    Less,
    LessOrEqual,
    More,
    MoreOrEqual,
    Equal,
    Different,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Number(f32),
    Ask(usize),
    Sum(Sum),
    Not,
    Truth,
    EndIfFalse(usize),
    EndIfTrue(usize),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Arg {
    pub text: String,
    pub formula: Formula,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Ask {
    pub name: String,
    pub id: u32,
    pub args: Vec<Arg>,
    pub text: String,
    pub line: usize,
}

impl Ask {
    pub fn resolve(&mut self, find: &mut impl FnMut(&Ask) -> u32) {
        self.id = find(self);
        for arg in &mut self.args {
            arg.formula.resolve(find);
        }
    }

    pub fn text_of(&self, place: usize) -> &str {
        self.args.get(place).map_or("", |arg| arg.text.as_str())
    }

    fn value(&self, host: &mut impl Host) -> Result<f32> {
        let value = host.value(self)?;
        Ok(if value.is_finite() { value } else { 0.0 })
    }

    pub fn number(&self, place: usize, host: &mut impl Host) -> Result<Option<f32>> {
        let arg = self.args.get(place);
        arg.map(|arg| arg.formula.value(host)).transpose()
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Formula {
    steps: Vec<Step>,
    asks: Vec<Ask>,
}

const LEVELS: [&[(&str, Sum)]; 3] = [
    &[
        ("<=", Sum::LessOrEqual),
        (">=", Sum::MoreOrEqual),
        ("==", Sum::Equal),
        ("=", Sum::Equal),
        ("!=", Sum::Different),
        ("<", Sum::Less),
        (">", Sum::More),
    ],
    &[("+", Sum::Add), ("-", Sum::Subtract)],
    &[("*", Sum::Multiply), ("/", Sum::Divide)],
];

impl Sum {
    fn of(self, one: f32, two: f32) -> f32 {
        let flag = |yes: bool| f32::from(u8::from(yes));
        match self {
            Self::Add => one + two,
            Self::Subtract => one - two,
            Self::Multiply => one * two,
            Self::Divide if two == 0.0 => 0.0,
            Self::Divide => one / two,
            Self::Less => flag(one < two),
            Self::LessOrEqual => flag(one <= two),
            Self::More => flag(one > two),
            Self::MoreOrEqual => flag(one >= two),
            Self::Equal => flag((one - two).abs() <= f32::EPSILON * one.abs().max(1.0)),
            Self::Different => flag((one - two).abs() > f32::EPSILON * one.abs().max(1.0)),
        }
    }
}

impl Formula {
    pub fn read(text: &str) -> Result<Self> {
        let mut words = Words::new(text)?;
        let formula = Self::take(&mut words)?;
        match words.peek() {
            Token::End => Ok(formula),
            _ => Err(words.unfit("a formula cannot go on with")),
        }
    }

    pub(crate) fn take(words: &mut Words) -> Result<Self> {
        Self::nested(words, 0)
    }

    fn nested(words: &mut Words, depth: usize) -> Result<Self> {
        let mut formula = Self::default();
        let line = words.line();
        formula.any(words, depth)?;
        let mut stack = 0_usize;
        for step in &formula.steps {
            match step {
                Step::Number(_) | Step::Ask(_) => stack += 1,
                Step::Sum(_) | Step::EndIfFalse(_) | Step::EndIfTrue(_) => stack -= 1,
                Step::Not | Step::Truth => {}
            }
            if stack > DEEPEST {
                return Err(wrong(line, "this formula is too long, split it"));
            }
        }
        Ok(formula)
    }

    fn any(&mut self, words: &mut Words, depth: usize) -> Result<()> {
        if depth > NESTED {
            return Err(words.unfit("too many brackets around"));
        }
        self.both(words, depth)?;
        while words.take("or") {
            self.skip(words, depth, Step::EndIfTrue, Self::both)?;
        }
        Ok(())
    }

    fn both(&mut self, words: &mut Words, depth: usize) -> Result<()> {
        self.not(words, depth)?;
        while words.take("and") {
            self.skip(words, depth, Step::EndIfFalse, Self::not)?;
        }
        Ok(())
    }

    fn skip(
        &mut self,
        words: &mut Words,
        depth: usize,
        kind: fn(usize) -> Step,
        next: fn(&mut Self, &mut Words, usize) -> Result<()>,
    ) -> Result<()> {
        let place = self.steps.len();
        self.steps.push(kind(0));
        next(self, words, depth)?;
        self.steps.push(Step::Truth);
        self.steps[place] = kind(self.steps.len());
        Ok(())
    }

    fn not(&mut self, words: &mut Words, depth: usize) -> Result<()> {
        if words.take("not") {
            if depth > NESTED {
                return Err(words.unfit("too many words before"));
            }
            self.not(words, depth + 1)?;
            self.steps.push(Step::Not);
            return Ok(());
        }
        self.sum(words, depth, 0)
    }

    fn sum(&mut self, words: &mut Words, depth: usize, level: usize) -> Result<()> {
        let Some(signs) = LEVELS.get(level) else {
            return self.one(words, depth);
        };
        let first = self.steps.len();
        self.sum(words, depth, level + 1)?;
        while let Some((sign, sum)) = signs.iter().find(|(sign, _)| words.is(sign)) {
            words.take(sign);
            self.sum(words, depth, level + 1)?;
            self.settle(first, *sum);
        }
        Ok(())
    }

    fn one(&mut self, words: &mut Words, depth: usize) -> Result<()> {
        if words.take("(") {
            self.any(words, depth + 1)?;
            return words.need(")");
        }
        if words.take("-") {
            if depth > NESTED {
                return Err(words.unfit("too many signs before"));
            }
            let first = self.steps.len();
            self.steps.push(Step::Number(0.0));
            self.one(words, depth + 1)?;
            self.settle(first, Sum::Subtract);
            return Ok(());
        }
        let step = match words.peek() {
            Token::Number(number) => Step::Number(*number),
            Token::Word(word) if word == "true" => Step::Number(1.0),
            Token::Word(word) if word == "false" => Step::Number(0.0),
            Token::Word(_) => {
                self.asks.push(Ask::take(words, depth)?);
                self.steps.push(Step::Ask(self.asks.len() - 1));
                return Ok(());
            }
            _ => return Err(words.unfit("a value is missing before")),
        };
        words.next();
        self.steps.push(step);
        Ok(())
    }

    fn settle(&mut self, first: usize, sum: Sum) {
        if let [Step::Number(one), Step::Number(two)] = self.steps[first..] {
            self.steps.truncate(first);
            self.steps.push(Step::Number(sum.of(one, two)));
        } else {
            self.steps.push(Step::Sum(sum));
        }
    }

    pub fn resolve(&mut self, find: &mut impl FnMut(&Ask) -> u32) {
        self.asks.iter_mut().for_each(|ask| ask.resolve(find));
    }

    pub fn asks(&self) -> &[Ask] {
        &self.asks
    }

    pub fn value(&self, host: &mut impl Host) -> Result<f32> {
        match self.steps[..] {
            [Step::Number(number)] => return Ok(number),
            [Step::Ask(ask)] => return self.asks[ask].value(host),
            [Step::Ask(ask), Step::Number(two), Step::Sum(sum)] => {
                return Ok(sum.of(self.asks[ask].value(host)?, two));
            }
            _ => {}
        }
        let (mut stack, mut top, mut at) = ([0.0_f32; DEEPEST + 1], 0, 0);
        while let Some(step) = self.steps.get(at) {
            at += 1;
            match *step {
                Step::Number(number) => {
                    top += 1;
                    stack[top] = number;
                }
                Step::Ask(ask) => {
                    let value = self.asks[ask].value(host)?;
                    top += 1;
                    stack[top] = value;
                }
                Step::Sum(sum) => {
                    top -= 1;
                    stack[top] = sum.of(stack[top], stack[top + 1]);
                }
                Step::Not => stack[top] = Sum::Equal.of(stack[top], 0.0),
                Step::Truth => stack[top] = Sum::Different.of(stack[top], 0.0),
                Step::EndIfFalse(end) | Step::EndIfTrue(end) => {
                    let yes = stack[top] != 0.0;
                    if yes == matches!(step, Step::EndIfTrue(_)) {
                        stack[top] = f32::from(u8::from(yes));
                        at = end;
                    } else {
                        top -= 1;
                    }
                }
            }
        }
        Ok(stack[top])
    }

    pub fn is_true(&self, host: &mut impl Host) -> Result<bool> {
        Ok(self.value(host)? != 0.0)
    }
}

impl Ask {
    pub(crate) fn take(words: &mut Words, depth: usize) -> Result<Self> {
        let (start, line) = (words.place(), words.line());
        let name = match words.peek() {
            Token::Word(name) if !KEYWORDS.contains(&name.as_str()) => name.clone(),
            _ => return Err(words.unfit("a name is missing before")),
        };
        words.next();
        let mut args = Vec::new();
        if words.take("(") && !words.take(")") {
            loop {
                args.push(Arg::take(words, depth + 1)?);
                if !words.take(",") {
                    words.need(")")?;
                    break;
                }
            }
        }
        let text = words.since(start).to_owned();
        Ok(Self {
            name,
            id: UNRESOLVED,
            args,
            text,
            line,
        })
    }

    pub(crate) fn set(words: &mut Words) -> Result<Self> {
        let (start, line) = (words.place(), words.line());
        words.next();
        let goal = Arg {
            text: words.since(start).to_owned(),
            formula: Formula::default(),
        };
        words.need("=")?;
        let value = Arg::take(words, 0)?;
        Ok(Self {
            name: "set".to_owned(),
            id: UNRESOLVED,
            args: vec![goal, value],
            text: words.since(start).to_owned(),
            line,
        })
    }
}

impl Arg {
    fn take(words: &mut Words, depth: usize) -> Result<Self> {
        if let Token::Quoted(text) = words.peek() {
            let text = text.clone();
            words.next();
            return Ok(Self {
                text,
                formula: Formula {
                    steps: vec![Step::Number(0.0)],
                    asks: Vec::new(),
                },
            });
        }
        let start = words.place();
        let formula = Formula::nested(words, depth)?;
        let text = words.since(start).to_owned();
        Ok(Self { text, formula })
    }
}
