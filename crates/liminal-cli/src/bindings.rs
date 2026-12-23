//! Declarations of the functions code Liminal compiles defines, for the
//! languages Liminal does not read: a C header, a Rust `extern` block, or
//! Lean `@[extern]` declarations. `lim bindings` writes them from files in
//! the languages grammars define, Tessel's among them, and from interface
//! files.

use std::fmt::Write as _;

use anyhow::{Result, bail};
use camino::Utf8Path;
use liminal_dialect::Problem;
use liminal_dialect::line_index::LineIndex;
use liminal_grammar::GrammarDialect;
use liminal_ir::Type;
use liminal_ir::checked::Linkage;

/// The language declarations are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bindings {
    /// A C header.
    C,
    /// A Rust `unsafe extern "C"` block.
    Rust,
    /// Lean `@[extern]` declarations.
    Lean,
}

/// A function a file defines or describes.
struct Declared {
    name: String,
    params: Vec<(String, Type)>,
    ret: Option<Type>,
    noreturn: bool,
}

/// A file, and the functions it defines or describes.
type FileFunctions = (String, Vec<Declared>);

/// The functions each file defines (`export`) or describes (an interface
/// file's), as `(file, functions)`, and the problems that keep any from
/// being declared.
fn declared(files: &[&Utf8Path]) -> Result<(Vec<FileFunctions>, Vec<Problem>)> {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        let (registry, _) = crate::dialects_near(file);
        let Some(dialect) = registry.for_file_name(file.as_str()) else {
            bail!(
                "no dialect claims {file}: lim bindings reads files in the languages grammars define, and interface files (.iface)"
            );
        };
        // Tessel's dialect reads with a grammar of its own.
        let tessel = liminal_tessel::dialect();
        let grammar = GrammarDialect::of(dialect)
            .or_else(|| (dialect.id() == liminal_dialect::Dialect::id(tessel)).then_some(tessel));
        let Some(grammar) = grammar else {
            bail!(
                "{file} is read as {}, which Liminal does not compile: lim bindings reads files in the languages grammars define, and interface files (.iface)",
                dialect.id()
            );
        };
        let text = crate::source::read(file)?;
        let reading = grammar.grammar().read(&text);
        if !reading.diagnostics.is_empty() {
            let lines = LineIndex::new(&text);
            problems.extend(
                reading
                    .diagnostics
                    .iter()
                    .map(|d| Problem::of_diagnostic(*file, &lines, d)),
            );
            continue;
        }
        let checked = &reading.checked;
        let mut functions: Vec<Declared> = checked
            .module
            .functions
            .iter()
            .filter(|f| f.linkage == Linkage::Export)
            .map(|f| Declared {
                name: f.name.clone(),
                params: f
                    .sig
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| {
                        let name = f
                            .body
                            .as_ref()
                            .and_then(|b| b.locals.get(i))
                            .map_or_else(|| format!("p{i}"), |l| l.name.clone());
                        (name, *ty)
                    })
                    .collect(),
                ret: f.sig.ret,
                noreturn: f.noreturn,
            })
            .collect();
        functions.extend(checked.provides.iter().map(|p| {
            Declared {
                name: p.name.clone(),
                params: p
                    .sig
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| {
                        let name = p
                            .param_names
                            .get(i)
                            .cloned()
                            .unwrap_or_else(|| format!("p{i}"));
                        (name, *ty)
                    })
                    .collect(),
                ret: p.sig.ret,
                noreturn: p.noreturn,
            }
        }));
        found.push((commented(file.as_str()), functions));
    }
    Ok((found, problems))
}

/// The declarations, in `to`, of the functions `files` define or
/// describe; or the problems of the files that do not read.
///
/// # Errors
///
/// A file that cannot be read, or that is not in a language Liminal
/// compiles.
pub fn bindings(files: &[&Utf8Path], to: Bindings) -> Result<Result<String, Vec<Problem>>> {
    let (found, problems) = declared(files)?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let names: Vec<&str> = found.iter().map(|(file, _)| file.as_str()).collect();
    let from = match names.as_slice() {
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    };
    Ok(Ok(match to {
        Bindings::C => c(&from, &found),
        Bindings::Rust => rust(&from, &found),
        Bindings::Lean => lean(&from, &found),
    }))
}

/// `text` fit to write in a comment of any of the three languages: a
/// control character, such as a newline, which would end a line comment,
/// is `?`, and `*/` and `/*`, which would end or start a block comment,
/// are broken up.
fn commented(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect::<String>()
        .replace("*/", "* /")
        .replace("/*", "/ *")
}

