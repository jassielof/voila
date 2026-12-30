use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use typst_syntax::{SyntaxKind, SyntaxNode};

use crate::error::VoilaError;

/// Options controlling Typst file amalgamation.
#[derive(Debug, Clone)]
pub struct AmalgamateOptions {
    /// Project root used to resolve leading-slash paths (e.g. `"/sections/a.typ"`).
    /// Defaults to the entry file's parent directory.
    pub root_dir: Option<PathBuf>,
    /// Whether to embed static assets (`image`, `bibliography`, `json`, `yaml`, `csv`,
    /// `toml`, `xml`, `cbor`, `read`).
    pub embed_assets: bool,
}

impl Default for AmalgamateOptions {
    fn default() -> Self {
        Self {
            root_dir: None,
            embed_assets: true,
        }
    }
}

struct Edit {
    start: usize,
    end: usize,
    replacement: String,
}

struct HoistedModule {
    var_name: String,
    exports: Vec<String>,
    code: String,
}

struct EmbeddedAsset {
    var_name: String,
    expression: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum AssetKind {
    TextBytes,
    BinaryBytes,
    Utf8String,
}

/// Standard Z85 alphabet (85 printable ASCII chars excluding `"` and `\`).
const Z85_ALPHABET: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#";

/// Fast, branchless pure-Typst Z85 decoder using `array.chunks(5)` and native `int.to-bytes`.
const Z85_HELPER_SOURCE: &str = r#"#let __voila_z85_lut = {
  let t = (0,) * 128
  for (i, b) in array(bytes("0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#")).enumerate() { t.at(b) = i }
  t
}
#let __voila_z85(s, len) = {
  if len == 0 { return bytes(()) }
  let lut = __voila_z85_lut
  array(bytes(s)).chunks(5).map(c => ((((lut.at(c.at(0)) * 85 + lut.at(c.at(1))) * 85 + lut.at(c.at(2))) * 85 + lut.at(c.at(3))) * 85 + lut.at(c.at(4))).to-bytes(endian: "big", size: 4)).join().slice(0, len)
}"#;

/// Encodes arbitrary binary data into Z85 (5 ASCII chars per 4 bytes, zero-padded on the final chunk).
pub fn encode_z85(data: &[u8]) -> String {
    if data.is_empty() {
        return String::new();
    }
    let full_count = data.len();
    let padded_count = full_count.div_ceil(4) * 4;
    let mut out = Vec::with_capacity((padded_count / 4) * 5);

    let mut i = 0;
    while i < padded_count {
        let b0 = u32::from(*data.get(i).unwrap_or(&0));
        let b1 = u32::from(*data.get(i + 1).unwrap_or(&0));
        let b2 = u32::from(*data.get(i + 2).unwrap_or(&0));
        let b3 = u32::from(*data.get(i + 3).unwrap_or(&0));
        let mut v = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;

        let c4 = (v % 85) as usize;
        v /= 85;
        let c3 = (v % 85) as usize;
        v /= 85;
        let c2 = (v % 85) as usize;
        v /= 85;
        let c1 = (v % 85) as usize;
        v /= 85;
        let c0 = v as usize;

        out.push(Z85_ALPHABET[c0]);
        out.push(Z85_ALPHABET[c1]);
        out.push(Z85_ALPHABET[c2]);
        out.push(Z85_ALPHABET[c3]);
        out.push(Z85_ALPHABET[c4]);
        i += 4;
    }

    String::from_utf8(out).expect("Z85 alphabet is valid ASCII")
}

/// Amalgamates a multi-file Typst project into a single self-contained `.typ` file.
pub fn amalgamate(entry_file: &Path, options: AmalgamateOptions) -> Result<String, VoilaError> {
    if !entry_file.is_file() {
        return Err(VoilaError::with_detail(
            "Entry Typst file not found:",
            entry_file.display().to_string(),
        ));
    }

    let canonical_entry = fs::canonicalize(entry_file)
        .map_err(|e| VoilaError::with_detail("Failed to resolve entry file:", e.to_string()))?;
    let default_root = canonical_entry
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let root_dir = match &options.root_dir {
        Some(r) => fs::canonicalize(r).unwrap_or_else(|_| r.clone()),
        None => default_root,
    };

    let mut engine = Amalgamator {
        root_dir,
        options,
        needs_z85_helper: false,
        modules_by_path: HashMap::new(),
        module_order: Vec::new(),
        active_import_stack: HashSet::new(),
        active_include_stack: HashSet::new(),
        assets_by_key: HashMap::new(),
        asset_order: Vec::new(),
    };

    let body = engine.process_file(&canonical_entry)?;
    Ok(engine.assemble_document(&body))
}

