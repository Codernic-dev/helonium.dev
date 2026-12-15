// SPDX-License-Identifier: Apache-2.0

use crate::intern::Sym;
use crate::span::Span;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    // Literals & Identifiers
    Ident(Sym),
    Int(i64),
    Float(u64),
    Str(Sym),

    // Keywords (Rust syntax)
    KwPub,
    KwMod,
    KwUse,
    KwFor,
    KwFn,
    KwImpl,
    KwLet,
    KwMut,
    KwStruct,
    KwEnum,
    KwMatch,
    KwIf,
    KwElse,
    KwWhile,
    KwLoop,
    KwBreak,
    KwContinue,
    KwReturn,
    KwTrue,
    KwFalse,

    // Delimiters
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,

    // Punctuation & Operators
    Comma,
    Colon,
    ColonColon,
    Semi,
    Dot,
    Arrow,    // ->
    FatArrow, // =>
    Hash,     // #

    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    AmpAmp,
    Pipe,
    PipePipe,
    Caret,
    Bang,

    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,

    EqEq,
    BangEq,
    Lt,
    Le,
    LtLt,
    Gt,
    Ge,
    Question,
    QuestionQuestion,

    Eof,
}

impl Tok {
    fn match_double_punct(b: u8, next: u8) -> Option<Tok> {
        match (b, next) {
            (b'-', b'>') => Some(Tok::Arrow),
            (b'=', b'>') => Some(Tok::FatArrow),
            (b':', b':') => Some(Tok::ColonColon),
            (b'=', b'=') => Some(Tok::EqEq),
            (b'!', b'=') => Some(Tok::BangEq),
            (b'<', b'=') => Some(Tok::Le),
            (b'<', b'<') => Some(Tok::LtLt),
            (b'>', b'=') => Some(Tok::Ge),
            (b'&', b'&') => Some(Tok::AmpAmp),
            (b'|', b'|') => Some(Tok::PipePipe),
            (b'+', b'=') => Some(Tok::PlusEq),
            (b'-', b'=') => Some(Tok::MinusEq),
            (b'*', b'=') => Some(Tok::StarEq),
            (b'/', b'=') => Some(Tok::SlashEq),
            (b'?', b'?') => Some(Tok::QuestionQuestion),
            _ => None,
        }
    }

    fn match_single_punct(b: u8) -> Option<Tok> {
        match b {
            b'(' => Some(Tok::LParen), b')' => Some(Tok::RParen),
            b'{' => Some(Tok::LBrace), b'}' => Some(Tok::RBrace),
            b'[' => Some(Tok::LBracket), b']' => Some(Tok::RBracket),
            b',' => Some(Tok::Comma), b':' => Some(Tok::Colon),
            b';' => Some(Tok::Semi), b'.' => Some(Tok::Dot),
            b'#' => Some(Tok::Hash), b'+' => Some(Tok::Plus),
            b'-' => Some(Tok::Minus), b'*' => Some(Tok::Star),
            b'/' => Some(Tok::Slash), b'%' => Some(Tok::Percent),
            b'&' => Some(Tok::Amp), b'|' => Some(Tok::Pipe), b'^' => Some(Tok::Caret), b'!' => Some(Tok::Bang),
            b'=' => Some(Tok::Eq), b'<' => Some(Tok::Lt),
            b'>' => Some(Tok::Gt), b'?' => Some(Tok::Question), _ => None,
        }
    }

    pub fn match_punct(b: u8, next: u8) -> Option<(Tok, usize)> {
        if let Some(tok) = Self::match_double_punct(b, next) {
            Some((tok, 2))
        } else {
            Self::match_single_punct(b).map(|tok| (tok, 1))
        }
    }
}

/// Structure-of-Arrays token stream: keeps `kinds` tightly packed in L1 cache during parsing.
pub struct TokenStream {
    pub kinds: Vec<Tok>,
    pub spans: Vec<Span>,
}
