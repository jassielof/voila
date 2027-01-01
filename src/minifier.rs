use std::borrow::Cow;

use typst_syntax::{SyntaxKind, SyntaxNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Context {
    Markup,
    Code,
    CodeStmt,
    TightCode,
    Math,
}

#[derive(Debug, Clone)]
struct Token {
    kind: SyntaxKind,
    text: String,
    context: Context,
    is_comment: bool,
    in_decl: bool,
    starts_decl: bool,
    ends_decl: bool,
    ends_heading: bool,
}

impl Token {
    fn new(kind: SyntaxKind, text: String, context: Context) -> Self {
        Self {
            kind,
            text,
            context,
            is_comment: false,
            in_decl: false,
            starts_decl: false,
            ends_decl: false,
            ends_heading: false,
        }
    }

    fn is_trivia(&self) -> bool {
        self.is_comment || matches!(self.kind, SyntaxKind::Space | SyntaxKind::Parbreak)
    }
}

/// Lossless-semantics, CST-driven Typst minifier powered directly by `typst-syntax`.
pub fn minify(source: &str) -> String {
    let root = typst_syntax::parse(source);
    let mut tokens = Vec::new();
    collect_tokens(&root, source, 0, Context::Markup, false, &mut tokens);
    emit(&tokens)
}

fn is_decl_node(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::ModuleImport
            | SyntaxKind::SetRule
            | SyntaxKind::ShowRule
            | SyntaxKind::LetBinding
    )
}

fn is_trivia_kind(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Space
            | SyntaxKind::Parbreak
            | SyntaxKind::LineComment
            | SyntaxKind::BlockComment
    )
}

fn trailing_comma_index(kind: SyntaxKind, children: &[&SyntaxNode]) -> Option<usize> {
    let allow_single = matches!(
        kind,
        SyntaxKind::Args
            | SyntaxKind::Params
            | SyntaxKind::Dict
            | SyntaxKind::Destructuring
            | SyntaxKind::ImportItems
    );
    let is_array = kind == SyntaxKind::Array;
    if !allow_single && !is_array {
        return None;
    }

    let mut comma_count = 0usize;
    let mut last_comma = None;
    let mut saw_right_paren = false;
    for (idx, child) in children.iter().enumerate() {
        let k = child.kind();
        if is_trivia_kind(k) {
            continue;
        }
        if k == SyntaxKind::Comma {
            comma_count += 1;
            last_comma = Some(idx);
        } else if k == SyntaxKind::RightParen {
            saw_right_paren = true;
            break;
        } else {
            last_comma = None;
        }
    }

    if !saw_right_paren {
        return None;
    }
    // Single-element arrays like `("calt",)` require their trailing comma.
    if is_array && comma_count < 2 {
        return None;
    }
    last_comma
}

fn collect_tokens(
    node: &SyntaxNode,
    source: &str,
    start: usize,
    context: Context,
    in_decl: bool,
    tokens: &mut Vec<Token>,
) {
    match node.kind() {
        SyntaxKind::Raw | SyntaxKind::Str | SyntaxKind::Error => {
            if let Some(text) = source.get(start..start + node.len())
                && !text.is_empty()
            {
                let mut tok = Token::new(node.kind(), text.to_string(), context);
                tok.in_decl = in_decl;
                tokens.push(tok);
            }
            return;
        }
        SyntaxKind::LineComment | SyntaxKind::BlockComment => {
            let mut tok = Token::new(node.kind(), String::new(), context);
            tok.is_comment = true;
            tok.in_decl = in_decl;
            tokens.push(tok);
            return;
        }
        _ => {}
    }

    let children: Vec<&SyntaxNode> = node.children().collect();
    if children.is_empty() {
        if let Some(text) = source.get(start..start + node.len())
            && !text.is_empty()
        {
            let mut tok = Token::new(node.kind(), text.to_string(), context);
            tok.in_decl = in_decl;
            tokens.push(tok);
        }
        return;
    }

    let child_ctx = next_context(node.kind(), context);
    let drop_comma = trailing_comma_index(node.kind(), &children);
    let is_markup = node.kind() == SyntaxKind::Markup;

    let mut cursor = start;
    let mut i = 0;
    while i < children.len() {
        let child = children[i];
        let child_len = child.len();

        if drop_comma == Some(i) {
            cursor += child_len;
            i += 1;
            continue;
        }

        if is_markup
            && child.kind() == SyntaxKind::Hash
            && i + 1 < children.len()
            && is_decl_node(children[i + 1].kind())
        {
            let decl_node = children[i + 1];
            let decl_len = decl_node.len();
            let before = tokens.len();

            collect_tokens(child, source, cursor, child_ctx, true, tokens);
            if let Some(hash_tok) = tokens.get_mut(before) {
                hash_tok.starts_decl = true;
            }
            collect_tokens(
                decl_node,
                source,
                cursor + child_len,
                child_ctx,
                true,
                tokens,
            );
            if let Some(last) = tokens[before..].iter_mut().rev().find(|t| !t.is_trivia()) {
                last.ends_decl = true;
            }

            cursor += child_len + decl_len;
            i += 2;
            continue;
        }

        if is_markup && child.kind() == SyntaxKind::Heading {
            let before = tokens.len();
            collect_tokens(child, source, cursor, child_ctx, in_decl, tokens);
            if let Some(last) = tokens[before..].iter_mut().rev().find(|t| !t.is_trivia()) {
                last.ends_heading = true;
            }
            cursor += child_len;
            i += 1;
            continue;
        }

        collect_tokens(child, source, cursor, child_ctx, in_decl, tokens);
        cursor += child_len;
        i += 1;
    }
}