struct Amalgamator {
    root_dir: PathBuf,
    options: AmalgamateOptions,
    needs_z85_helper: bool,
    modules_by_path: HashMap<PathBuf, HoistedModule>,
    module_order: Vec<PathBuf>,
    active_import_stack: HashSet<PathBuf>,
    active_include_stack: HashSet<PathBuf>,
    assets_by_key: HashMap<(PathBuf, AssetKind), EmbeddedAsset>,
    asset_order: Vec<(PathBuf, AssetKind)>,
}

impl Amalgamator {
    fn assemble_document(&self, body: &str) -> String {
        let mut sections = Vec::new();

        if self.needs_z85_helper {
            sections.push(Z85_HELPER_SOURCE.to_string());
        }

        if !self.asset_order.is_empty() {
            let lines: Vec<String> = self
                .asset_order
                .iter()
                .filter_map(|k| self.assets_by_key.get(k))
                .map(|a| format!("#let {} = {}", a.var_name, a.expression))
                .collect();
            sections.push(lines.join("\n"));
        }

        if !self.module_order.is_empty() {
            let blocks: Vec<String> = self
                .module_order
                .iter()
                .filter_map(|p| self.modules_by_path.get(p))
                .map(|m| format!("#let {} = {{\n{}\n}}", m.var_name, m.code))
                .collect();
            sections.push(blocks.join("\n\n"));
        }

        sections.push(body.to_string());
        sections.join("\n\n")
    }

    fn process_file(&mut self, canonical_path: &Path) -> Result<String, VoilaError> {
        let source = fs::read_to_string(canonical_path).map_err(|e| {
            VoilaError::with_detail(
                format!("Failed to read {}:", canonical_path.display()),
                e.to_string(),
            )
        })?;
        let tree = typst_syntax::parse(&source);
        let current_dir = canonical_path.parent().unwrap_or(Path::new("."));

        let mut edits = Vec::new();
        let mut module_namespaces = HashSet::new();
        self.collect_edits(
            &tree,
            &source,
            0,
            current_dir,
            &mut module_namespaces,
            &mut edits,
        )?;

        Ok(apply_edits(&edits, source.as_bytes()))
    }

