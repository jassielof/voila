use std::borrow::Cow;

use typst_syntax::{SyntaxKind, SyntaxNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Context {
    Markup,
    Code,
    TightCode,
    Math,
}

#[derive(Debug, Clone)]
struct Token {
    kind: SyntaxKind,
    text: String,
    context: Context,
    is_comment: bool,
}

/// Lossless-semantics, CST-driven Typst minifier powered directly by `typst-syntax`.
pub fn minify(source: &str) -> String {
    let root = typst_syntax::parse(source);
    let mut tokens = Vec::new();
    collect_tokens(&root, source, 0, Context::Markup, &mut tokens);
    emit(&tokens)
}

fn collect_tokens(
    node: &SyntaxNode,
    source: &str,
    start: usize,
    context: Context,
    tokens: &mut Vec<Token>,
) {
    match node.kind() {
        SyntaxKind::Raw | SyntaxKind::Str | SyntaxKind::Error => {
            if let Some(text) = source.get(start..start + node.len())
                && !text.is_empty()
            {
                tokens.push(Token {
                    kind: node.kind(),
                    text: text.to_string(),
                    context,
                    is_comment: false,
                });
            }
            return;
        }
        SyntaxKind::LineComment | SyntaxKind::BlockComment => {
            tokens.push(Token {
                kind: node.kind(),
                text: String::new(),
                context,
                is_comment: true,
            });
            return;
        }
        _ => {}
    }

    let children: Vec<&SyntaxNode> = node.children().collect();
    if children.is_empty() {
        if let Some(text) = source.get(start..start + node.len())
            && !text.is_empty()
        {
            tokens.push(Token {
                kind: node.kind(),
                text: text.to_string(),
                context,
                is_comment: false,
            });
        }
        return;
    }

    let child_ctx = next_context(node.kind(), context);
    let mut cursor = start;
    for child in children {
        collect_tokens(child, source, cursor, child_ctx, tokens);
        cursor += child.len();
    }
}

fn next_context(kind: SyntaxKind, current: Context) -> Context {
    match kind {
        SyntaxKind::Markup | SyntaxKind::ContentBlock => Context::Markup,
        SyntaxKind::Equation | SyntaxKind::Math => Context::Math,
        SyntaxKind::Args
        | SyntaxKind::Params
        | SyntaxKind::Array
        | SyntaxKind::Dict
        | SyntaxKind::Parenthesized
        | SyntaxKind::Destructuring
        | SyntaxKind::ImportItems => Context::TightCode,
        SyntaxKind::Code
        | SyntaxKind::CodeBlock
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
            if let Some(rendered) = render_space(&space, prev_non_space, token) {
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
        return Token {
            kind: SyntaxKind::Parbreak,
            text: format!("\n\n{indent}"),
            context: existing.context,
            is_comment: false,
        };
    }
    let newlines = existing.text.bytes().filter(|&b| b == b'\n').count()
        + incoming.text.bytes().filter(|&b| b == b'\n').count();
    if newlines >= 2 && (existing.context == Context::Markup || incoming.context == Context::Markup)
    {
        return Token {
            kind: SyntaxKind::Parbreak,
            text: format!("\n\n{indent}"),
            context: Context::Markup,
            is_comment: false,
        };
    }
    if newlines >= 1 {
        let kept_indent = if incoming.text.contains('\n') {
            indent
        } else {
            trailing_indent(&existing.text)
        };
        return Token {
            kind: SyntaxKind::Space,
            text: format!("\n{kept_indent}"),
            context: existing.context,
            is_comment: false,
        };
    }
    existing
}

fn render_space<'a>(space: &'a Token, prev: Option<&Token>, next: &Token) -> Option<Cow<'a, str>> {
    let prev = prev?;
    match space.context {
        Context::Markup => {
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
        Context::Code => {
            if space.text.contains('\n') {
                if is_opening_bracket(prev.kind)
                    || is_closing_bracket(next.kind)
                    || prev.kind == SyntaxKind::Comma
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
