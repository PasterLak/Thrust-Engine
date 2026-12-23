const INLINE: usize = 64;

pub(crate) struct Stack<T> {
    inline: [T; INLINE],
    length: usize,
    overflow: Vec<T>,
}

impl<T: Copy + Default> Stack<T> {
    #[inline]
    pub fn with(first: T) -> Self {
        let mut inline = [T::default(); INLINE];
        inline[0] = first;
        Self {
            inline,
            length: 1,
            overflow: Vec::new(),
        }
    }

    #[inline]
    pub fn push(&mut self, value: T) {
        match self.inline.get_mut(self.length) {
            Some(slot) => {
                *slot = value;
                self.length += 1;
            }
            None => self.overflow.push(value),
        }
    }

    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if let Some(value) = self.overflow.pop() {
            return Some(value);
        }
        self.length = self.length.checked_sub(1)?;
        Some(self.inline[self.length])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_is_kept_past_the_inline_capacity() {
        let mut stack = Stack::with(0);
        (1..200).for_each(|value| stack.push(value));
        for expected in (0..200).rev() {
            assert_eq!(stack.pop(), Some(expected));
        }
        assert_eq!(stack.pop(), None);
    }
}