    fn collect_edits(
        &mut self,
        node: &SyntaxNode,
        source: &str,
        node_start: usize,
        current_dir: &Path,
        module_namespaces: &mut HashSet<String>,
        edits: &mut Vec<Edit>,
    ) -> Result<(), VoilaError> {
        if matches!(
            node.kind(),
            SyntaxKind::LineComment
                | SyntaxKind::BlockComment
                | SyntaxKind::Raw
                | SyntaxKind::Str
                | SyntaxKind::Equation
        ) {
            return Ok(());
        }

        let children: Vec<&SyntaxNode> = node.children().collect();
        let mut offsets = Vec::with_capacity(children.len());
        let mut cursor = node_start;
        for ch in &children {
            offsets.push(cursor);
            cursor += ch.len();
        }

        if node.kind() == SyntaxKind::Markup {
            let mut i = 0;
            while i < children.len() {
                let child = children[i];
                let child_start = offsets[i];

                if child.kind() == SyntaxKind::Hash && i + 1 < children.len() {
                    let next = children[i + 1];
                    let next_start = offsets[i + 1];
                    let next_end = next_start + next.len();

                    match next.kind() {
                        SyntaxKind::ModuleInclude => {
                            if let Some(edit) = self.rewrite_include(
                                next,
                                source,
                                next_start,
                                child_start,
                                next_end,
                                true,
                                current_dir,
                            )? {
                                edits.push(edit);
                                i += 2;
                                continue;
                            }
                        }
                        SyntaxKind::ModuleImport => {
                            if let Some(edit) = self.rewrite_import(
                                next,
                                source,
                                next_start,
                                child_start,
                                next_end,
                                true,
                                current_dir,
                                module_namespaces,
                            )? {
                                edits.push(edit);
                                i += 2;
                                continue;
                            }
                        }
                        SyntaxKind::FuncCall => {
                            if self.options.embed_assets {
                                if let Some(edit) = self.rewrite_asset_call(
                                    next,
                                    source,
                                    next_start,
                                    true,
                                    Some(child_start),
                                    current_dir,
                                )? {
                                    edits.push(edit);
                                    i += 2;
                                    continue;
                                }
                            }
                            if let Some(edit) = rewrite_module_method_call(
                                next,
                                source,
                                next_start,
                                module_namespaces,
                            ) {
                                edits.push(edit);
                                self.visit_func_call_args(
                                    next,
                                    source,
                                    next_start,
                                    current_dir,
                                    module_namespaces,
                                    edits,
                                )?;
                                i += 2;
                                continue;
                            }
                        }
                        _ => {}
                    }
                }

                self.collect_edits(
                    child,
                    source,
                    child_start,
                    current_dir,
                    module_namespaces,
                    edits,
                )?;
                i += 1;
            }
            return Ok(());
        }

        let node_end = node_start + node.len();
        match node.kind() {
            SyntaxKind::ModuleInclude => {
                if let Some(edit) = self.rewrite_include(
                    node,
                    source,
                    node_start,
                    node_start,
                    node_end,
                    false,
                    current_dir,
                )? {
                    edits.push(edit);
                    return Ok(());
                }
            }
            SyntaxKind::ModuleImport => {
                if let Some(edit) = self.rewrite_import(
                    node,
                    source,
                    node_start,
                    node_start,
                    node_end,
                    false,
                    current_dir,
                    module_namespaces,
                )? {
                    edits.push(edit);
                    return Ok(());
                }
            }
            SyntaxKind::FuncCall => {
                if self.options.embed_assets {
                    if let Some(edit) =
                        self.rewrite_asset_call(node, source, node_start, false, None, current_dir)?
                    {
                        edits.push(edit);
                        return Ok(());
                    }
                }
                if let Some(edit) =
                    rewrite_module_method_call(node, source, node_start, module_namespaces)
                {
                    edits.push(edit);
                    self.visit_func_call_args(
                        node,
                        source,
                        node_start,
                        current_dir,
                        module_namespaces,
                        edits,
                    )?;
                    return Ok(());
                }
            }
            _ => {}
        }

        for (child, child_start) in children.into_iter().zip(offsets) {
            self.collect_edits(
                child,
                source,
                child_start,
                current_dir,
                module_namespaces,
                edits,
            )?;
        }
        Ok(())
    }