fn next_context(kind: SyntaxKind, current: Context) -> Context {
    match kind {
        SyntaxKind::Markup | SyntaxKind::ContentBlock => Context::Markup,
        SyntaxKind::Equation | SyntaxKind::Math => Context::Math,
        SyntaxKind::Code => Context::CodeStmt,
        SyntaxKind::Args
        | SyntaxKind::Params
        | SyntaxKind::Array
        | SyntaxKind::Dict
        | SyntaxKind::Parenthesized
        | SyntaxKind::Destructuring
        | SyntaxKind::ImportItems => Context::TightCode,
        SyntaxKind::CodeBlock
        | SyntaxKind::LetBinding
        | SyntaxKind::SetRule
        | SyntaxKind::ShowRule
        | SyntaxKind::ModuleImport
        | SyntaxKind::ModuleInclude
        | SyntaxKind::Conditional
        | SyntaxKind::WhileLoop
        | SyntaxKind::ForLoop
        | SyntaxKind::Closure
        | SyntaxKind::Binary
        | SyntaxKind::Unary
        | SyntaxKind::FuncCall
        | SyntaxKind::FieldAccess
        | SyntaxKind::Named
        | SyntaxKind::Keyed
        | SyntaxKind::Contextual
        | SyntaxKind::FuncReturn
        | SyntaxKind::LoopBreak
        | SyntaxKind::LoopContinue
        | SyntaxKind::DestructAssignment => Context::Code,
        _ => current,
    }
}

fn emit(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut prev_non_space: Option<&Token> = None;
    let mut pending_space: Option<Token> = None;
    let mut saw_comment = false;
    let mut seen_content = false;

    for token in tokens {
        if token.is_comment {
            saw_comment = true;
            continue;
        }

        if matches!(token.kind, SyntaxKind::Space | SyntaxKind::Parbreak) {
            pending_space = Some(merge_space(pending_space, token));
            continue;
        }

        if let Some(space) = pending_space.take() {
            if let Some(rendered) = render_space(&space, prev_non_space, token, seen_content) {
                out.push_str(&rendered);
            }
        } else if saw_comment
            && let Some(prev) = prev_non_space
            && needs_separator(prev, token)
        {
            out.push(' ');
        }
        saw_comment = false;

        out.push_str(&token.text);
        if !token.in_decl {
            seen_content = true;
        }
        prev_non_space = Some(token);
    }

    out.trim_matches([' ', '\t', '\r', '\n']).to_string()
}

fn trailing_indent(text: &str) -> &str {
    text.rsplit('\n')
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
}

fn merge_space(existing: Option<Token>, incoming: &Token) -> Token {
    let Some(existing) = existing else {
        return incoming.clone();
    };
    let indent = if incoming.text.contains('\n') {
        trailing_indent(&incoming.text)
    } else {
        ""
    };
    if existing.kind == SyntaxKind::Parbreak || incoming.kind == SyntaxKind::Parbreak {
        return Token::new(
            SyntaxKind::Parbreak,
            format!("\n\n{indent}"),
            existing.context,
        );
    }
    let newlines = existing.text.bytes().filter(|&b| b == b'\n').count()
        + incoming.text.bytes().filter(|&b| b == b'\n').count();
    if newlines >= 2 && (existing.context == Context::Markup || incoming.context == Context::Markup)
    {
        return Token::new(
            SyntaxKind::Parbreak,
            format!("\n\n{indent}"),
            Context::Markup,
        );
    }
    if newlines >= 1 {
        let kept_indent = if incoming.text.contains('\n') {
            indent
        } else {
            trailing_indent(&existing.text)
        };
        return Token::new(
            SyntaxKind::Space,
            format!("\n{kept_indent}"),
            existing.context,
        );
    }
    existing
}

fn is_line_start_marker(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::HeadingMarker
            | SyntaxKind::ListMarker
            | SyntaxKind::EnumMarker
            | SyntaxKind::TermMarker
    )
}

