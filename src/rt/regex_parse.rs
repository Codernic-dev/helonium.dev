// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Debug)]
pub enum Inst {
    Char(char),
    Any,
    Digit,
    Word,
    Space,
    Class(Vec<(char, char)>, bool),
    Split(usize, usize),
    Jump(usize),
    Start,
    End,
    Match,
}

#[derive(Clone, Debug)]
pub enum Ast {
    Lit(char),
    Any,
    Digit,
    Word,
    Space,
    Class(Vec<(char, char)>, bool),
    Start,
    End,
    Seq(Vec<Ast>),
    Alt(Vec<Ast>),
    Star(Box<Ast>),
    Plus(Box<Ast>),
    Quest(Box<Ast>),
}

fn parse_class(chars: &mut std::iter::Peekable<std::str::Chars>) -> Ast {
    let negated = if chars.peek() == Some(&'^') { chars.next(); true } else { false };
    let mut ranges = Vec::new();
    while let Some(c) = chars.next() {
        if c == ']' { break; }
        if chars.peek() == Some(&'-') {
            chars.next();
            if let Some(end) = chars.next() {
                if end == ']' { ranges.push((c, c)); ranges.push(('-', '-')); break; }
                ranges.push((c, end));
            } else { ranges.push((c, c)); }
        } else { ranges.push((c, c)); }
    }
    Ast::Class(ranges, negated)
}

fn parse_atom(chars: &mut std::iter::Peekable<std::str::Chars>) -> Option<Ast> {
    let c = chars.next()?;
    match c {
        '.' => Some(Ast::Any),
        '^' => Some(Ast::Start),
        '$' => Some(Ast::End),
        '[' => Some(parse_class(chars)),
        '(' => {
            let inner = parse_expr(chars);
            if chars.peek() == Some(&')') { chars.next(); }
            Some(inner)
        }
        '\\' => match chars.next()? {
            'd' => Some(Ast::Digit),
            'w' => Some(Ast::Word),
            's' => Some(Ast::Space),
            't' => Some(Ast::Lit('\t')),
            'n' => Some(Ast::Lit('\n')),
            'r' => Some(Ast::Lit('\r')),
            other => Some(Ast::Lit(other)),
        },
        other => Some(Ast::Lit(other)),
    }
}

fn parse_factor(chars: &mut std::iter::Peekable<std::str::Chars>) -> Option<Ast> {
    let atom = parse_atom(chars)?;
    match chars.peek() {
        Some(&'*') => { chars.next(); Some(Ast::Star(Box::new(atom))) }
        Some(&'+') => { chars.next(); Some(Ast::Plus(Box::new(atom))) }
        Some(&'?') => { chars.next(); Some(Ast::Quest(Box::new(atom))) }
        _ => Some(atom),
    }
}

fn parse_seq(chars: &mut std::iter::Peekable<std::str::Chars>) -> Ast {
    let mut list = Vec::new();
    while let Some(&c) = chars.peek() {
        if c == '|' || c == ')' { break; }
        if let Some(node) = parse_factor(chars) { list.push(node); }
        else { break; }
    }
    if list.len() == 1 { list.pop().unwrap_or(Ast::Seq(Vec::new())) } else { Ast::Seq(list) }
}

fn parse_expr(chars: &mut std::iter::Peekable<std::str::Chars>) -> Ast {
    let mut alts = vec![parse_seq(chars)];
    while chars.peek() == Some(&'|') {
        chars.next();
        alts.push(parse_seq(chars));
    }
    if alts.len() == 1 { alts.pop().unwrap_or(Ast::Alt(Vec::new())) } else { Ast::Alt(alts) }
}

fn compile_star(inner: &Ast, insts: &mut Vec<Inst>) {
    let split = insts.len();
    insts.push(Inst::Split(0, 0));
    let start = insts.len();
    compile_node(inner, insts);
    insts.push(Inst::Jump(split));
    let next = insts.len();
    insts[split] = Inst::Split(start, next);
}

fn compile_plus(inner: &Ast, insts: &mut Vec<Inst>) {
    let start = insts.len();
    compile_node(inner, insts);
    let next = insts.len() + 1;
    insts.push(Inst::Split(start, next));
}

fn compile_quest(inner: &Ast, insts: &mut Vec<Inst>) {
    let split = insts.len();
    insts.push(Inst::Split(0, 0));
    let start = insts.len();
    compile_node(inner, insts);
    let next = insts.len();
    insts[split] = Inst::Split(start, next);
}

fn compile_alt(alts: &[Ast], insts: &mut Vec<Inst>) {
    if alts.is_empty() { return; }
    if alts.len() == 1 { compile_node(&alts[0], insts); return; }
    let split = insts.len();
    insts.push(Inst::Split(0, 0));
    let b1 = insts.len();
    compile_node(&alts[0], insts);
    let jump = insts.len();
    insts.push(Inst::Jump(0));
    let b2 = insts.len();
    compile_alt(&alts[1..], insts);
    let next = insts.len();
    insts[split] = Inst::Split(b1, b2);
    insts[jump] = Inst::Jump(next);
}

fn compile_node(node: &Ast, insts: &mut Vec<Inst>) {
    match node {
        Ast::Lit(c) => insts.push(Inst::Char(*c)),
        Ast::Any => insts.push(Inst::Any),
        Ast::Digit => insts.push(Inst::Digit),
        Ast::Word => insts.push(Inst::Word),
        Ast::Space => insts.push(Inst::Space),
        Ast::Class(r, neg) => insts.push(Inst::Class(r.clone(), *neg)),
        Ast::Start => insts.push(Inst::Start),
        Ast::End => insts.push(Inst::End),
        Ast::Seq(nodes) => { for n in nodes { compile_node(n, insts); } }
        Ast::Star(inner) => compile_star(inner, insts),
        Ast::Plus(inner) => compile_plus(inner, insts),
        Ast::Quest(inner) => compile_quest(inner, insts),
        Ast::Alt(alts) => compile_alt(alts, insts),
    }
}

pub fn compile_regex(pat: &str) -> Vec<Inst> {
    let mut chars = pat.chars().peekable();
    let root = parse_expr(&mut chars);
    let mut insts = Vec::new();
    compile_node(&root, &mut insts);
    insts.push(Inst::Match);
    insts
}