/// `name` if it is a plain identifier: a letter or `_`, then letters,
/// digits and `_`.
fn plain(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn c_type(ty: Type) -> &'static str {
    match ty {
        Type::I8 => "int8_t",
        Type::I16 => "int16_t",
        Type::I32 => "int32_t",
        Type::I64 => "int64_t",
        Type::U8 => "uint8_t",
        Type::U16 => "uint16_t",
        Type::U32 => "uint32_t",
        Type::U64 => "uint64_t",
        Type::F32 => "float",
        Type::F64 => "double",
        Type::Bool => "bool",
        Type::Ptr => "void *",
    }
}

/// C's keywords, which no parameter may be named.
const C_KEYWORDS: &[&str] = &[
    "auto", "bool", "break", "case", "char", "const", "continue", "default", "do", "double",
    "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long", "register",
    "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef",
    "union", "unsigned", "void", "volatile", "while",
];

fn c(from: &str, found: &[FileFunctions]) -> String {
    let mut out = format!(
        "/* The functions {from} define,\n \
         * declared for C by `lim bindings`: write it again rather than edit it. */\n\n\
         #pragma once\n\n#include <stdbool.h>\n#include <stdint.h>\n"
    );
    for (file, functions) in found {
        let _ = write!(out, "\n/* {file} */\n");
        for f in functions {
            if !plain(&f.name) || C_KEYWORDS.contains(&f.name.as_str()) {
                let _ = writeln!(
                    out,
                    "/* `{}` has a name C cannot give a function */",
                    commented(&f.name)
                );
                continue;
            }
            let params: Vec<String> = f
                .params
                .iter()
                .map(|(name, ty)| {
                    let ty = c_type(*ty);
                    let sep = if ty.ends_with('*') { "" } else { " " };
                    if plain(name) && !C_KEYWORDS.contains(&name.as_str()) {
                        format!("{ty}{sep}{name}")
                    } else {
                        ty.to_owned()
                    }
                })
                .collect();
            let params = if params.is_empty() {
                "void".to_owned()
            } else {
                params.join(", ")
            };
            let ret = f.ret.map_or("void", c_type);
            let sep = if ret.ends_with('*') { "" } else { " " };
            let noreturn = if f.noreturn { "_Noreturn " } else { "" };
            let _ = writeln!(out, "{noreturn}{ret}{sep}{}({params});", f.name);
        }
    }
    out
}

fn rust_type(ty: Type) -> &'static str {
    match ty {
        Type::I8 => "i8",
        Type::I16 => "i16",
        Type::I32 => "i32",
        Type::I64 => "i64",
        Type::U8 => "u8",
        Type::U16 => "u16",
        Type::U32 => "u32",
        Type::U64 => "u64",
        Type::F32 => "f32",
        Type::F64 => "f64",
        Type::Bool => "bool",
        Type::Ptr => "*mut core::ffi::c_void",
    }
}

/// Rust's keywords, which a name may use only written `r#name`.
const RUST_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

/// `name` as Rust writes it, if Rust can name it.
fn rust_name(name: &str) -> Option<String> {
    if !plain(name) || matches!(name, "_" | "crate" | "self" | "super" | "Self") {
        None
    } else if RUST_KEYWORDS.contains(&name) {
        Some(format!("r#{name}"))
    } else {
        Some(name.to_owned())
    }
}

fn rust(from: &str, found: &[FileFunctions]) -> String {
    let mut out = format!(
        "// The functions {from} define,\n\
         // declared for Rust by `lim bindings`: write it again rather than edit it.\n\n\
         unsafe extern \"C\" {{\n"
    );
    let mut first = true;
    for (file, functions) in found {
        if !first {
            out.push('\n');
        }
        first = false;
        let _ = writeln!(out, "    // {file}");
        for f in functions {
            let Some(name) = rust_name(&f.name) else {
                let _ = writeln!(
                    out,
                    "    // `{}` has a name Rust cannot give a function",
                    commented(&f.name)
                );
                continue;
            };
            let params: Vec<String> = f
                .params
                .iter()
                .enumerate()
                .map(|(i, (param, ty))| {
                    let param = rust_name(param).unwrap_or_else(|| format!("p{i}"));
                    format!("{param}: {}", rust_type(*ty))
                })
                .collect();
            let ret = match (f.noreturn, f.ret) {
                (true, _) => " -> !".to_owned(),
                (false, Some(ty)) => format!(" -> {}", rust_type(ty)),
                (false, None) => String::new(),
            };
            let _ = writeln!(out, "    pub fn {name}({}){ret};", params.join(", "));
        }
    }
    out.push_str("}\n");
    out
}