fn render_space<'a>(
    space: &'a Token,
    prev: Option<&Token>,
    next: &Token,
    seen_content: bool,
) -> Option<Cow<'a, str>> {
    let prev = prev?;
    match space.context {
        Context::Markup => {
            // Collapse whitespace/blank lines between consecutive `#import`/`#set`/`#show`/`#let`.
            if prev.ends_decl && next.starts_decl {
                return Some(Cow::Borrowed(";"));
            }

            // Before any content has been emitted, declarations need no blank line after them.
            if prev.ends_decl && !seen_content {
                if is_line_start_marker(next.kind) {
                    let indent =
                        if next.kind != SyntaxKind::HeadingMarker && space.text.contains('\n') {
                            trailing_indent(&space.text)
                        } else {
                            ""
                        };
                    return if indent.is_empty() {
                        Some(Cow::Borrowed("\n"))
                    } else {
                        Some(Cow::Owned(format!("\n{indent}")))
                    };
                }
                return Some(Cow::Borrowed(";"));
            }

            // Headings are block-level: a single newline before or after is sufficient.
            if next.kind == SyntaxKind::HeadingMarker || prev.ends_heading {
                if space.kind == SyntaxKind::Parbreak || space.text.contains('\n') {
                    return Some(Cow::Borrowed("\n"));
                }
                return Some(Cow::Borrowed(" "));
            }

            let preserve_indent = matches!(
                next.kind,
                SyntaxKind::ListMarker | SyntaxKind::EnumMarker | SyntaxKind::TermMarker
            );
            let indent = if preserve_indent && space.text.contains('\n') {
                trailing_indent(&space.text)
            } else {
                ""
            };
            if space.kind == SyntaxKind::Parbreak {
                if indent.is_empty() {
                    Some(Cow::Borrowed("\n\n"))
                } else {
                    Some(Cow::Owned(format!("\n\n{indent}")))
                }
            } else if space.text.contains('\n') {
                if indent.is_empty() {
                    Some(Cow::Borrowed("\n"))
                } else {
                    Some(Cow::Owned(format!("\n{indent}")))
                }
            } else {
                Some(Cow::Borrowed(" "))
            }
        }
        Context::Math => {
            if space.text.contains('\n') {
                Some(Cow::Borrowed("\n"))
            } else {
                Some(Cow::Borrowed(" "))
            }
        }
        Context::TightCode => needs_separator(prev, next).then_some(Cow::Borrowed(" ")),
        Context::CodeStmt => {
            if space.text.contains('\n') {
                if is_opening_bracket(prev.kind)
                    || is_closing_bracket(next.kind)
                    || prev.kind == SyntaxKind::Comma
                    || next.kind == SyntaxKind::Else
                {
                    return needs_separator(prev, next).then_some(Cow::Borrowed(" "));
                }
                if prev.kind == SyntaxKind::Semicolon {
                    return None;
                }
                return Some(Cow::Borrowed(";"));
            }
            needs_separator(prev, next).then_some(Cow::Borrowed(" "))
        }
        Context::Code => {
            if space.text.contains('\n') {
                if is_opening_bracket(prev.kind)
                    || is_closing_bracket(next.kind)
                    || prev.kind == SyntaxKind::Comma
                    || next.kind == SyntaxKind::Else
                {
                    return needs_separator(prev, next).then_some(Cow::Borrowed(" "));
                }
                return Some(Cow::Borrowed("\n"));
            }
            needs_separator(prev, next).then_some(Cow::Borrowed(" "))
        }
    }
}

fn is_opening_bracket(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::LeftParen | SyntaxKind::LeftBrace | SyntaxKind::LeftBracket
    )
}

fn is_closing_bracket(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::RightParen | SyntaxKind::RightBrace | SyntaxKind::RightBracket
    )
}

fn needs_separator(prev: &Token, next: &Token) -> bool {
    if (prev.kind == SyntaxKind::Minus
        && (starts_with_word(next) || next.kind == SyntaxKind::Minus))
        || (ends_with_word(prev) && next.kind == SyntaxKind::Minus)
    {
        return true;
    }

    if ends_with_word(prev) && starts_with_word(next) {
        return true;
    }

    if prev.kind == SyntaxKind::Eq && matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Gt) {
        return true;
    }
    // `<` followed by an identifier starts a Typst `<label>` instead of less-than.
    if prev.kind == SyntaxKind::Lt
        && (matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Lt) || starts_with_word(next))
    {
        return true;
    }
    if prev.kind == SyntaxKind::Gt && matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Gt) {
        return true;
    }
    if matches!(
        prev.kind,
        SyntaxKind::Bang | SyntaxKind::Plus | SyntaxKind::Star | SyntaxKind::Slash
    ) && next.kind == SyntaxKind::Eq
    {
        return true;
    }

    false
}

fn ends_with_word(token: &Token) -> bool {
    if token.kind == SyntaxKind::Underscore {
        return false;
    }
    token.text.chars().last().is_some_and(is_ident_char)
}

fn starts_with_word(token: &Token) -> bool {
    if token.kind == SyntaxKind::Underscore {
        return false;
    }
    token.text.chars().next().is_some_and(is_ident_char)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