    fn visit_func_call_args(
        &mut self,
        func_call: &SyntaxNode,
        source: &str,
        func_start: usize,
        current_dir: &Path,
        module_namespaces: &mut HashSet<String>,
        edits: &mut Vec<Edit>,
    ) -> Result<(), VoilaError> {
        let mut cursor = func_start;
        for child in func_call.children() {
            if child.kind() == SyntaxKind::Args {
                self.collect_edits(child, source, cursor, current_dir, module_namespaces, edits)?;
            }
            cursor += child.len();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_include(
        &mut self,
        node: &SyntaxNode,
        source: &str,
        node_start: usize,
        span_start: usize,
        span_end: usize,
        is_markup_prefixed: bool,
        current_dir: &Path,
    ) -> Result<Option<Edit>, VoilaError> {
        let Some(source_path) = extract_module_source_path(node, source, node_start) else {
            return Ok(None);
        };
        if source_path.starts_with('@') {
            return Ok(None);
        }

        let resolved = self.resolve_typst_path(&source_path, current_dir)?;
        if !self.active_include_stack.insert(resolved.clone()) {
            return Err(VoilaError::with_detail(
                "Cyclic #include detected:",
                resolved.display().to_string(),
            ));
        }

        let inlined = self.process_file(&resolved);
        self.active_include_stack.remove(&resolved);
        let inlined = inlined?;

        let prefix = if is_markup_prefixed { "#" } else { "" };
        Ok(Some(Edit {
            start: span_start,
            end: span_end,
            replacement: format!("{prefix}[\n{inlined}\n]"),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_import(
        &mut self,
        node: &SyntaxNode,
        source: &str,
        node_start: usize,
        span_start: usize,
        span_end: usize,
        is_markup_prefixed: bool,
        current_dir: &Path,
        module_namespaces: &mut HashSet<String>,
    ) -> Result<Option<Edit>, VoilaError> {
        let Some(source_path) = extract_module_source_path(node, source, node_start) else {
            return Ok(None);
        };
        if source_path.starts_with('@') {
            return Ok(None);
        }

        let resolved = self.resolve_typst_path(&source_path, current_dir)?;
        let (var_name, exports) = self.hoist_module(&resolved)?;

        let parsed = parse_import_clause(node, source, node_start, &source_path);
        if let Some(alias) = &parsed.alias_name {
            module_namespaces.insert(alias.clone());
        } else if !parsed.is_wildcard && parsed.items.is_empty() {
            module_namespaces.insert(parsed.default_module_name.clone());
        }

        let hash = if is_markup_prefixed { "#" } else { "" };
        let replacement = render_import_binding(&parsed, &var_name, &exports, hash);
        Ok(Some(Edit {
            start: span_start,
            end: span_end,
            replacement,
        }))
    }

    fn hoist_module(&mut self, canonical_path: &Path) -> Result<(String, Vec<String>), VoilaError> {
        if let Some(existing) = self.modules_by_path.get(canonical_path) {
            return Ok((existing.var_name.clone(), existing.exports.clone()));
        }

        if !self
            .active_import_stack
            .insert(canonical_path.to_path_buf())
        {
            return Err(VoilaError::with_detail(
                "Cyclic #import detected:",
                canonical_path.display().to_string(),
            ));
        }

        let amalgamated_markup = self.process_file(canonical_path);
        self.active_import_stack.remove(canonical_path);
        let amalgamated_markup = amalgamated_markup?;

        let module_tree = typst_syntax::parse(&amalgamated_markup);
        let (code_body, exports) = convert_markup_module_to_code(&module_tree, &amalgamated_markup);
        let var_name = format!("__voila_mod_{}", self.module_order.len());

        let export_dict = if exports.is_empty() {
            "(:)".to_string()
        } else {
            let pairs: Vec<String> = exports.iter().map(|e| format!("{e}: {e}")).collect();
            format!("({})", pairs.join(", "))
        };

        let full_code = if code_body.is_empty() {
            format!("  {export_dict}")
        } else {
            format!("{code_body}\n  {export_dict}")
        };

        self.modules_by_path.insert(
            canonical_path.to_path_buf(),
            HoistedModule {
                var_name: var_name.clone(),
                exports: exports.clone(),
                code: full_code,
            },
        );
        self.module_order.push(canonical_path.to_path_buf());
        Ok((var_name, exports))
    }

    fn rewrite_asset_call(
        &mut self,
        node: &SyntaxNode,
        source: &str,
        node_start: usize,
        is_markup_prefixed: bool,
        hash_start: Option<usize>,
        current_dir: &Path,
    ) -> Result<Option<Edit>, VoilaError> {
        let mut callee: Option<&str> = None;
        let mut args_node: Option<(&SyntaxNode, usize)> = None;
        let mut cursor = node_start;

        for child in node.children() {
            if child.kind() == SyntaxKind::Ident && callee.is_none() {
                callee = source.get(cursor..cursor + child.len());
            } else if child.kind() == SyntaxKind::Args {
                args_node = Some((child, cursor));
            }
            cursor += child.len();
        }

        let (Some(callee), Some((args, args_start))) = (callee, args_node) else {
            return Ok(None);
        };

        let pos_args = extract_positional_args(args, args_start);
        let Some(&(first_arg, first_start)) = pos_args.first() else {
            return Ok(None);
        };
        let first_end = first_start + first_arg.len();

        match callee {
            "image" => {
                let Some(path) = unquoted_str(first_arg, source, first_start) else {
                    return Ok(None);
                };
                if path.starts_with('@') {
                    return Ok(None);
                }
                let resolved = self.resolve_typst_path(&path, current_dir)?;
                let is_svg = resolved
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
                let kind = if is_svg {
                    AssetKind::TextBytes
                } else {
                    AssetKind::BinaryBytes
                };
                let var = self.embed_asset(&resolved, kind)?;
                Ok(Some(Edit {
                    start: first_start,
                    end: first_end,
                    replacement: var,
                }))
            }
            "bibliography" => {
                if let Some(path) = unquoted_str(first_arg, source, first_start) {
                    if path.starts_with('@') {
                        return Ok(None);
                    }
                    let resolved = self.resolve_typst_path(&path, current_dir)?;
                    let var = self.embed_asset(&resolved, AssetKind::TextBytes)?;
                    return Ok(Some(Edit {
                        start: first_start,
                        end: first_end,
                        replacement: var,
                    }));
                }
                if first_arg.kind() == SyntaxKind::Array {
                    let mut vars = Vec::new();
                    let mut arr_cursor = first_start;
                    for item in first_arg.children() {
                        if item.kind() == SyntaxKind::Str {
                            let Some(path) = unquoted_str(item, source, arr_cursor) else {
                                return Ok(None);
                            };
                            if path.starts_with('@') {
                                return Ok(None);
                            }
                            let resolved = self.resolve_typst_path(&path, current_dir)?;
                            vars.push(self.embed_asset(&resolved, AssetKind::TextBytes)?);
                        }
                        arr_cursor += item.len();
                    }
                    if !vars.is_empty() {
                        return Ok(Some(Edit {
                            start: first_start,
                            end: first_end,
                            replacement: format!("({})", vars.join(", ")),
                        }));
                    }
                }
                Ok(None)
            }
            "json" | "yaml" | "csv" | "toml" | "xml" => {
                let Some(path) = unquoted_str(first_arg, source, first_start) else {
                    return Ok(None);
                };
                if path.starts_with('@') {
                    return Ok(None);
                }
                let resolved = self.resolve_typst_path(&path, current_dir)?;
                let var = self.embed_asset(&resolved, AssetKind::TextBytes)?;
                Ok(Some(Edit {
                    start: first_start,
                    end: first_end,
                    replacement: var,
                }))
            }
            "cbor" => {
                let Some(path) = unquoted_str(first_arg, source, first_start) else {
                    return Ok(None);
                };
                if path.starts_with('@') {
                    return Ok(None);
                }
                let resolved = self.resolve_typst_path(&path, current_dir)?;
                let var = self.embed_asset(&resolved, AssetKind::BinaryBytes)?;
                Ok(Some(Edit {
                    start: first_start,
                    end: first_end,
                    replacement: var,
                }))
            }
            "read" => {
                let Some(path) = unquoted_str(first_arg, source, first_start) else {
                    return Ok(None);
                };
                if path.starts_with('@') {
                    return Ok(None);
                }
                let resolved = self.resolve_typst_path(&path, current_dir)?;
                let is_binary =
                    has_named_arg(args, source, args_start, "encoding", SyntaxKind::None);
                let kind = if is_binary {
                    AssetKind::BinaryBytes
                } else {
                    AssetKind::Utf8String
                };
                let var = self.embed_asset(&resolved, kind)?;
                let full_start = if is_markup_prefixed {
                    hash_start.unwrap_or(node_start)
                } else {
                    node_start
                };
                let replacement = if is_markup_prefixed {
                    format!("#{var}")
                } else {
                    var
                };
                Ok(Some(Edit {
                    start: full_start,
                    end: node_start + node.len(),
                    replacement,
                }))
            }
            _ => Ok(None),
        }
    }

    fn embed_asset(
        &mut self,
        canonical_path: &Path,
        kind: AssetKind,
    ) -> Result<String, VoilaError> {
        let key = (canonical_path.to_path_buf(), kind);
        if let Some(existing) = self.assets_by_key.get(&key) {
            return Ok(existing.var_name.clone());
        }

        let data = fs::read(canonical_path).map_err(|e| {
            VoilaError::with_detail(
                format!("Failed to read asset {}:", canonical_path.display()),
                e.to_string(),
            )
        })?;

        let var_name = format!("__voila_asset_{}", self.asset_order.len());
        let expression = match kind {
            AssetKind::Utf8String => {
                let text = String::from_utf8(data).map_err(|_| {
                    VoilaError::with_detail(
                        "Asset is not valid UTF-8:",
                        canonical_path.display().to_string(),
                    )
                })?;
                escape_typst_string(&text)
            }
            AssetKind::TextBytes => match String::from_utf8(data) {
                Ok(text) => format!("bytes({})", escape_typst_string(&text)),
                Err(err) => {
                    let raw = err.into_bytes();
                    self.needs_z85_helper = true;
                    format!("__voila_z85(\"{}\", {})", encode_z85(&raw), raw.len())
                }
            },
            AssetKind::BinaryBytes => {
                self.needs_z85_helper = true;
                format!("__voila_z85(\"{}\", {})", encode_z85(&data), data.len())
            }
        };

        self.assets_by_key.insert(
            key.clone(),
            EmbeddedAsset {
                var_name: var_name.clone(),
                expression,
            },
        );
        self.asset_order.push(key);
        Ok(var_name)
    }

    fn resolve_typst_path(
        &self,
        raw_path: &str,
        current_dir: &Path,
    ) -> Result<PathBuf, VoilaError> {
        let candidate = if let Some(stripped) = raw_path.strip_prefix('/') {
            self.root_dir.join(stripped)
        } else {
            current_dir.join(raw_path)
        };

        let resolved = fs::canonicalize(&candidate).map_err(|_| {
            VoilaError::with_detail(
                "Referenced file not found:",
                format!("{raw_path} (resolved to {})", candidate.display()),
            )
        })?;
        if !resolved.is_file() {
            return Err(VoilaError::with_detail(
                "Referenced file not found:",
                format!("{raw_path} (resolved to {})", resolved.display()),
            ));
        }
        Ok(resolved)
    }
}

struct ParsedImport {
    alias_name: Option<String>,
    is_wildcard: bool,
    items: Vec<(String, Option<String>)>,
    default_module_name: String,
}

fn parse_import_clause(
    node: &SyntaxNode,
    source: &str,
    node_start: usize,
    source_path: &str,
) -> ParsedImport {
    let stem = Path::new(source_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module")
        .to_string();

    let mut result = ParsedImport {
        alias_name: None,
        is_wildcard: false,
        items: Vec::new(),
        default_module_name: stem,
    };

    let mut saw_as = false;
    let mut cursor = node_start;
    for child in node.children() {
        let text = source.get(cursor..cursor + child.len()).unwrap_or("");
        match child.kind() {
            SyntaxKind::As => saw_as = true,
            SyntaxKind::Ident if saw_as => {
                result.alias_name = Some(text.to_string());
                saw_as = false;
            }
            SyntaxKind::Star => result.is_wildcard = true,
            SyntaxKind::ImportItems => {
                result.items = extract_import_items(child, source, cursor);
            }
            _ => {}
        }
        cursor += child.len();
    }
    result
}

fn extract_import_items(
    items_node: &SyntaxNode,
    source: &str,
    start: usize,
) -> Vec<(String, Option<String>)> {
    let mut items = Vec::new();
    let mut cursor = start;
    for child in items_node.children() {
        match child.kind() {
            SyntaxKind::ImportItemPath => {
                if let Some(ident) = last_ident(child, source, cursor) {
                    items.push((ident, None));
                }
            }
            SyntaxKind::RenamedImportItem => {
                let mut original = None;
                let mut renamed = None;
                let mut saw_as = false;
                let mut sub_cursor = cursor;
                for sub in child.children() {
                    match sub.kind() {
                        SyntaxKind::ImportItemPath => {
                            original = last_ident(sub, source, sub_cursor);
                        }
                        SyntaxKind::As => saw_as = true,
                        SyntaxKind::Ident if saw_as => {
                            renamed = source
                                .get(sub_cursor..sub_cursor + sub.len())
                                .map(str::to_string);
                        }
                        _ => {}
                    }
                    sub_cursor += sub.len();
                }
                if let Some(orig) = original {
                    items.push((orig, renamed));
                }
            }
            SyntaxKind::Ident => {
                if let Some(name) = source.get(cursor..cursor + child.len()) {
                    items.push((name.to_string(), None));
                }
            }
            _ => {}
        }
        cursor += child.len();
    }
    items
}

fn last_ident(node: &SyntaxNode, source: &str, start: usize) -> Option<String> {
    let mut last = None;
    let mut cursor = start;
    for child in node.children() {
        if child.kind() == SyntaxKind::Ident {
            last = source.get(cursor..cursor + child.len()).map(str::to_string);
        }
        cursor += child.len();
    }
    last.or_else(|| {
        (node.kind() == SyntaxKind::Ident)
            .then(|| source.get(start..start + node.len()).map(str::to_string))
            .flatten()
    })
}

fn render_import_binding(
    parsed: &ParsedImport,
    var_name: &str,
    exports: &[String],
    hash_prefix: &str,
) -> String {
    if parsed.is_wildcard {
        if exports.is_empty() {
            return String::new();
        }
        let pairs: Vec<String> = exports.iter().map(|e| format!("{e}: {e}")).collect();
        return format!("{hash_prefix}let ({}) = {var_name}", pairs.join(", "));
    }

    if !parsed.items.is_empty() {
        let entries: Vec<String> = parsed
            .items
            .iter()
            .map(|(orig, renamed)| {
                let local = renamed.as_deref().unwrap_or(orig);
                format!("{orig}: {local}")
            })
            .collect();
        let destructure = format!("{hash_prefix}let ({}) = {var_name}", entries.join(", "));
        if let Some(alias) = &parsed.alias_name {
            return format!("{hash_prefix}let {alias} = {var_name}; {destructure}");
        }
        return destructure;
    }

    let binding = parsed
        .alias_name
        .as_deref()
        .unwrap_or(&parsed.default_module_name);
    format!("{hash_prefix}let {binding} = {var_name}")
}

fn convert_markup_module_to_code(tree: &SyntaxNode, source: &str) -> (String, Vec<String>) {
    let mut statements = Vec::new();
    let mut exports = Vec::new();
    let mut seen = HashSet::new();

    let mut add_export = |name: String| {
        if !name.is_empty() && seen.insert(name.clone()) {
            exports.push(name);
        }
    };

    let children: Vec<&SyntaxNode> = tree.children().collect();
    let mut offsets = Vec::with_capacity(children.len());
    let mut cursor = 0;
    for ch in &children {
        offsets.push(cursor);
        cursor += ch.len();
    }

    let mut i = 0;
    while i < children.len() {
        if children[i].kind() == SyntaxKind::Hash && i + 1 < children.len() {
            let expr = children[i + 1];
            let expr_start = offsets[i + 1];
            let stmt = source
                .get(expr_start..expr_start + expr.len())
                .unwrap_or("")
                .trim();
            if !stmt.is_empty() {
                statements.push(format!("  {stmt}"));
            }

            match expr.kind() {
                SyntaxKind::LetBinding => {
                    for name in extract_let_binding_names(expr, source, expr_start) {
                        add_export(name);
                    }
                }
                SyntaxKind::ModuleImport => {
                    for name in extract_import_exported_names(expr, source, expr_start) {
                        add_export(name);
                    }
                }
                _ => {}
            }
            i += 2;
            continue;
        }
        i += 1;
    }

    (statements.join("\n"), exports)
}

fn extract_let_binding_names(let_node: &SyntaxNode, source: &str, start: usize) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = start;
    for child in let_node.children() {
        if child.kind() == SyntaxKind::Eq {
            break;
        }
        match child.kind() {
            SyntaxKind::Ident => {
                if let Some(name) = source.get(cursor..cursor + child.len()) {
                    names.push(name.to_string());
                }
            }
            SyntaxKind::Closure => {
                let mut sub_cursor = cursor;
                for sub in child.children() {
                    if sub.kind() == SyntaxKind::Ident {
                        if let Some(name) = source.get(sub_cursor..sub_cursor + sub.len()) {
                            names.push(name.to_string());
                        }
                        break;
                    }
                    sub_cursor += sub.len();
                }
            }
            SyntaxKind::Destructuring => {
                collect_destructuring_names(child, source, cursor, &mut names);
            }
            _ => {}
        }
        cursor += child.len();
    }
    names
}

fn collect_destructuring_names(
    node: &SyntaxNode,
    source: &str,
    start: usize,
    names: &mut Vec<String>,
) {
    let mut cursor = start;
    for child in node.children() {
        match child.kind() {
            SyntaxKind::Ident => {
                if let Some(name) = source.get(cursor..cursor + child.len()) {
                    names.push(name.to_string());
                }
            }
            SyntaxKind::Named => {
                let mut last_ident_name = None;
                let mut sub_cursor = cursor;
                for sub in child.children() {
                    if sub.kind() == SyntaxKind::Ident {
                        last_ident_name = source
                            .get(sub_cursor..sub_cursor + sub.len())
                            .map(str::to_string);
                    }
                    sub_cursor += sub.len();
                }
                if let Some(bound) = last_ident_name {
                    names.push(bound);
                }
            }
            SyntaxKind::Destructuring => {
                collect_destructuring_names(child, source, cursor, names);
            }
            _ => {}
        }
        cursor += child.len();
    }
}

fn extract_import_exported_names(
    import_node: &SyntaxNode,
    source: &str,
    start: usize,
) -> Vec<String> {
    let mut names = Vec::new();
    let mut saw_as = false;
    let mut has_items = false;
    let mut cursor = start;
    for child in import_node.children() {
        match child.kind() {
            SyntaxKind::As => saw_as = true,
            SyntaxKind::Ident if saw_as => {
                if let Some(name) = source.get(cursor..cursor + child.len()) {
                    names.push(name.to_string());
                }
                saw_as = false;
            }
            SyntaxKind::ImportItems => {
                has_items = true;
                for (orig, renamed) in extract_import_items(child, source, cursor) {
                    names.push(renamed.unwrap_or(orig));
                }
            }
            _ => {}
        }
        cursor += child.len();
    }
    if !has_items && names.is_empty() {
        if let Some(path) = extract_module_source_path(import_node, source, start) {
            if !path.starts_with('@') {
                if let Some(stem) = Path::new(&path).file_stem().and_then(|s| s.to_str()) {
                    if !stem.is_empty() {
                        names.push(stem.to_string());
                    }
                }
            }
        }
    }
    names
}

fn rewrite_module_method_call(
    node: &SyntaxNode,
    source: &str,
    node_start: usize,
    module_namespaces: &HashSet<String>,
) -> Option<Edit> {
    if module_namespaces.is_empty() {
        return None;
    }
    let mut cursor = node_start;
    for child in node.children() {
        if child.kind() == SyntaxKind::FieldAccess {
            let mut sub_cursor = cursor;
            for sub in child.children() {
                if sub.kind() == SyntaxKind::Ident {
                    let target = source.get(sub_cursor..sub_cursor + sub.len())?;
                    if module_namespaces.contains(target) {
                        let slice = source.get(cursor..cursor + child.len())?;
                        return Some(Edit {
                            start: cursor,
                            end: cursor + child.len(),
                            replacement: format!("({slice})"),
                        });
                    }
                    break;
                }
                sub_cursor += sub.len();
            }
            break;
        }
        cursor += child.len();
    }
    None
}

fn extract_positional_args(args_node: &SyntaxNode, start: usize) -> Vec<(&SyntaxNode, usize)> {
    let mut out = Vec::new();
    let mut cursor = start;
    for child in args_node.children() {
        if !matches!(
            child.kind(),
            SyntaxKind::LeftParen
                | SyntaxKind::RightParen
                | SyntaxKind::Comma
                | SyntaxKind::Space
                | SyntaxKind::LineComment
                | SyntaxKind::BlockComment
                | SyntaxKind::Named
                | SyntaxKind::Spread
        ) {
            out.push((child, cursor));
        }
        cursor += child.len();
    }
    out
}

fn has_named_arg(
    args_node: &SyntaxNode,
    source: &str,
    start: usize,
    name: &str,
    value_kind: SyntaxKind,
) -> bool {
    let mut cursor = start;
    for child in args_node.children() {
        if child.kind() == SyntaxKind::Named {
            let mut found_name = false;
            let mut found_val = false;
            let mut sub_cursor = cursor;
            for sub in child.children() {
                if sub.kind() == SyntaxKind::Ident
                    && !found_name
                    && source.get(sub_cursor..sub_cursor + sub.len()) == Some(name)
                {
                    found_name = true;
                } else if sub.kind() == value_kind {
                    found_val = true;
                }
                sub_cursor += sub.len();
            }
            if found_name && found_val {
                return true;
            }
        }
        cursor += child.len();
    }
    false
}

fn extract_module_source_path(node: &SyntaxNode, source: &str, start: usize) -> Option<String> {
    let mut cursor = start;
    for child in node.children() {
        if child.kind() == SyntaxKind::Str {
            return unquoted_str(child, source, cursor);
        }
        cursor += child.len();
    }
    None
}

fn unquoted_str(node: &SyntaxNode, source: &str, start: usize) -> Option<String> {
    if node.kind() != SyntaxKind::Str {
        return None;
    }
    let raw = source.get(start..start + node.len())?;
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('u') if chars.peek() == Some(&'{') => {
                    chars.next();
                    let mut hex = String::new();
                    for hc in chars.by_ref() {
                        if hc == '}' {
                            break;
                        }
                        hex.push(hc);
                    }
                    if let Ok(val) = u32::from_str_radix(&hex, 16) {
                        if let Some(c) = char::from_u32(val) {
                            out.push(c);
                        }
                    }
                }
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn apply_edits(edits: &[Edit], utf8: &[u8]) -> String {
    if edits.is_empty() {
        return String::from_utf8_lossy(utf8).to_string();
    }
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| e.start);

    let mut out = Vec::with_capacity(utf8.len());
    let mut cursor = 0;
    for edit in sorted {
        if edit.start < cursor || edit.end > utf8.len() {
            continue;
        }
        if edit.start > cursor {
            out.extend_from_slice(&utf8[cursor..edit.start]);
        }
        out.extend_from_slice(edit.replacement.as_bytes());
        cursor = edit.end;
    }
    if cursor < utf8.len() {
        out.extend_from_slice(&utf8[cursor..]);
    }
    String::from_utf8_lossy(&out).to_string()
}

fn escape_typst_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