fn lean_type(ty: Type) -> &'static str {
    match ty {
        Type::I8 => "Int8",
        Type::I16 => "Int16",
        Type::I32 => "Int32",
        Type::I64 => "Int64",
        Type::U8 => "UInt8",
        Type::U16 => "UInt16",
        Type::U32 => "UInt32",
        Type::U64 => "UInt64",
        Type::F32 => "Float32",
        Type::F64 => "Float",
        Type::Bool => "Bool",
        // An address, as a number as wide as one.
        Type::Ptr => "USize",
    }
}

/// Lean's keywords, which a name may use only written `«name»`.
const LEAN_KEYWORDS: &[&str] = &[
    "abbrev",
    "at",
    "axiom",
    "by",
    "class",
    "def",
    "deriving",
    "do",
    "else",
    "end",
    "example",
    "export",
    "for",
    "from",
    "fun",
    "have",
    "if",
    "import",
    "in",
    "inductive",
    "instance",
    "let",
    "match",
    "mutual",
    "namespace",
    "noncomputable",
    "opaque",
    "open",
    "partial",
    "private",
    "protected",
    "return",
    "section",
    "show",
    "structure",
    "then",
    "theorem",
    "universe",
    "unsafe",
    "variable",
    "where",
    "with",
];

fn lean(from: &str, found: &[FileFunctions]) -> String {
    let mut out = format!(
        "-- The functions {from} define,\n\
         -- declared for Lean by `lim bindings`: write it again rather than edit it.\n"
    );
    for (file, functions) in found {
        let _ = write!(out, "\n-- {file}\n");
        for f in functions {
            if !plain(&f.name) {
                let _ = writeln!(
                    out,
                    "-- `{}` has a name Lean cannot give a function",
                    commented(&f.name)
                );
                continue;
            }
            let name = if LEAN_KEYWORDS.contains(&f.name.as_str()) {
                format!("«{}»", f.name)
            } else {
                f.name.clone()
            };
            let why = match (f.ret, f.params.is_empty()) {
                // Lean returns a `Unit` as an object, where C returns
                // nothing; and a constant is not called.
                (None, _) => Some("gives no value"),
                (_, true) => Some("takes no values"),
                _ => None,
            };
            if let Some(why) = why {
                let _ = writeln!(
                    out,
                    "-- `{}` {why}, which an `@[extern]` declaration cannot say: call it from C",
                    f.name
                );
                continue;
            }
            let mut ty: Vec<&str> = f.params.iter().map(|(_, t)| lean_type(*t)).collect();
            ty.extend(f.ret.map(lean_type));
            let _ = writeln!(
                out,
                "@[extern \"{}\"] opaque {name} : {}",
                f.name,
                ty.join(" → ")
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn odd() -> Vec<FileFunctions> {
        vec![(
            commented("a*/\nb/*.iface"),
            vec![Declared {
                name: "x */ y\nz".to_owned(),
                params: vec![("p".to_owned(), Type::I64)],
                ret: Some(Type::I64),
                noreturn: false,
            }],
        )]
    }

    #[test]
    fn a_comment_cannot_end_early_or_break_its_line() {
        assert_eq!(commented("a*/\nb/*\rc"), "a* /?b/ *?c");
        let from = commented("a*/\nb");
        for written in [c(&from, &odd()), rust(&from, &odd()), lean(&from, &odd())] {
            // Each line is a whole comment, or code with no odd name in it.
            for line in written.lines() {
                assert!(!line.contains("x */"), "{written}");
                assert!(
                    !line.starts_with('z') && !line.starts_with("b/*"),
                    "{written}"
                );
            }
            assert_eq!(
                written.matches("*/").count(),
                written.matches("/*").count(),
                "{written}"
            );
        }
    }

    #[test]
    fn a_name_a_language_cannot_give_is_said_in_a_comment() {
        let written = c("f", &odd());
        assert!(
            written.contains("/* `x * / y?z` has a name C cannot give a function */"),
            "{written}"
        );
        let written = rust("f", &odd());
        assert!(
            written.contains("    // `x * / y?z` has a name Rust cannot give a function"),
            "{written}"
        );
        let written = lean("f", &odd());
        assert!(
            written.contains("-- `x * / y?z` has a name Lean cannot give a function"),
            "{written}"
        );
    }
}
