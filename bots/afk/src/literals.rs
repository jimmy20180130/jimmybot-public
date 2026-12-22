//! `s!("...")` marks the text and addresses the bot shows or sends; it is the literal itself.
macro_rules! s {
    ($text:literal) => {
        $text
    };
}
pub(crate) use s;
