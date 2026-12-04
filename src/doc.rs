//! Document model: styled blocks, the only thing Folio keeps from a book's markup.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub italic: bool,
    pub bold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Para,
    Heading(u8),
    Quote,
    ListItem,
    SceneBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// Hard line breaks are '\n' inside span text.
    pub spans: Vec<Span>,
}
