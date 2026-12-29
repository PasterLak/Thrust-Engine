use crate::formula::{Ask, Formula};
use crate::mind::{Block, Mind, Step, When};
use crate::state::LEVELS;
use crate::words::{Token, Words};
use thrust_core::Result;

const MOST_ITEMS: usize = 0xff00;
const MOST_WHENS: usize = 16;

pub(crate) struct Reader<'w, 't> {
    pub words: &'w mut Words<'t>,
    pub deeds: Vec<Ask>,
}

impl Reader<'_, '_> {
    pub fn mind(&mut self) -> Result<Mind> {
        if !self.words.take("mind") {
            return Err(self.words.unfit("a file holds `mind name { }`, not"));
        }
        let Token::Word(name) = self.words.peek().clone() else {
            return Err(self.words.unfit("the mind needs a name before"));
        };
        self.words.next();
        self.deeds.clear();
        let body = self.block(0)?;
        Ok(Mind {
            name,
            body,
            deeds: std::mem::take(&mut self.deeds),
        })
    }

    fn block(&mut self, level: usize) -> Result<Block> {
        if level >= LEVELS {
            return Err(self.words.unfit("too many blocks in blocks at"));
        }
        self.words.need("{")?;
        let mut block = Block::default();
        while !self.words.take("}") {
            if block.whens.len() + block.steps.len() >= MOST_ITEMS {
                return Err(self.words.unfit("too many lines before"));
            }
            if self.words.is("when") && block.whens.len() == MOST_WHENS {
                return Err(self.words.unfit("a block has at most 16 lines with"));
            }
            let line = self.words.line();
            if self.words.take("when") {
                let start = Formula::take(self.words)?;
                let until = self.words.take("until").then(|| Formula::take(self.words));
                block.whens.push(When {
                    start,
                    until: until.transpose()?,
                    body: self.block(level + 1)?,
                    line,
                });
            } else {
                block.steps.push(self.step(level + 1)?);
            }
        }
        Ok(block)
    }

    fn step(&mut self, level: usize) -> Result<Step> {
        let line = self.words.line();
        if self.words.sets() {
            self.deeds.push(Ask::set(self.words)?);
            return Ok(Step::Deed(self.deeds.len()));
        }
        if self.words.take("wait") {
            return Ok(Step::Wait(Formula::take(self.words)?, line));
        }
        if self.words.take("repeat") {
            let count = Formula::take(self.words)?;
            return Ok(Step::Repeat(count, self.block(level + 1)?));
        }
        if self.words.take("if") {
            let mut arms = Vec::new();
            loop {
                let ask = Formula::take(self.words)?;
                arms.push((Some(ask), self.block(level + 1)?));
                if !self.words.take("else") {
                    break;
                }
                if !self.words.take("if") {
                    arms.push((None, self.block(level + 1)?));
                    break;
                }
            }
            return Ok(Step::If(arms));
        }
        if self.words.take("choose") {
            self.words.need("{")?;
            let mut wants = Vec::new();
            while !self.words.take("}") {
                self.words.need("want")?;
                let value = Formula::take(self.words)?;
                wants.push((value, self.block(level + 1)?));
            }
            return Ok(Step::Choose(wants));
        }
        self.deeds.push(Ask::take(self.words, 0)?);
        Ok(Step::Deed(self.deeds.len()))
    }
}
