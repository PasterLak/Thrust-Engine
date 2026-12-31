#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
    Wide,
    High,
    Move,
    Plus,
}

impl Cursor {
    pub fn name(self) -> &'static str {
        match self {
            Self::Arrow => "default",
            Self::Hand => "pointer",
            Self::Text => "text",
            Self::Wide => "ew-resize",
            Self::High => "ns-resize",
            Self::Move => "move",
            Self::Plus => "copy",
        }
    }
}
