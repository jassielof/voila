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
            if let Some(text) = source.get(start..start + node.len()) {
                if !text.is_empty() {
                    tokens.push(Token {
                        kind: node.kind(),
                        text: text.to_string(),
                        context,
                    });
                }
            }
            return;
        }
        SyntaxKind::LineComment | SyntaxKind::BlockComment => return,
        _ => {}
    }

    let children: Vec<&SyntaxNode> = node.children().collect();
    if children.is_empty() {
        if let Some(text) = source.get(start..start + node.len()) {
            if !text.is_empty() {
                tokens.push(Token {
                    kind: node.kind(),
                    text: text.to_string(),
                    context,
                });
            }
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

    for token in tokens {
        if matches!(token.kind, SyntaxKind::Space | SyntaxKind::Parbreak) {
            pending_space = Some(merge_space(pending_space, token));
            continue;
        }

        if let Some(space) = pending_space.take() {
            if let Some(rendered) = render_space(&space, prev_non_space, token) {
                out.push_str(rendered);
            }
        } else if let Some(prev) = prev_non_space {
            if needs_separator(prev, token) {
                out.push(' ');
            }
        }

        out.push_str(&token.text);
        prev_non_space = Some(token);
    }

    out.trim_matches([' ', '\t', '\r', '\n']).to_string()
}

fn merge_space(existing: Option<Token>, incoming: &Token) -> Token {
    let Some(existing) = existing else {
        return incoming.clone();
    };
    if existing.kind == SyntaxKind::Parbreak || incoming.kind == SyntaxKind::Parbreak {
        return Token {
            kind: SyntaxKind::Parbreak,
            text: "\n\n".to_string(),
            context: existing.context,
        };
    }
    let newlines = existing.text.bytes().filter(|&b| b == b'\n').count()
        + incoming.text.bytes().filter(|&b| b == b'\n').count();
    if newlines >= 2 && (existing.context == Context::Markup || incoming.context == Context::Markup)
    {
        return Token {
            kind: SyntaxKind::Parbreak,
            text: "\n\n".to_string(),
            context: Context::Markup,
        };
    }
    if newlines >= 1 {
        return Token {
            kind: SyntaxKind::Space,
            text: "\n".to_string(),
            context: existing.context,
        };
    }
    existing
}

fn render_space(space: &Token, prev: Option<&Token>, next: &Token) -> Option<&'static str> {
    let prev = prev?;
    match space.context {
        Context::Markup => {
            if space.kind == SyntaxKind::Parbreak {
                Some("\n\n")
            } else if space.text.contains('\n') {
                Some("\n")
            } else {
                Some(" ")
            }
        }
        Context::Math => {
            if space.text.contains('\n') {
                Some("\n")
            } else {
                Some(" ")
            }
        }
        Context::TightCode => needs_separator(prev, next).then_some(" "),
        Context::Code => {
            if space.text.contains('\n') {
                if is_opening_bracket(prev.kind)
                    || is_closing_bracket(next.kind)
                    || prev.kind == SyntaxKind::Comma
                {
                    return needs_separator(prev, next).then_some(" ");
                }
                return Some("\n");
            }
            needs_separator(prev, next).then_some(" ")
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
    if (prev.kind == SyntaxKind::Minus || next.kind == SyntaxKind::Minus)
        && (is_word_like(prev) || is_word_like(next))
    {
        return true;
    }

    if is_word_like(prev) && is_word_like(next) {
        return true;
    }

    if prev.kind == SyntaxKind::Eq && matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Gt) {
        return true;
    }
    // `<` followed by an identifier starts a Typst `<label>` instead of less-than.
    if prev.kind == SyntaxKind::Lt
        && (matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Lt) || is_word_like(next))
    {
        return true;
    }
    if prev.kind == SyntaxKind::Gt && matches!(next.kind, SyntaxKind::Eq | SyntaxKind::Gt) {
        return true;
    }

    false
}

fn is_word_like(token: &Token) -> bool {
    let mut chars = token.text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let last = chars.last().unwrap_or(first);
    is_ident_char(first) || is_ident_char(last)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
