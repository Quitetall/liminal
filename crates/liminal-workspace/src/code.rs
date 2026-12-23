//! What a file in a language Liminal compiles defines, and where it uses
//! each name: found by the IR's checker, which resolves the names of the
//! IR a grammar's templates make, at their places in the file. A grammar
//! needs no marks for definitions, references or scopes.

use std::ops::Range;

use liminal_dialect::Dialect;
use liminal_grammar::GrammarDialect;
use liminal_ir::SymbolKind;
use liminal_ir::checked::{Linkage, Signature};

/// The most names a file's code keeps; a file with more keeps the first.
pub const MAX_CODE_SYMBOLS: usize = 1 << 16;

/// The definitions and uses of names in a file of code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Code {
    /// Every name the file defines, in the order the checker found them.
    pub symbols: Vec<CodeSymbol>,
    /// Every use of one of them, in the order the checker found them.
    pub uses: Vec<CodeUse>,
}

/// A name a file of code defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSymbol {
    /// The name.
    pub name: String,
    /// What it stands for.
    pub kind: CodeKind,
    /// Where the name is written in its definition.
    pub range: Range<usize>,
    /// What it is, as a reader would write it: a signature such as
    /// `fn gcd(a: i64, b: i64) -> i64`, or a type.
    pub detail: String,
    /// What it takes and gives, if it is a function.
    pub sig: Option<Signature>,
}

/// What a name of code stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    /// A function of the file's own.
    Function,
    /// A function the file defines for other parts of a program to call.
    Exported,
    /// The function a program starts at.
    Entry,
    /// A function from elsewhere the file calls.
    Import,
    /// A function code in another language defines, as an interface file
    /// says.
    Interface,
    /// Data.
    Global,
    /// A struct type.
    Struct,
    /// A parameter.
    Param,
    /// A local variable.
    Local,
}

impl CodeKind {
    /// Whether the name is shared with other parts of a program: a
    /// function exported, imported or described by an interface.
    #[must_use]
    pub fn is_shared(self) -> bool {
        matches!(self, Self::Exported | Self::Import | Self::Interface)
    }

    /// Whether the name is one an outline shows: not a parameter or local.
    #[must_use]
    pub fn is_item(self) -> bool {
        !matches!(self, Self::Param | Self::Local)
    }
}

/// A use of a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeUse {
    /// Where the name is written.
    pub range: Range<usize>,
    /// Its definition: an index into [`Code::symbols`].
    pub symbol: usize,
}

impl Code {
    /// The code of `text`, a file read with `dialect`, if `dialect` is a
    /// language a grammar defines: its names, but not those of the code
    /// the language brings with it.
    #[must_use]
    pub fn of(dialect: &'static dyn Dialect, text: &str) -> Option<Self> {
        let grammar = GrammarDialect::of(dialect)?;
        let reading = grammar.grammar().read(text);
        let checked = &reading.checked;
        let fits = |range: &Range<usize>| {
            range.start <= range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end)
        };
        let mut kept = vec![None; checked.symbols.len()];
        let mut code = Self::default();
        for (index, symbol) in checked.symbols.iter().enumerate() {
            if symbol.builtin || !fits(&symbol.span) || code.symbols.len() == MAX_CODE_SYMBOLS {
                continue;
            }
            let kind = match symbol.kind {
                SymbolKind::Function => match checked.module.function(&symbol.name) {
                    Some(f) if f.linkage == Linkage::Export => CodeKind::Exported,
                    Some(f) if f.linkage == Linkage::Entry => CodeKind::Entry,
                    _ => CodeKind::Function,
                },
                SymbolKind::Import => CodeKind::Import,
                SymbolKind::Provide => CodeKind::Interface,
                SymbolKind::Global => CodeKind::Global,
                SymbolKind::Struct => CodeKind::Struct,
                SymbolKind::Param => CodeKind::Param,
                SymbolKind::Local => CodeKind::Local,
            };
            let sig = match symbol.kind {
                SymbolKind::Function | SymbolKind::Import => {
                    checked.module.function(&symbol.name).map(|f| f.sig.clone())
                }
                SymbolKind::Provide => checked
                    .provides
                    .iter()
                    .find(|p| p.name == symbol.name)
                    .map(|p| p.sig.clone()),
                _ => None,
            };
            kept[index] = Some(code.symbols.len());
            code.symbols.push(CodeSymbol {
                name: symbol.name.clone(),
                kind,
                range: symbol.span.clone(),
                detail: symbol.detail.clone(),
                sig,
            });
        }
        for reference in &checked.references {
            let range = reference.span.0..reference.span.1;
            if let Some(Some(symbol)) = kept.get(reference.symbol)
                && fits(&range)
                && code.uses.len() < MAX_CODE_SYMBOLS
            {
                code.uses.push(CodeUse {
                    range,
                    symbol: *symbol,
                });
            }
        }
        Some(code)
    }

    /// The symbol whose definition or use is written at byte `at`, and
    /// the range of the name there.
    #[must_use]
    pub fn symbol_at(&self, at: usize) -> Option<(usize, Range<usize>)> {
        let within = |range: &Range<usize>| range.start <= at && at <= range.end;
        self.uses
            .iter()
            .find(|u| within(&u.range))
            .map(|u| (u.symbol, u.range.clone()))
            .or_else(|| {
                self.symbols
                    .iter()
                    .position(|s| within(&s.range))
                    .map(|i| (i, self.symbols[i].range.clone()))
            })
    }

    /// The ranges of every use of symbol `symbol`.
    pub fn uses_of(&self, symbol: usize) -> impl Iterator<Item = &Range<usize>> {
        self.uses
            .iter()
            .filter(move |u| u.symbol == symbol)
            .map(|u| &u.range)
    }
}
