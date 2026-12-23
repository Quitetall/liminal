//! The checker: from the text form to the checked IR.
//!
//! It reads every item of a module, resolves names, works out and checks
//! the type of every expression, and records each definition and use of a
//! name for editors. What it cannot accept becomes a [`Problem`]; the
//! module it gives is then only fit for reading, not for compiling.

use std::collections::HashMap;
use std::ops::Range;

use crate::checked::{
    BinOp, Block, Body, Expr, ExprKind, FuncId, Function, Global, GlobalId, Linkage, Local,
    LocalId, Module, Signature, Slot, Stmt, Ty, UnOp,
};
use crate::problem::{Kind, Problem};
use crate::sexpr::{Sexpr, SexprKind};
use crate::types::{Layout, Type};

/// Words C reserves, which no symbol may be, as C code must be able to
/// name it.
pub const C_RESERVED: [&str; 44] = [
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "bool",
    "true",
    "false",
    "alignas",
    "alignof",
    "nullptr",
    "typeof",
    "constexpr",
    "static_assert",
    "thread_local",
];

/// Atoms that are not names.
const RESERVED_ATOMS: [&str; 4] = ["true", "false", "null", "void"];

/// Items read together into one module.
#[derive(Debug, Clone, Copy)]
pub struct Unit<'a> {
    /// The items.
    pub items: &'a [Sexpr],
    /// Whether they are code a language brings with it (its runtime)
    /// rather than the file being checked: their problems are marked
    /// [`Problem::builtin`], and a file's own definitions may not reuse
    /// their names.
    pub builtin: bool,
    /// For built-in items, the names the file being checked sees; `None`
    /// for all of them. The rest are the runtime's own: the file may use
    /// those names for things of its own. Other code reaches a private
    /// name only when it writes it as an atom, the way a grammar's
    /// templates do; a name written `|so|`, as the names a grammar's users
    /// wrote are, never does.
    pub exposes: Option<&'a [&'a str]>,
}

/// How to check.
pub struct Options<'a> {
    /// The module's name.
    pub name: String,
    /// The line number of a byte offset of the file being checked, for
    /// parameters that take their caller's line.
    pub line_of: &'a (dyn Fn(usize) -> u64 + Sync),
}

impl std::fmt::Debug for Options<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// What a name stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    /// A function this module defines.
    Function,
    /// A function from elsewhere this module calls.
    Import,
    /// A function code in another language defines (in an interface).
    Provide,
    /// Data with a symbol.
    Global,
    /// A struct type.
    Struct,
    /// A parameter.
    Param,
    /// A local variable.
    Local,
}

/// A definition of a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// The name.
    pub name: String,
    /// What it stands for.
    pub kind: SymbolKind,
    /// Where the name is written in its definition.
    pub span: Range<usize>,
    /// What it is, as a reader would write it: a signature such as
    /// `fn gcd(a: i64, b: i64) -> i64`, or a type.
    pub detail: String,
    /// Whether it comes from code a language brings with it.
    pub builtin: bool,
}

/// A use of a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reference {
    /// Where the name is written.
    pub span: (usize, usize),
    /// The index of its definition in [`Checked::symbols`].
    pub symbol: usize,
}

/// A function that code in another language defines, as an interface
/// says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provided {
    /// Its symbol.
    pub name: String,
    /// What it takes and gives.
    pub sig: Signature,
    /// The names of its parameters, as the interface gives them.
    pub param_names: Vec<String>,
    /// Whether it never returns.
    pub noreturn: bool,
    /// Where the interface says so.
    pub span: Range<usize>,
}

/// What checking a module gives.
#[derive(Debug, Clone)]
pub struct Checked {
    /// The module, fit to compile when `problems` is empty.
    pub module: Module,
    /// What is wrong.
    pub problems: Vec<Problem>,
    /// Every definition of a name.
    pub symbols: Vec<Symbol>,
    /// Every use of a defined name.
    pub references: Vec<Reference>,
    /// Functions defined elsewhere that the module's interface items
    /// describe.
    pub provides: Vec<Provided>,
}

/// Nesting the checker walks on the caller's stack; deeper modules are
/// checked on a thread of their own with [`DEEP_STACK`] bytes of stack.
const SHALLOW: usize = 48;

/// The stack of the thread a deeply nested module is checked on: room for
/// [`MAX_CHECK_DEPTH`] levels in an unoptimised build.
const DEEP_STACK: usize = 256 << 20;

/// The deepest a module's lists may nest to be checked. Its text form is
/// read to [`crate::sexpr::MAX_DEPTH`]; IR a program makes, such as a
/// grammar's templates, may nest deeper, to this.
pub const MAX_CHECK_DEPTH: usize = 4 * crate::sexpr::MAX_DEPTH;

/// How deep the lists of `units` nest, found without recursion.
fn depth(units: &[Unit<'_>]) -> usize {
    let mut deepest = 0;
    let mut stack: Vec<(&Sexpr, usize)> = units
        .iter()
        .flat_map(|u| u.items.iter().map(|s| (s, 1)))
        .collect();
    while let Some((s, d)) = stack.pop() {
        deepest = deepest.max(d);
        if let SexprKind::List(items) = &s.kind {
            stack.extend(items.iter().map(|i| (i, d + 1)));
        }
    }
    deepest
}

/// Read and check the items of one module.
///
/// Checking recurses as deep as the items nest. A module nested deeper
/// than a few dozen levels is checked on a thread with a large stack, so
/// any input up to [`MAX_CHECK_DEPTH`] is checked whatever stack the
/// caller has; deeper is refused.
#[must_use]
pub fn check(units: &[Unit<'_>], options: &Options<'_>) -> Checked {
    let deepest = depth(units);
    if deepest > MAX_CHECK_DEPTH {
        let mut checked = check_here(&[], options);
        let span = units
            .iter()
            .rev()
            .find_map(|u| u.items.first().map(|s| s.span.clone()))
            .unwrap_or(0..0);
        checked.problems.push(Problem::new(
            Kind::Syntax,
            span,
            "too-deep",
            format!("lists nested deeper than {MAX_CHECK_DEPTH} levels are not checked"),
        ));
        return checked;
    }
    if deepest > SHALLOW {
        let deep = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("liminal-ir check".to_owned())
                .stack_size(DEEP_STACK)
                .spawn_scoped(scope, || check_here(units, options))
                .ok()
                .map(std::thread::ScopedJoinHandle::join)
        });
        match deep {
            Some(Ok(checked)) => return checked,
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            // No thread to be had: check here.
            None => {}
        }
    }
    check_here(units, options)
}

fn check_here(units: &[Unit<'_>], options: &Options<'_>) -> Checked {
    let mut checker = Checker {
        options,
        problems: Vec::new(),
        symbols: Vec::new(),
        references: Vec::new(),
        structs: Vec::new(),
        struct_names: HashMap::new(),
        names: HashMap::new(),
        private: HashMap::new(),
        exposes: None,
        functions: Vec::new(),
        function_info: Vec::new(),
        globals: Vec::new(),
        strings: Vec::new(),
        string_ids: HashMap::new(),
        provides: Vec::new(),
        builtin: false,
        f: FnState::default(),
    };
    checker.declare_structs(units);
    checker.declare_items(units);
    checker.check_bodies(units);
    let Checker {
        problems,
        symbols,
        references,
        functions,
        globals,
        strings,
        provides,
        ..
    } = checker;
    let module = Module {
        name: options.name.clone(),
        functions,
        globals,
        strings,
    };
    let mut problems = problems;
    if problems.is_empty()
        && let Some(span) = find_poison(&module)
    {
        // Every refused expression comes with a problem; should one not,
        // the module must still not be compiled.
        problems.push(Problem::new(
            Kind::Check,
            span,
            "internal",
            "Liminal refused this without saying why; please report it".to_owned(),
        ));
    }
    Checked {
        module,
        problems,
        symbols,
        references,
        provides,
    }
}

/// A memory type: what may live behind a pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MemTy {
    Value(Type),
    Struct(usize),
    Array(Box<MemTy>, u64),
}

/// How far a struct's layout has been worked out.
#[derive(Debug, Clone)]
enum LayoutState {
    /// Not yet.
    Unvisited,
    /// Being laid out: a struct met again now holds itself.
    Busy,
    /// Laid out.
    Done(Layout),
    /// It has no layout, and a problem says why.
    Failed,
}

#[derive(Debug)]
struct StructInfo {
    name: String,
    /// The definition, read in a second step.
    def: Option<Sexpr>,
    fields: Vec<(String, MemTy)>,
    state: LayoutState,
    symbol: usize,
}

/// The largest a type may be: 1 TiB. Larger sizes are refused, so no
/// arithmetic on them can overflow.
const MAX_SIZE: u64 = 1 << 40;

/// The largest one stack slot may be: 1 GiB.
const MAX_STACK: u64 = 1 << 30;

/// What a module-level name stands for.
#[derive(Debug, Clone, Copy)]
enum Name {
    Func(FuncId),
    Global(GlobalId),
    Provide,
}

/// A parameter list: the types, the names and where they are written, and
/// which parameter takes the caller's line.
#[derive(Debug)]
struct Params {
    types: Vec<Type>,
    names: Vec<(String, Range<usize>)>,
    caller_line: Option<usize>,
}

#[derive(Debug, Clone)]
struct FuncInfo {
    symbol: usize,
    /// The parameter that takes the caller's line, if one does.
    caller_line: Option<usize>,
    /// Parameter names and where they are written.
    params: Vec<(String, Range<usize>)>,
    builtin: bool,
}

/// What wants a value, and of which type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    /// A value of this type.
    Type(Type),
    /// A value of any type.
    Any,
    /// No value: it is dropped.
    Nothing,
}

#[derive(Debug, Default)]
struct FnState {
    locals: Vec<Local>,
    local_symbols: Vec<usize>,
    scopes: Vec<Vec<(String, LocalId)>>,
    slots: Vec<Slot>,
    loops: usize,
    ret: Option<Type>,
}

struct Checker<'a> {
    options: &'a Options<'a>,
    problems: Vec<Problem>,
    symbols: Vec<Symbol>,
    references: Vec<Reference>,
    structs: Vec<StructInfo>,
    struct_names: HashMap<String, usize>,
    names: HashMap<String, Name>,
    /// Names built-in items keep to themselves (see [`Unit::exposes`]).
    private: HashMap<String, Name>,
    /// What the unit being read exposes, if it is built in.
    exposes: Option<Vec<String>>,
    functions: Vec<Function>,
    function_info: Vec<FuncInfo>,
    globals: Vec<Global>,
    strings: Vec<Vec<u8>>,
    string_ids: HashMap<Vec<u8>, usize>,
    provides: Vec<Provided>,
    /// Whether the unit being read is built in.
    builtin: bool,
    f: FnState,
}

/// An expression that stands in for one that has a problem: it fits any
/// type, so one mistake is reported once.
fn poison(span: Range<usize>) -> Expr {
    Expr {
        kind: ExprKind::Int(0),
        ty: Ty::Never,
        span,
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

/// Whether `name` can be a C symbol.
fn is_c_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether an atom is written as a number.
fn looks_numeric(text: &str) -> bool {
    let body = text.strip_prefix(['-', '+']).unwrap_or(text);
    body.bytes().next().is_some_and(|b| b.is_ascii_digit())
        || (body.starts_with('.') && body.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
}

/// Whether an expression is a number whose type comes from where it is
/// used.
fn is_flexible(s: &Sexpr) -> bool {
    match &s.kind {
        SexprKind::Atom(text) => looks_numeric(text),
        SexprKind::List(items) => match items.first().and_then(Sexpr::as_atom) {
            Some("neg") => items.len() == 2 && is_flexible(&items[1]),
            Some("size") => true,
            _ => false,
        },
        SexprKind::Str(_) | SexprKind::Name(_) => false,
    }
}

/// An integer literal's value: `-12`, `1_000`, `0xff`, `0b101`.
fn parse_int(text: &str) -> Option<i128> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let clean: String = body.chars().filter(|&c| c != '_').collect();
    if clean.is_empty() || body.starts_with('_') {
        return None;
    }
    let value = if let Some(hex) = clean.strip_prefix("0x") {
        u128::from_str_radix(hex, 16).ok()?
    } else if let Some(bin) = clean.strip_prefix("0b") {
        u128::from_str_radix(bin, 2).ok()?
    } else if clean.bytes().all(|b| b.is_ascii_digit()) {
        clean.parse::<u128>().ok()?
    } else {
        return None;
    };
    let value = i128::try_from(value).ok()?;
    Some(if negative { -value } else { value })
}

/// A float literal's value: `1.5`, `-2e10`, `.5`.
fn parse_float(text: &str) -> Option<f64> {
    let clean: String = text.chars().filter(|&c| c != '_').collect();
    if !clean.contains(['.', 'e', 'E']) || clean.contains("0x") {
        return None;
    }
    let value: f64 = clean.parse().ok()?;
    value.is_finite().then_some(value)
}

/// `value` as the two's complement bits of `ty`, sign-extended to 64 bits
/// for signed types.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn int_bits(value: i128, ty: Type) -> u64 {
    // In range for `ty`, so the low 64 bits are its two's complement.
    let bits = value as u64;
    if ty.is_signed() || ty.bits() == 64 {
        bits
    } else {
        bits & ((1u64 << ty.bits()) - 1)
    }
}

/// How a type is written in a signature.
fn ret_name(ret: Option<Type>) -> &'static str {
    ret.map_or("void", Type::name)
}

impl Checker<'_> {
    // ---- problems and names ----

    fn problem(&mut self, span: Range<usize>, key: &'static str, message: String) -> &mut Problem {
        let mut problem = Problem::new(Kind::Check, span, key, message);
        problem.builtin = self.builtin;
        self.problems.push(problem);
        self.problems.last_mut().expect("just pushed")
    }

    fn syntax(&mut self, span: Range<usize>, message: impl Into<String>) {
        let mut problem = Problem::new(Kind::Syntax, span, "form", message.into());
        problem.builtin = self.builtin;
        self.problems.push(problem);
    }

    fn symbol(
        &mut self,
        name: &str,
        kind: SymbolKind,
        span: Range<usize>,
        detail: String,
    ) -> usize {
        self.symbols.push(Symbol {
            name: name.to_owned(),
            kind,
            span,
            detail,
            builtin: self.builtin,
        });
        self.symbols.len() - 1
    }

    fn reference(&mut self, span: &Range<usize>, symbol: usize) {
        self.references.push(Reference {
            span: (span.start, span.end),
            symbol,
        });
    }

    /// The name an item defines: its atom, if it is a usable name.
    fn name_atom<'s>(
        &mut self,
        s: Option<&'s Sexpr>,
        what: &str,
        span: &Range<usize>,
    ) -> Option<&'s Sexpr> {
        match s {
            Some(
                atom @ Sexpr {
                    kind: SexprKind::Atom(text),
                    ..
                },
            ) if !looks_numeric(text)
                && !RESERVED_ATOMS.contains(&text.as_str())
                && Type::from_name(text).is_none() =>
            {
                Some(atom)
            }
            // A name is a name whatever it is spelled.
            Some(
                name @ Sexpr {
                    kind: SexprKind::Name(text),
                    ..
                },
            ) if !text.is_empty() => Some(name),
            Some(other) => {
                self.syntax(other.span.clone(), format!("expected {what}"));
                None
            }
            None => {
                self.syntax(span.clone(), format!("expected {what}"));
                None
            }
        }
    }

    /// What `name` refers to from the code being read. Built-in code sees
    /// its private names first, and so does any code that writes the name
    /// as an atom: a grammar's templates write atoms, and the names its
    /// users wrote as `|name|`, which never reach a private name.
    fn lookup(&self, name: &str, atom: bool) -> Option<Name> {
        let private = if self.builtin || atom {
            self.private.get(name)
        } else {
            None
        };
        private.or_else(|| self.names.get(name)).copied()
    }

    /// Claim a module-level name; report it if it is taken.
    fn claim(&mut self, name: &str, span: &Range<usize>, what: Name) {
        if self.builtin
            && self
                .exposes
                .as_ref()
                .is_some_and(|names| !names.iter().any(|n| n == name))
        {
            if self.private.contains_key(name) {
                self.problem(
                    span.clone(),
                    "duplicate",
                    format!("`{name}` is defined twice"),
                )
                .args
                .push(("name", name.to_owned()));
            } else {
                self.private.insert(name.to_owned(), what);
            }
            return;
        }
        if let Some(existing) = self.names.get(name).copied() {
            let builtin = match existing {
                Name::Func(id) => self.function_info[id].builtin,
                Name::Global(_) | Name::Provide => false,
            };
            if builtin && !self.builtin {
                self.problem(
                    span.clone(),
                    "builtin-redefined",
                    format!("`{name}` is built in and cannot be defined again"),
                )
                .args
                .push(("name", name.to_owned()));
            } else {
                self.problem(
                    span.clone(),
                    "duplicate",
                    format!("`{name}` is defined twice"),
                )
                .args
                .push(("name", name.to_owned()));
            }
            return;
        }
        self.names.insert(name.to_owned(), what);
    }

    /// Report a symbol name C cannot use.
    fn check_symbol_name(&mut self, name: &str, span: &Range<usize>) {
        if !is_c_ident(name) {
            self.problem(
                span.clone(),
                "not-c-name",
                format!(
                    "`{name}` cannot be a symbol: use letters, digits and `_`, not starting \
                     with a digit"
                ),
            )
            .args
            .push(("name", name.to_owned()));
        } else if name != "main" && C_RESERVED.contains(&name) {
            self.problem(
                span.clone(),
                "c-reserved",
                format!("`{name}` is a word C reserves, so it cannot name a function C sees"),
            )
            .args
            .push(("name", name.to_owned()));
        }
    }

    // ---- types ----

    fn value_type(&mut self, s: &Sexpr) -> Option<Type> {
        let found = s.as_atom().and_then(Type::from_name);
        if found.is_none() {
            self.syntax(
                s.span.clone(),
                format!("expected a type: {}", Type::ALL.map(Type::name).join(", ")),
            );
        }
        found
    }

    /// A return type: `Some(None)` for `void`, `None` if it is not a type.
    #[allow(clippy::option_option)]
    fn ret_type(&mut self, s: &Sexpr) -> Option<Option<Type>> {
        if s.as_atom() == Some("void") {
            return Some(None);
        }
        self.value_type(s).map(Some)
    }

    fn mem_type(&mut self, s: &Sexpr) -> Option<MemTy> {
        if let Some(text) = s.as_name() {
            if let Some(t) = s.as_atom().and_then(Type::from_name) {
                return Some(MemTy::Value(t));
            }
            if let Some(&id) = self.struct_names.get(text) {
                let symbol = self.structs[id].symbol;
                self.reference(&s.span, symbol);
                return Some(MemTy::Struct(id));
            }
            self.problem(s.span.clone(), "unknown-type", format!("no type `{text}`"))
                .args
                .push(("name", text.to_owned()));
            return None;
        }
        if s.head() == Some("array") {
            let items = s.as_list().unwrap_or_default();
            if items.len() == 3 {
                let elem = self.mem_type(&items[1])?;
                let count = items[2]
                    .as_atom()
                    .and_then(parse_int)
                    .and_then(|n| u64::try_from(n).ok());
                if let Some(count) = count {
                    return Some(MemTy::Array(Box::new(elem), count));
                }
            }
            self.syntax(s.span.clone(), "expected `(array TYPE COUNT)`");
            return None;
        }
        self.syntax(s.span.clone(), "expected a type");
        None
    }

    /// The size and alignment of a memory type, laying out structs as
    /// needed. A type with no layout gives `None`, and a problem says why:
    /// at `span` for an array too large, at the struct's definition for a
    /// struct that holds itself or is too large (reported once).
    fn layout(&mut self, ty: &MemTy, depth: usize, span: &Range<usize>) -> Option<(u64, u64)> {
        match ty {
            MemTy::Value(t) => Some((t.size(), t.size())),
            MemTy::Array(elem, count) => {
                let (size, align) = self.layout(elem, depth, span)?;
                let Some(total) = size.checked_mul(*count).filter(|&n| n <= MAX_SIZE) else {
                    self.problem(
                        span.clone(),
                        "type-too-large",
                        format!("this type is larger than {MAX_SIZE} bytes"),
                    );
                    return None;
                };
                Some((total, align))
            }
            MemTy::Struct(id) => {
                let id = *id;
                match &self.structs[id].state {
                    LayoutState::Done(layout) => return Some((layout.size, layout.align)),
                    LayoutState::Failed => return None,
                    LayoutState::Busy | LayoutState::Unvisited => {}
                }
                let name = self.structs[id].name.clone();
                let def_span = self.structs[id]
                    .def
                    .as_ref()
                    .map_or_else(|| span.clone(), |d| d.span.clone());
                if matches!(self.structs[id].state, LayoutState::Busy) || depth > 64 {
                    self.structs[id].state = LayoutState::Failed;
                    self.problem(
                        def_span,
                        "struct-cycle",
                        format!("`{name}` holds itself, so it has no size; hold a `ptr` instead"),
                    );
                    return None;
                }
                self.structs[id].state = LayoutState::Busy;
                let fields = self.structs[id].fields.clone();
                let mut parts = Vec::with_capacity(fields.len());
                let mut ok = true;
                for (_, field) in &fields {
                    match self.layout(field, depth + 1, &def_span) {
                        Some(part) => parts.push(part),
                        None => ok = false,
                    }
                }
                if !ok {
                    // A field's problem is reported where it was found.
                    self.structs[id].state = LayoutState::Failed;
                    return None;
                }
                let Some(layout) = Layout::of_fields(&parts).filter(|l| l.size <= MAX_SIZE) else {
                    self.structs[id].state = LayoutState::Failed;
                    self.problem(
                        def_span,
                        "type-too-large",
                        format!("`{name}` is larger than {MAX_SIZE} bytes"),
                    );
                    return None;
                };
                let result = (layout.size, layout.align);
                self.structs[id].state = LayoutState::Done(layout);
                Some(result)
            }
        }
    }

    // ---- declarations ----

    fn declare_structs(&mut self, units: &[Unit<'_>]) {
        for unit in units {
            self.builtin = unit.builtin;
            for item in unit.items {
                if item.head() != Some("struct") {
                    continue;
                }
                let items = item.as_list().unwrap_or_default();
                let Some(name) = self.name_atom(items.get(1), "the struct's name", &item.span)
                else {
                    continue;
                };
                let text = name.as_name().unwrap_or_default().to_owned();
                if self.struct_names.contains_key(&text) {
                    self.problem(
                        name.span.clone(),
                        "duplicate",
                        format!("`{text}` is defined twice"),
                    )
                    .args
                    .push(("name", text.clone()));
                    continue;
                }
                let symbol = self.symbol(
                    &text,
                    SymbolKind::Struct,
                    name.span.clone(),
                    format!("struct {text}"),
                );
                self.struct_names.insert(text.clone(), self.structs.len());
                self.structs.push(StructInfo {
                    name: text,
                    def: Some(item.clone()),
                    fields: Vec::new(),
                    state: LayoutState::Unvisited,
                    symbol,
                });
            }
        }
        // Fields, now that every struct has a name.
        for id in 0..self.structs.len() {
            let Some(def) = self.structs[id].def.clone() else {
                continue;
            };
            let mut fields: Vec<(String, MemTy)> = Vec::new();
            for field in def.as_list().unwrap_or_default().iter().skip(2) {
                let parts = field.as_list().unwrap_or_default();
                let (Some(name), Some(ty)) = (parts.first().and_then(Sexpr::as_name), parts.get(1))
                else {
                    self.syntax(field.span.clone(), "expected a field: `(NAME TYPE)`");
                    continue;
                };
                if fields.iter().any(|(n, _)| n == name) {
                    self.problem(
                        field.span.clone(),
                        "duplicate",
                        format!("`{name}` is a field twice"),
                    );
                    continue;
                }
                if let Some(ty) = self.mem_type(ty) {
                    fields.push((name.to_owned(), ty));
                }
            }
            self.structs[id].fields = fields;
        }
        for id in 0..self.structs.len() {
            let span = self.structs[id]
                .def
                .as_ref()
                .map_or(0..0, |d| d.span.clone());
            let _ = self.layout(&MemTy::Struct(id), 0, &span);
        }
    }

    /// Read a parameter list. Unnamed parameters (bare types) are allowed
    /// where `names_needed` is false.
    fn params(
        &mut self,
        s: Option<&Sexpr>,
        span: &Range<usize>,
        names_needed: bool,
    ) -> Option<Params> {
        let Some(list) = s.and_then(Sexpr::as_list) else {
            self.syntax(
                s.map_or_else(|| span.clone(), |s| s.span.clone()),
                "expected a list of parameters, such as `((x i64) (y i64))`",
            );
            return None;
        };
        let mut types = Vec::with_capacity(list.len());
        let mut names = Vec::with_capacity(list.len());
        let mut caller_line = None;
        for param in list {
            if let Some(t) = param.as_atom().and_then(Type::from_name)
                && !names_needed
            {
                types.push(t);
                names.push((String::new(), param.span.clone()));
                continue;
            }
            let parts = param.as_list().unwrap_or_default();
            let name = self.name_atom(parts.first(), "a parameter: `(NAME TYPE)`", &param.span);
            let ty = parts.get(1).and_then(|t| self.value_type(t));
            let (Some(name), Some(ty)) = (name, ty) else {
                continue;
            };
            match parts.get(2).and_then(Sexpr::as_atom) {
                None => {}
                Some("caller-line") if ty.is_int() => caller_line = Some(types.len()),
                Some(_) => self.syntax(
                    parts[2].span.clone(),
                    "a parameter may say only `caller-line`, which an integer parameter may",
                ),
            }
            types.push(ty);
            names.push((
                name.as_name().unwrap_or_default().to_owned(),
                name.span.clone(),
            ));
        }
        Some(Params {
            types,
            names,
            caller_line,
        })
    }

    fn signature_detail(name: &str, params: &[(String, Range<usize>)], sig: &Signature) -> String {
        let list: Vec<String> = params
            .iter()
            .zip(&sig.params)
            .map(|((n, _), t)| {
                if n.is_empty() {
                    t.name().to_owned()
                } else {
                    format!("{n}: {t}")
                }
            })
            .collect();
        match sig.ret {
            Some(ret) => format!("fn {name}({}) -> {ret}", list.join(", ")),
            None => format!("fn {name}({})", list.join(", ")),
        }
    }

    #[allow(clippy::too_many_lines)] // One `match` over the kinds of item.
    fn declare_items(&mut self, units: &[Unit<'_>]) {
        for unit in units {
            self.builtin = unit.builtin;
            self.exposes = unit
                .exposes
                .filter(|_| unit.builtin)
                .map(|names| names.iter().map(|&n| n.to_owned()).collect());
            for item in unit.items {
                let items = item.as_list().unwrap_or_default();
                match item.head() {
                    Some("struct") => {}
                    Some(head @ ("func" | "import" | "provide")) => {
                        let Some(name_atom) =
                            self.name_atom(items.get(1), "the function's name", &item.span)
                        else {
                            continue;
                        };
                        let name = name_atom.as_name().unwrap_or_default().to_owned();
                        let mut at = 2;
                        let mut linkage = match head {
                            "func" => Linkage::Internal,
                            _ => Linkage::Import,
                        };
                        if head == "func" {
                            match items.get(2).and_then(Sexpr::as_atom) {
                                Some("export") => (linkage, at) = (Linkage::Export, 3),
                                Some("internal") => at = 3,
                                Some("entry") => (linkage, at) = (Linkage::Entry, 3),
                                Some(other) => {
                                    self.syntax(
                                        items[2].span.clone(),
                                        format!(
                                            "`{other}` is not a linkage: use `export`, `internal` or `entry`"
                                        ),
                                    );
                                    continue;
                                }
                                None => {}
                            }
                        }
                        let Some(Params {
                            types: params,
                            names: param_names,
                            caller_line,
                        }) = self.params(items.get(at), &item.span, head == "func")
                        else {
                            continue;
                        };
                        let ret = if let Some(r) = items.get(at + 1) {
                            self.ret_type(r)
                        } else {
                            self.syntax(item.span.clone(), "expected the return type, or `void`");
                            None
                        };
                        let Some(ret) = ret else {
                            continue;
                        };
                        let noreturn =
                            items.get(at + 2).and_then(Sexpr::as_atom) == Some("noreturn");
                        if head != "func" && items.len() > at + 2 + usize::from(noreturn) {
                            self.syntax(
                                items[at + 2 + usize::from(noreturn)].span.clone(),
                                format!("`{head}` has no code; only `noreturn` may follow the return type"),
                            );
                        }
                        let sig = Signature { params, ret };
                        let detail = Self::signature_detail(&name, &param_names, &sig);
                        let span = name_atom.span.clone();
                        if matches!(linkage, Linkage::Export | Linkage::Import) {
                            self.check_symbol_name(&name, &span);
                        }
                        if noreturn && sig.ret.is_some() {
                            self.problem(
                                span.clone(),
                                "noreturn-value",
                                format!("`{name}` never returns, so it gives no value: its type is `void`"),
                            );
                        }
                        if caller_line.is_some() && linkage == Linkage::Export {
                            self.problem(
                                span.clone(),
                                "caller-line-export",
                                format!("`{name}` is called from other languages, which pass no line: it cannot take `caller-line`"),
                            );
                        }
                        if linkage == Linkage::Entry {
                            if !sig.params.is_empty() {
                                self.problem(
                                    span.clone(),
                                    "entry-params",
                                    format!("`{name}` takes no parameters"),
                                )
                                .args
                                .push(("name", name.clone()));
                            }
                            if sig.ret.is_some_and(|t| !t.is_int()) {
                                self.problem(
                                    span.clone(),
                                    "entry-ret",
                                    format!(
                                        "`{name}` gives the exit status: an integer, or `void`"
                                    ),
                                );
                            }
                            if let Some(other) =
                                self.functions.iter().find(|f| f.linkage == Linkage::Entry)
                            {
                                let other = other.name.clone();
                                self.problem(
                                    span.clone(),
                                    "duplicate-entry",
                                    format!(
                                        "a program starts in one place: `{other}` is already it"
                                    ),
                                );
                            }
                        }
                        if head == "provide" {
                            let _ = self.symbol(&name, SymbolKind::Provide, span.clone(), detail);
                            self.provides.push(Provided {
                                name: name.clone(),
                                sig,
                                param_names: param_names.iter().map(|(n, _)| n.clone()).collect(),
                                noreturn,
                                span: span.clone(),
                            });
                            self.claim(&name, &span, Name::Provide);
                            continue;
                        }
                        let kind = if head == "import" {
                            SymbolKind::Import
                        } else {
                            SymbolKind::Function
                        };
                        let symbol = self.symbol(&name, kind, span.clone(), detail);
                        let id = self.functions.len();
                        if !self.builtin
                            && matches!(linkage, Linkage::Export | Linkage::Import)
                            && let Some(Name::Func(other)) = self.private.get(&name).copied()
                            && self.functions[other].linkage == Linkage::Import
                        {
                            self.problem(
                                span.clone(),
                                "runtime-symbol",
                                format!("`{name}` is a symbol the built-in code imports, so this file cannot import or export one"),
                            )
                            .args
                            .push(("name", name.clone()));
                        }
                        self.claim(&name, &span, Name::Func(id));
                        self.functions.push(Function {
                            name,
                            linkage,
                            sig,
                            noreturn,
                            body: None,
                            span: item.span.clone(),
                        });
                        self.function_info.push(FuncInfo {
                            symbol,
                            caller_line,
                            params: param_names,
                            builtin: self.builtin,
                        });
                    }
                    Some("global") => self.declare_global(item, items),
                    Some(other) => {
                        let other = other.to_owned();
                        self.syntax(
                            item.span.clone(),
                            format!(
                                "`{other}` cannot start an item: use `func`, `import`, `provide`, `global` or `struct`"
                            ),
                        );
                    }
                    None => self.syntax(
                        item.span.clone(),
                        "expected an item, such as `(func NAME (PARAMS) TYPE BODY…)`",
                    ),
                }
            }
        }
    }

    fn declare_global(&mut self, item: &Sexpr, items: &[Sexpr]) {
        let Some(name_atom) = self.name_atom(items.get(1), "the global's name", &item.span) else {
            return;
        };
        let name = name_atom.as_name().unwrap_or_default().to_owned();
        let Some(ty) = items.get(2).and_then(|t| self.mem_type(t)) else {
            if items.len() < 3 {
                self.syntax(item.span.clone(), "expected `(global NAME TYPE …)`");
            }
            return;
        };
        let Some((size, align)) = self.layout(&ty, 0, &item.span) else {
            return;
        };
        let mut linkage = Linkage::Internal;
        let mut mutable = true;
        let mut init = None;
        for part in items.iter().skip(3) {
            match part.as_atom() {
                Some("export") => linkage = Linkage::Export,
                Some("internal") => linkage = Linkage::Internal,
                Some("import") => linkage = Linkage::Import,
                Some("const") => mutable = false,
                _ => init = self.global_init(part, &ty, size),
            }
        }
        if matches!(linkage, Linkage::Export | Linkage::Import) {
            self.check_symbol_name(&name, &name_atom.span);
        }
        if linkage == Linkage::Import && init.is_some() {
            self.problem(
                part_span(items),
                "import-init",
                format!("`{name}` is defined elsewhere, so it cannot have contents here"),
            );
            init = None;
        }
        let detail = format!("global {name}");
        let _ = self.symbol(&name, SymbolKind::Global, name_atom.span.clone(), detail);
        let id = self.globals.len();
        self.claim(&name, &name_atom.span, Name::Global(id));
        self.globals.push(Global {
            name,
            linkage,
            size,
            align,
            init,
            mutable,
            span: item.span.clone(),
        });
    }

    /// A global's first contents.
    /// A global's first contents: at most `size` bytes, the rest zeros.
    /// Only constants are read, never code, as no function runs them.
    fn global_init(&mut self, s: &Sexpr, ty: &MemTy, size: u64) -> Option<Vec<u8>> {
        let len = usize::try_from(size).unwrap_or(usize::MAX);
        if s.head() == Some("bytes") {
            let items = s.as_list().unwrap_or_default();
            let Some(SexprKind::Str(bytes)) = items.get(1).map(|b| &b.kind) else {
                self.syntax(s.span.clone(), "expected `(bytes \"…\")`");
                return None;
            };
            if bytes.len() > len {
                self.problem(
                    s.span.clone(),
                    "init-size",
                    format!("{} bytes do not fit in {size}", bytes.len()),
                );
                return None;
            }
            return Some(bytes.clone());
        }
        let MemTy::Value(t) = ty else {
            self.syntax(
                s.span.clone(),
                "a struct or an array starts as zeros, or as `(bytes \"…\")`",
            );
            return None;
        };
        if !is_constant(s) {
            self.problem(
                s.span.clone(),
                "init-const",
                "a global starts as a number written here, or as `(bytes \"…\")`".to_owned(),
            );
            return None;
        }
        let value = self.expr(s, Want::Type(*t));
        let folded = fold(&value, *t);
        let bytes = match folded {
            ExprKind::Int(bits) => bits.to_le_bytes()[..len].to_vec(),
            #[allow(clippy::cast_possible_truncation)]
            ExprKind::Float(f) if *t == Type::F32 => (f as f32).to_le_bytes().to_vec(),
            ExprKind::Float(f) => f.to_le_bytes().to_vec(),
            ExprKind::Bool(b) => vec![u8::from(b)],
            ExprKind::Null => vec![0; 8],
            _ => {
                if value.ty != Ty::Never {
                    self.problem(
                        s.span.clone(),
                        "init-const",
                        "a global starts as a number written here".to_owned(),
                    );
                }
                return None;
            }
        };
        Some(bytes)
    }

    // ---- bodies ----

    fn check_bodies(&mut self, units: &[Unit<'_>]) {
        let mut next = 0;
        for unit in units {
            self.builtin = unit.builtin;
            for item in unit.items {
                if item.head() != Some("func") {
                    continue;
                }
                // Functions were declared in this same order; one whose
                // declaration failed was skipped there and is skipped here.
                let Some(id) = (next..self.functions.len()).find(|&i| {
                    self.functions[i].span == item.span
                        && self.functions[i].linkage != Linkage::Import
                }) else {
                    continue;
                };
                next = id + 1;
                self.body(id, item);
            }
        }
    }

    fn body(&mut self, id: FuncId, item: &Sexpr) {
        let items = item.as_list().unwrap_or_default();
        let at = match items.get(2).and_then(Sexpr::as_atom) {
            Some("export" | "internal" | "entry") => 3,
            _ => 2,
        };
        let noreturn = self.functions[id].noreturn;
        let code_at = at + 2 + usize::from(noreturn);
        let ret = self.functions[id].sig.ret;
        self.f = FnState {
            ret,
            ..FnState::default()
        };
        let info = self.function_info[id].clone();
        let params = self.functions[id].sig.params.clone();
        let mut scope = Vec::new();
        for ((name, span), ty) in info.params.iter().zip(&params) {
            if scope.iter().any(|(n, _): &(String, LocalId)| n == name) {
                self.problem(
                    span.clone(),
                    "duplicate-param",
                    format!("`{name}` is a parameter twice"),
                )
                .args
                .push(("name", name.clone()));
            }
            let local = self.f.locals.len();
            let symbol = self.symbol(name, SymbolKind::Param, span.clone(), ty.name().to_owned());
            self.f.locals.push(Local {
                name: name.clone(),
                ty: *ty,
                span: span.clone(),
            });
            self.f.local_symbols.push(symbol);
            scope.push((name.clone(), local));
        }
        self.f.scopes.push(scope);
        let want = match ret {
            Some(t) => Want::Type(t),
            None => Want::Nothing,
        };
        let code = items.get(code_at..).unwrap_or_default();
        let block = self.block(code, want, &item.span);
        let state = std::mem::take(&mut self.f);
        self.functions[id].body = Some(Body {
            locals: state.locals,
            slots: state.slots,
            block,
        });
    }

    /// Items in a scope of their own: statements, then a value if `want`
    /// asks for one and the last item gives it.
    fn block(&mut self, items: &[Sexpr], want: Want, span: &Range<usize>) -> Block {
        self.f.scopes.push(Vec::new());
        let mut block = Block::default();
        let count = items.len();
        for (i, item) in items.iter().enumerate() {
            let last = i + 1 == count;
            if last && want != Want::Nothing && !is_statement(item) {
                let value = self.expr(item, want);
                if value.ty == Ty::Void {
                    self.no_value(&value.span);
                }
                block.value = Some(Box::new(value));
            } else {
                let stmt = self.stmt(item);
                block.stmts.push(stmt);
            }
        }
        if want != Want::Nothing
            && block.value.is_none()
            && !block_diverges(&block)
            && let Some(last) = items.last()
        {
            self.no_value(&last.span);
        }
        if count == 0 && matches!(want, Want::Type(_) | Want::Any) {
            // An empty block where a value is wanted.
            self.no_value(span);
        }
        self.f.scopes.pop();
        block
    }

    fn no_value(&mut self, span: &Range<usize>) {
        self.problem(span.clone(), "no-value", "this gives no value".to_owned());
    }

    fn stmt(&mut self, s: &Sexpr) -> Stmt {
        let items = s.as_list().unwrap_or_default();
        match s.head() {
            Some("let") => self.let_stmt(s, items),
            Some("set") => {
                let target = items.get(1).and_then(Sexpr::as_name).and_then(|name| {
                    let found = self.lookup_local(name);
                    if found.is_none() {
                        self.unknown_variable(name, &items[1].span);
                    }
                    found
                });
                let ty = target.map_or(Want::Any, |id| Want::Type(self.f.locals[id].ty));
                if items.len() != 3 {
                    self.syntax(s.span.clone(), "expected `(set NAME VALUE)`");
                }
                let value = items
                    .get(2)
                    .map_or_else(|| poison(s.span.clone()), |v| self.expr(v, ty));
                match target {
                    Some(id) => {
                        let symbol = self.f.local_symbols[id];
                        self.reference(&items[1].span, symbol);
                        Stmt::Set(id, value)
                    }
                    None => Stmt::Expr(value),
                }
            }
            Some("store") => {
                if items.len() != 4 {
                    self.syntax(s.span.clone(), "expected `(store TYPE ADDRESS VALUE)`");
                    return Stmt::Expr(poison(s.span.clone()));
                }
                let ty = self.value_type(&items[1]);
                let addr = self.expr(&items[2], Want::Type(Type::Ptr));
                let value = self.expr(&items[3], ty.map_or(Want::Any, Want::Type));
                match ty {
                    Some(ty) => Stmt::Store { ty, addr, value },
                    None => Stmt::Expr(value),
                }
            }
            Some("while") => {
                let Some(cond) = items.get(1) else {
                    self.syntax(s.span.clone(), "expected `(while CONDITION BODY…)`");
                    return Stmt::Expr(poison(s.span.clone()));
                };
                let cond = self.expr(cond, Want::Type(Type::Bool));
                self.f.loops += 1;
                let body = self.block(&items[2..], Want::Nothing, &s.span);
                self.f.loops -= 1;
                Stmt::While { cond, body }
            }
            Some(word @ ("break" | "continue")) => {
                if self.f.loops == 0 {
                    self.problem(
                        s.span.clone(),
                        "outside-loop",
                        format!("`{word}` is only for inside a `while`"),
                    );
                }
                if items.len() > 1 {
                    self.syntax(s.span.clone(), format!("`{word}` takes nothing"));
                }
                if word == "break" {
                    Stmt::Break
                } else {
                    Stmt::Continue
                }
            }
            Some("return") => {
                let value = match (self.f.ret, items.get(1)) {
                    (Some(t), Some(v)) => Some(self.expr(v, Want::Type(t))),
                    (Some(t), None) => {
                        self.problem(
                            s.span.clone(),
                            "missing-value",
                            format!("this function gives a `{t}`: return one"),
                        );
                        None
                    }
                    (None, Some(v)) => {
                        self.problem(
                            v.span.clone(),
                            "return-value",
                            "this function gives no value".to_owned(),
                        );
                        None
                    }
                    (None, None) => None,
                };
                Stmt::Return(value)
            }
            _ => Stmt::Expr(self.expr(s, Want::Nothing)),
        }
    }

    fn let_stmt(&mut self, s: &Sexpr, items: &[Sexpr]) -> Stmt {
        let Some(name_atom) = self.name_atom(items.get(1), "a variable name", &s.span) else {
            return Stmt::Expr(poison(s.span.clone()));
        };
        let name = name_atom.as_name().unwrap_or_default().to_owned();
        let declared = items
            .get(2)
            .and_then(Sexpr::as_atom)
            .and_then(Type::from_name);
        let value_at = if declared.is_some() { 3 } else { 2 };
        if items.len() > value_at + 1 || (declared.is_none() && items.len() < 3) {
            self.syntax(
                s.span.clone(),
                "expected `(let NAME VALUE)`, `(let NAME TYPE VALUE)` or `(let NAME TYPE)`",
            );
        }
        let value = items
            .get(value_at)
            .map(|v| self.expr(v, declared.map_or(Want::Any, Want::Type)));
        let ty = declared
            .or_else(|| value.as_ref().and_then(|v| v.ty.value()))
            .unwrap_or(Type::I64);
        if value.as_ref().is_some_and(|v| v.ty == Ty::Void) {
            self.no_value(&value.as_ref().expect("checked").span);
        }
        let Some(scope) = self.f.scopes.last() else {
            self.syntax(s.span.clone(), "`let` is for inside a function");
            return Stmt::Expr(poison(s.span.clone()));
        };
        if scope.iter().any(|(n, _)| *n == name) {
            self.problem(
                name_atom.span.clone(),
                "duplicate-local",
                format!("`{name}` is already a variable of this block"),
            )
            .args
            .push(("name", name.clone()));
        }
        let id = self.f.locals.len();
        let symbol = self.symbol(
            &name,
            SymbolKind::Local,
            name_atom.span.clone(),
            ty.name().to_owned(),
        );
        self.f.locals.push(Local {
            name: name.clone(),
            ty,
            span: name_atom.span.clone(),
        });
        self.f.local_symbols.push(symbol);
        if let Some(scope) = self.f.scopes.last_mut() {
            scope.push((name, id));
        }
        Stmt::Let(id, value)
    }

    fn lookup_local(&self, name: &str) -> Option<LocalId> {
        self.f.scopes.iter().rev().find_map(|scope| {
            scope
                .iter()
                .rev()
                .find(|(n, _)| n == name)
                .map(|&(_, id)| id)
        })
    }

    fn unknown_variable(&mut self, name: &str, span: &Range<usize>) {
        if matches!(
            self.lookup(name, false),
            Some(Name::Func(_) | Name::Provide)
        ) {
            self.problem(
                span.clone(),
                "unknown-variable-function",
                format!("`{name}` is not a variable here; it is a function"),
            )
            .args
            .push(("name", name.to_owned()));
        } else {
            self.problem(
                span.clone(),
                "unknown-variable",
                format!("`{name}` is not a variable here"),
            )
            .args
            .push(("name", name.to_owned()));
        }
    }

    /// `e` where `want` asks for a value: reported if it gives the wrong
    /// type or none.
    fn fit(&mut self, e: Expr, want: Want) -> Expr {
        match (want, e.ty) {
            (Want::Type(t), Ty::Value(u)) if t != u => {
                self.problem(
                    e.span.clone(),
                    "type-mismatch",
                    format!("expected `{t}`, found `{u}`"),
                )
                .args
                .extend([
                    ("expected", t.name().to_owned()),
                    ("found", u.name().to_owned()),
                ]);
                poison(e.span)
            }
            (Want::Type(_) | Want::Any, Ty::Void) => {
                self.no_value(&e.span);
                poison(e.span)
            }
            _ => e,
        }
    }

    /// An expression: the value of `s`, as `want` asks. Each form is read
    /// by a function of its own, so that this one, which every level of
    /// nesting passes through, keeps a small stack frame.
    fn expr(&mut self, s: &Sexpr, want: Want) -> Expr {
        match &s.kind {
            SexprKind::Atom(text) => self.atom(text, &s.span, want),
            SexprKind::Name(text) => self.variable(text, s.span.clone(), want),
            SexprKind::Str(bytes) => self.string(bytes, &s.span, want),
            SexprKind::List(items) => self.form(s, items, want),
        }
    }

    fn string(&mut self, bytes: &[u8], span: &Range<usize>, want: Want) -> Expr {
        let mut data = bytes.to_vec();
        data.push(0);
        let id = if let Some(&id) = self.string_ids.get(&data) {
            id
        } else {
            self.strings.push(data.clone());
            self.string_ids.insert(data, self.strings.len() - 1);
            self.strings.len() - 1
        };
        let e = Expr {
            kind: ExprKind::Str(id),
            ty: Ty::Value(Type::Ptr),
            span: span.clone(),
        };
        self.fit(e, want)
    }

    fn form(&mut self, s: &Sexpr, items: &[Sexpr], want: Want) -> Expr {
        let Some(head) = items.first().and_then(Sexpr::as_atom) else {
            self.syntax(s.span.clone(), "expected a form, such as `(add x 1)`");
            return poison(s.span.clone());
        };
        let args = &items[1..];
        if let Some(&(_, op)) = BinOp::ALL.iter().find(|(name, _)| *name == head) {
            return self.binary(op, s, args, want);
        }
        match head {
            "let" | "set" | "store" | "while" | "break" | "continue" | "return" => {
                self.statement_expr(s, head, want)
            }
            "call" => self.call(s, args, want),
            "do" => {
                let block = self.block(args, want, &s.span);
                let ty = block_ty(&block);
                if ty == Ty::Void && want != Want::Nothing {
                    // The block has said it gives no value; the `do` that
                    // holds it does not say so again.
                    return poison(s.span.clone());
                }
                let e = Expr {
                    kind: ExprKind::Block(block),
                    ty,
                    span: s.span.clone(),
                };
                self.fit(e, want)
            }
            "if" => self.if_expr(s, args, want),
            "&&" | "||" => self.logic(s, head, args, want),
            "neg" | "not" => self.unary(s, head, args, want),
            "cast" => self.cast(s, args, want),
            "load" => self.load(s, args, want),
            "stack" => self.stack(s, args, want),
            "field" => self.field(s, args, want),
            "index" | "offset" => self.index(s, head, args, want),
            "size" => self.size(s, args, want),
            "addr" => self.addr(s, args, want),
            _ => {
                if let Some(t) = Type::from_name(head) {
                    // `(TYPE VALUE)`: the value, as that type.
                    if args.len() != 1 {
                        self.syntax(s.span.clone(), format!("expected `({t} VALUE)`"));
                        return poison(s.span.clone());
                    }
                    let e = self.expr(&args[0], Want::Type(t));
                    return self.fit(e, want);
                }
                self.syntax(
                    items[0].span.clone(),
                    format!("`{head}` is not something the IR knows"),
                );
                poison(s.span.clone())
            }
        }
    }

    /// A statement where an expression is read.
    fn statement_expr(&mut self, s: &Sexpr, head: &str, want: Want) -> Expr {
        let stmt = self.stmt(s);
        let ty = if stmt_diverges(&stmt) || matches!(head, "break" | "continue" | "return") {
            Ty::Never
        } else {
            Ty::Void
        };
        let e = Expr {
            kind: ExprKind::Block(Block {
                stmts: vec![stmt],
                value: None,
            }),
            ty,
            span: s.span.clone(),
        };
        self.fit(e, want)
    }

    fn logic(&mut self, s: &Sexpr, head: &str, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 2 {
            self.syntax(span.clone(), format!("`{head}` takes two values"));
            return poison(span);
        }
        let a = Box::new(self.expr(&args[0], Want::Type(Type::Bool)));
        let b = Box::new(self.expr(&args[1], Want::Type(Type::Bool)));
        let e = Expr {
            kind: if head == "&&" {
                ExprKind::And(a, b)
            } else {
                ExprKind::Or(a, b)
            },
            ty: Ty::Value(Type::Bool),
            span,
        };
        self.fit(e, want)
    }

    fn unary(&mut self, s: &Sexpr, head: &str, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 1 {
            self.syntax(span.clone(), format!("`{head}` takes one value"));
            return poison(span);
        }
        let operand = self.expr(&args[0], want_value(want));
        let Some(t) = operand.ty.value() else {
            return operand;
        };
        let ok = if head == "neg" {
            t.is_int() || t.is_float()
        } else {
            t.is_int() || t == Type::Bool
        };
        if !ok {
            self.op_type(head, t, &span);
            return poison(span);
        }
        let op = if head == "neg" { UnOp::Neg } else { UnOp::Not };
        let e = Expr {
            kind: ExprKind::Unary(op, Box::new(operand)),
            ty: Ty::Value(t),
            span,
        };
        self.fit(e, want)
    }

    fn cast(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 2 {
            self.syntax(span.clone(), "expected `(cast TYPE VALUE)`");
            return poison(span);
        }
        let Some(to) = self.value_type(&args[0]) else {
            return poison(span);
        };
        let operand = self.expr(&args[1], Want::Any);
        let Some(from) = operand.ty.value() else {
            return operand;
        };
        if !cast_allowed(from, to) {
            self.problem(
                span.clone(),
                "bad-cast",
                format!("a `{from}` cannot become a `{to}`"),
            );
            return poison(span);
        }
        let e = Expr {
            kind: ExprKind::Cast(Box::new(operand)),
            ty: Ty::Value(to),
            span,
        };
        self.fit(e, want)
    }

    fn load(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 2 {
            self.syntax(span.clone(), "expected `(load TYPE ADDRESS)`");
            return poison(span);
        }
        let Some(t) = self.value_type(&args[0]) else {
            return poison(span);
        };
        let addr = self.expr(&args[1], Want::Type(Type::Ptr));
        let e = Expr {
            kind: ExprKind::Load(Box::new(addr)),
            ty: Ty::Value(t),
            span,
        };
        self.fit(e, want)
    }

    fn stack(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 1 {
            self.syntax(span.clone(), "expected `(stack TYPE)`");
            return poison(span);
        }
        let Some((size, align)) = self
            .mem_type(&args[0])
            .and_then(|t| self.layout(&t, 0, &span))
        else {
            return poison(span);
        };
        if size > MAX_STACK {
            self.problem(
                span.clone(),
                "stack-too-large",
                format!("{size} bytes is more than a stack holds; the most is {MAX_STACK}"),
            );
            return poison(span);
        }
        self.f.slots.push(Slot { size, align });
        let e = Expr {
            kind: ExprKind::Slot(self.f.slots.len() - 1),
            ty: Ty::Value(Type::Ptr),
            span,
        };
        self.fit(e, want)
    }

    fn index(&mut self, s: &Sexpr, head: &str, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        let (count, usage) = if head == "index" {
            (3, "expected `(index ADDRESS TYPE INDEX)`")
        } else {
            (2, "expected `(offset ADDRESS BYTES)`")
        };
        if args.len() != count {
            self.syntax(span.clone(), usage);
            return poison(span);
        }
        let base = self.expr(&args[0], Want::Type(Type::Ptr));
        let stride = if head == "index" {
            match self
                .mem_type(&args[1])
                .and_then(|t| self.layout(&t, 0, &span))
            {
                Some((stride, _)) => stride,
                None => return poison(span),
            }
        } else {
            1
        };
        let index = self.int_operand(&args[count - 1]);
        let e = Expr {
            kind: ExprKind::Index {
                base: Box::new(base),
                index: Box::new(index),
                stride,
            },
            ty: Ty::Value(Type::Ptr),
            span,
        };
        self.fit(e, want)
    }

    fn size(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 1 {
            self.syntax(span.clone(), "expected `(size TYPE)`");
            return poison(span);
        }
        let Some((size, _)) = self
            .mem_type(&args[0])
            .and_then(|t| self.layout(&t, 0, &span))
        else {
            return poison(span);
        };
        let t = match want {
            Want::Type(t) if t.is_int() => t,
            _ => Type::I64,
        };
        self.int_literal(i128::from(size), &size.to_string(), t, span, want)
    }

    fn addr(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        let Some(name) = args
            .first()
            .and_then(Sexpr::as_name)
            .filter(|_| args.len() == 1)
        else {
            self.syntax(span.clone(), "expected `(addr NAME)`");
            return poison(span);
        };
        let kind = match self.lookup(name, args[0].as_atom().is_some()) {
            Some(Name::Global(id)) => {
                if let Some(symbol) = self.global_symbol(id) {
                    self.reference(&args[0].span, symbol);
                }
                ExprKind::Global(id)
            }
            Some(Name::Func(id)) => {
                let symbol = self.function_info[id].symbol;
                self.reference(&args[0].span, symbol);
                ExprKind::FuncAddr(id)
            }
            _ => {
                self.problem(
                    args[0].span.clone(),
                    "unknown-global",
                    format!("no global or function `{name}` in this module"),
                )
                .args
                .push(("name", name.to_owned()));
                return poison(span);
            }
        };
        let e = Expr {
            kind,
            ty: Ty::Value(Type::Ptr),
            span,
        };
        self.fit(e, want)
    }

    fn global_symbol(&self, id: GlobalId) -> Option<usize> {
        let name = &self.globals[id].name;
        self.symbols
            .iter()
            .position(|s| s.kind == SymbolKind::Global && &s.name == name)
    }

    /// An integer operand of any integer type.
    fn int_operand(&mut self, s: &Sexpr) -> Expr {
        let e = self.expr(
            s,
            if is_flexible(s) {
                Want::Type(Type::I64)
            } else {
                Want::Any
            },
        );
        match e.ty {
            Ty::Value(t) if !t.is_int() => {
                self.problem(
                    e.span.clone(),
                    "type-mismatch",
                    format!("expected an integer, found `{t}`"),
                );
                poison(e.span)
            }
            _ => e,
        }
    }

    fn op_type(&mut self, op: &str, t: Type, span: &Range<usize>) {
        let wants = match op {
            "add" | "sub" | "mul" | "div" | "rem" | "neg" => "numbers",
            "and" | "or" | "xor" | "not" => "integers or `bool`s",
            "shl" | "shr" => "integers",
            _ => "numbers or addresses",
        };
        self.problem(
            span.clone(),
            "op-type",
            format!("`{op}` takes {wants}, not `{t}`"),
        )
        .args
        .extend([("op", op.to_owned()), ("found", t.name().to_owned())]);
    }

    fn binary(&mut self, op: BinOp, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 2 {
            self.syntax(span.clone(), format!("`{}` takes two values", op.name()));
            return poison(span);
        }
        let operand_want = if op.is_comparison() {
            Want::Any
        } else {
            want_value(want)
        };
        let (left, right) = self.pair(&args[0], &args[1], operand_want);
        let ((Ty::Value(t), _) | (_, Ty::Value(t))) = (left.ty, right.ty) else {
            return poison(span);
        };
        let ok = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                t.is_int() || t.is_float()
            }
            BinOp::And | BinOp::Or | BinOp::Xor => t.is_int() || t == Type::Bool,
            BinOp::Shl | BinOp::Shr => t.is_int(),
            BinOp::Eq | BinOp::Ne => true,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                t.is_int() || t.is_float() || t == Type::Ptr
            }
        };
        if !ok {
            self.op_type(op.name(), t, &span);
            return poison(span);
        }
        let ty = if op.is_comparison() { Type::Bool } else { t };
        let e = Expr {
            kind: ExprKind::Binary(op, Box::new(left), Box::new(right)),
            ty: Ty::Value(ty),
            span,
        };
        self.fit(e, want)
    }

    /// Two operands of one type: a bare number takes the other's type.
    fn pair(&mut self, a: &Sexpr, b: &Sexpr, want: Want) -> (Expr, Expr) {
        if let Want::Type(t) = want {
            return (self.expr(a, Want::Type(t)), self.expr(b, Want::Type(t)));
        }
        if is_flexible(a) && !is_flexible(b) {
            let eb = self.expr(b, Want::Any);
            let ea = self.expr(a, eb.ty.value().map_or(Want::Any, Want::Type));
            (ea, eb)
        } else {
            let ea = self.expr(a, Want::Any);
            let eb = self.expr(b, ea.ty.value().map_or(Want::Any, Want::Type));
            (ea, eb)
        }
    }

    fn if_expr(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        let (declared, rest) = match args
            .first()
            .and_then(Sexpr::as_atom)
            .and_then(Type::from_name)
        {
            Some(t) => (Some(t), &args[1..]),
            None => (None, args),
        };
        if !(2..=3).contains(&rest.len()) {
            self.syntax(
                span.clone(),
                "expected `(if CONDITION THEN ELSE)` or `(if CONDITION THEN)`",
            );
            return poison(span);
        }
        let cond = self.expr(&rest[0], Want::Type(Type::Bool));
        let branch_want = match (declared, want) {
            (Some(t), _) => Want::Type(t),
            (None, w) => w,
        };
        let Some(else_part) = rest.get(2) else {
            let then = self.block(std::slice::from_ref(&rest[1]), Want::Nothing, &rest[1].span);
            let e = Expr {
                kind: ExprKind::If {
                    cond: Box::new(cond),
                    then,
                    otherwise: Block::default(),
                },
                ty: Ty::Void,
                span,
            };
            return self.fit(e, want);
        };
        let (then, otherwise) = match branch_want {
            Want::Nothing | Want::Type(_) => (
                self.block(std::slice::from_ref(&rest[1]), branch_want, &rest[1].span),
                self.block(
                    std::slice::from_ref(else_part),
                    branch_want,
                    &else_part.span,
                ),
            ),
            Want::Any => {
                let then = self.block(std::slice::from_ref(&rest[1]), Want::Any, &rest[1].span);
                let else_want = match block_ty(&then) {
                    Ty::Value(t) => Want::Type(t),
                    Ty::Never => Want::Any,
                    Ty::Void => Want::Nothing,
                };
                let otherwise =
                    self.block(std::slice::from_ref(else_part), else_want, &else_part.span);
                (then, otherwise)
            }
        };
        let ty = match (block_ty(&then), block_ty(&otherwise)) {
            (Ty::Never, Ty::Never) => Ty::Never,
            _ if branch_want == Want::Nothing => Ty::Void,
            (Ty::Value(t), _) | (_, Ty::Value(t)) => Ty::Value(t),
            _ => Ty::Void,
        };
        let e = Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then,
                otherwise,
            },
            ty,
            span,
        };
        self.fit(e, want)
    }

    fn field(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        if args.len() != 3 {
            self.syntax(span.clone(), "expected `(field ADDRESS STRUCT FIELD)`");
            return poison(span);
        }
        let base = self.expr(&args[0], Want::Type(Type::Ptr));
        let Some(MemTy::Struct(id)) = self.mem_type(&args[1]) else {
            // `mem_type` reported a name that is no type; report the rest.
            if args[1]
                .as_atom()
                .is_none_or(|a| Type::from_name(a).is_some())
            {
                self.syntax(args[1].span.clone(), "expected the name of a struct");
            }
            return poison(span);
        };
        let field = args[2].as_name().unwrap_or_default();
        let Some(index) = self.structs[id].fields.iter().position(|(n, _)| n == field) else {
            let name = self.structs[id].name.clone();
            self.problem(
                args[2].span.clone(),
                "unknown-field",
                format!("`{name}` has no field `{field}`"),
            );
            return poison(span);
        };
        let LayoutState::Done(layout) = &self.structs[id].state else {
            // The struct has no layout, and a problem says why.
            return poison(span);
        };
        let offset = layout.offsets[index];
        let e = Expr {
            kind: ExprKind::Offset(Box::new(base), offset),
            ty: Ty::Value(Type::Ptr),
            span,
        };
        self.fit(e, want)
    }

    fn call(&mut self, s: &Sexpr, args: &[Sexpr], want: Want) -> Expr {
        let span = s.span.clone();
        let Some(callee) = args.first() else {
            self.syntax(span.clone(), "expected `(call FUNCTION VALUES…)`");
            return poison(span);
        };
        let values = &args[1..];
        let Some(name) = callee.as_name() else {
            self.syntax(callee.span.clone(), "expected the name of a function");
            return poison(span);
        };
        let id = match self.lookup(name, callee.as_atom().is_some()) {
            Some(Name::Func(id)) => id,
            Some(Name::Provide) => {
                self.problem(
                    callee.span.clone(),
                    "call-provided",
                    format!("`{name}` is described here, not imported: add `(import {name} …)` to call it"),
                );
                return poison(span);
            }
            found => {
                let message = if matches!(found, Some(Name::Global(_))) {
                    format!("`{name}` is data, not a function")
                } else {
                    format!("no function `{name}`")
                };
                self.problem(callee.span.clone(), "unknown-function", message)
                    .args
                    .push(("name", name.to_owned()));
                for value in values {
                    let _ = self.expr(value, Want::Any);
                }
                return poison(span);
            }
        };
        let symbol = self.function_info[id].symbol;
        self.reference(&callee.span, symbol);
        let sig = self.functions[id].sig.clone();
        let caller_line = self.function_info[id].caller_line;
        let takes = sig.params.len() - usize::from(caller_line.is_some());
        if values.len() != takes {
            self.problem(
                callee.span.clone(),
                "arity",
                format!(
                    "`{name}` takes {takes} {}, and is given {}",
                    plural(takes, "value"),
                    values.len()
                ),
            )
            .args
            .extend([
                ("name", name.to_owned()),
                ("expected", takes.to_string()),
                ("given", values.len().to_string()),
                (
                    "s",
                    if takes == 1 {
                        String::new()
                    } else {
                        "s".to_owned()
                    },
                ),
            ]);
            for value in values {
                let _ = self.expr(value, Want::Any);
            }
            return poison(span);
        }
        let mut checked = Vec::with_capacity(sig.params.len());
        let mut given = values.iter();
        for (i, &t) in sig.params.iter().enumerate() {
            if caller_line == Some(i) {
                let line = (self.options.line_of)(span.start);
                let line = i128::from(line).min(t.int_range().map_or(0, |(_, hi)| hi));
                checked.push(Expr {
                    kind: ExprKind::Int(int_bits(line, t)),
                    ty: Ty::Value(t),
                    span: span.clone(),
                });
            } else if let Some(value) = given.next() {
                checked.push(self.expr(value, Want::Type(t)));
            }
        }
        let f = &self.functions[id];
        let ty = if f.noreturn {
            Ty::Never
        } else {
            f.sig.ret.map_or(Ty::Void, Ty::Value)
        };
        let e = Expr {
            kind: ExprKind::Call {
                func: id,
                args: checked,
            },
            ty,
            span,
        };
        self.fit(e, want)
    }

    fn atom(&mut self, text: &str, span: &Range<usize>, want: Want) -> Expr {
        let span = span.clone();
        match text {
            "true" | "false" => {
                let e = Expr {
                    kind: ExprKind::Bool(text == "true"),
                    ty: Ty::Value(Type::Bool),
                    span,
                };
                return self.fit(e, want);
            }
            "null" => {
                let e = Expr {
                    kind: ExprKind::Null,
                    ty: Ty::Value(Type::Ptr),
                    span,
                };
                return self.fit(e, want);
            }
            _ => {}
        }
        if looks_numeric(text) {
            return self.number(text, span, want);
        }
        if Type::from_name(text).is_some() || text == "void" {
            self.syntax(span.clone(), format!("`{text}` is a type, not a value"));
            return poison(span);
        }
        self.variable(text, span, want)
    }

    /// The local called `text`.
    fn variable(&mut self, text: &str, span: Range<usize>, want: Want) -> Expr {
        let Some(id) = self.lookup_local(text) else {
            self.unknown_variable(text, &span);
            return poison(span);
        };
        let symbol = self.f.local_symbols[id];
        self.reference(&span, symbol);
        let e = Expr {
            kind: ExprKind::Local(id),
            ty: Ty::Value(self.f.locals[id].ty),
            span,
        };
        self.fit(e, want)
    }

    fn number(&mut self, text: &str, span: Range<usize>, want: Want) -> Expr {
        let float = parse_float(text);
        let int = if float.is_none() {
            parse_int(text)
        } else {
            None
        };
        let target = match want {
            Want::Type(t) => t,
            Want::Any | Want::Nothing => {
                if float.is_some() {
                    Type::F64
                } else {
                    Type::I64
                }
            }
        };
        match (int, float) {
            (Some(value), _) if target.is_int() => {
                self.int_literal(value, text, target, span, want)
            }
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            (Some(value), _) if target.is_float() => Expr {
                // Rounded to the type, so that an `f32` is exact.
                kind: ExprKind::Float(if target == Type::F32 {
                    f64::from(value as f32)
                } else {
                    value as f64
                }),
                ty: Ty::Value(target),
                span,
            },
            (_, Some(value)) if target.is_float() => {
                #[allow(clippy::cast_possible_truncation)]
                let value = if target == Type::F32 {
                    f64::from(value as f32)
                } else {
                    value
                };
                Expr {
                    kind: ExprKind::Float(value),
                    ty: Ty::Value(target),
                    span,
                }
            }
            (None, None) => {
                self.problem(
                    span.clone(),
                    "bad-number",
                    format!("`{text}` is not a number"),
                )
                .args
                .push(("text", text.to_owned()));
                poison(span)
            }
            (Some(_), _) | (_, Some(_)) => {
                let found = if float.is_some() {
                    "a float"
                } else {
                    "an integer"
                };
                self.problem(
                    span.clone(),
                    "type-mismatch",
                    format!("expected `{target}`, found {found}"),
                )
                .args
                .extend([
                    ("expected", target.name().to_owned()),
                    ("found", found.to_owned()),
                ]);
                poison(span)
            }
        }
    }

    fn int_literal(
        &mut self,
        value: i128,
        text: &str,
        t: Type,
        span: Range<usize>,
        want: Want,
    ) -> Expr {
        let (lo, hi) = t.int_range().unwrap_or((0, 0));
        if value < lo || value > hi {
            self.problem(
                span.clone(),
                "number-range",
                format!("`{text}` does not fit in `{t}`, which holds {lo} to {hi}"),
            )
            .args
            .extend([("text", text.to_owned()), ("type", t.name().to_owned())]);
            return poison(span);
        }
        let e = Expr {
            kind: ExprKind::Int(int_bits(value, t)),
            ty: Ty::Value(t),
            span,
        };
        self.fit(e, want)
    }
}

fn part_span(items: &[Sexpr]) -> Range<usize> {
    match (items.first(), items.last()) {
        (Some(a), Some(b)) => a.span.start..b.span.end,
        _ => 0..0,
    }
}

/// What a value context asks of an operand.
fn want_value(want: Want) -> Want {
    match want {
        Want::Nothing => Want::Any,
        other => other,
    }
}

/// The constant `e` comes to, if it is one: negations worked out.
fn fold(e: &Expr, t: Type) -> ExprKind {
    match &e.kind {
        ExprKind::Unary(UnOp::Neg, inner) => match fold(inner, t) {
            ExprKind::Int(bits) => {
                // Two's complement negation, in the type's width.
                let negated = bits.wrapping_neg();
                ExprKind::Int(if t.is_signed() || t.bits() == 64 {
                    let shift = 64 - t.bits();
                    // Sign-extend from the type's width.
                    #[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
                    let extended = (((negated << shift) as i64) >> shift) as u64;
                    extended
                } else {
                    negated & ((1u64 << t.bits()) - 1)
                })
            }
            ExprKind::Float(f) => ExprKind::Float(-f),
            other => other,
        },
        other => other.clone(),
    }
}

/// Whether `s` is a constant a global may start as: a number, `true`,
/// `false`, `null`, or one of those negated, typed or sized.
fn is_constant(s: &Sexpr) -> bool {
    match &s.kind {
        SexprKind::Atom(_) => true,
        SexprKind::Str(_) | SexprKind::Name(_) => false,
        SexprKind::List(items) => match items.first().and_then(Sexpr::as_atom) {
            Some("size") => items.len() == 2,
            Some(head) if head == "neg" || Type::from_name(head).is_some() => {
                items.len() == 2 && is_constant(&items[1])
            }
            _ => false,
        },
    }
}

/// Where an expression that stands in for a refused one is, if the module
/// has one. Such an expression is an `Int` that never gives a value.
fn find_poison(module: &Module) -> Option<Range<usize>> {
    let mut exprs: Vec<&Expr> = Vec::new();
    let mut blocks: Vec<&Block> = module
        .functions
        .iter()
        .filter_map(|f| f.body.as_ref().map(|b| &b.block))
        .collect();
    loop {
        if let Some(e) = exprs.pop() {
            match &e.kind {
                ExprKind::Int(_) if e.ty == Ty::Never => return Some(e.span.clone()),
                ExprKind::Call { args, .. } => exprs.extend(args),
                ExprKind::Unary(_, a)
                | ExprKind::Cast(a)
                | ExprKind::Load(a)
                | ExprKind::Offset(a, _) => exprs.push(a),
                ExprKind::Binary(_, a, b) | ExprKind::And(a, b) | ExprKind::Or(a, b) => {
                    exprs.extend([a.as_ref(), b.as_ref()]);
                }
                ExprKind::Index { base, index, .. } => {
                    exprs.extend([base.as_ref(), index.as_ref()]);
                }
                ExprKind::If {
                    cond,
                    then,
                    otherwise,
                } => {
                    exprs.push(cond);
                    blocks.extend([then, otherwise]);
                }
                ExprKind::Block(b) => blocks.push(b),
                _ => {}
            }
        } else {
            let b = blocks.pop()?;
            exprs.extend(b.value.as_deref());
            for stmt in &b.stmts {
                match stmt {
                    Stmt::Let(_, value) | Stmt::Return(value) => exprs.extend(value),
                    Stmt::Set(_, e) | Stmt::Expr(e) => exprs.push(e),
                    Stmt::Store { addr, value, .. } => exprs.extend([addr, value]),
                    Stmt::While { cond, body } => {
                        exprs.push(cond);
                        blocks.push(body);
                    }
                    Stmt::Break | Stmt::Continue => {}
                }
            }
        }
    }
}

/// Whether an s-expression is a statement form.
fn is_statement(s: &Sexpr) -> bool {
    matches!(
        s.head(),
        Some("let" | "set" | "store" | "while" | "break" | "continue" | "return")
    )
}

fn cast_allowed(from: Type, to: Type) -> bool {
    let number = |t: Type| t.is_int() || t.is_float();
    from == to
        || (number(from) && number(to))
        || (to == Type::Bool && number(from))
        || (from == Type::Bool && number(to))
        || (from == Type::Ptr && matches!(to, Type::I64 | Type::U64))
        || (to == Type::Ptr && matches!(from, Type::I64 | Type::U64))
}

fn stmt_diverges(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Break | Stmt::Continue | Stmt::Return(_) => true,
        Stmt::Expr(e) | Stmt::Set(_, e) => e.ty == Ty::Never,
        Stmt::Let(_, value) => value.as_ref().is_some_and(|e| e.ty == Ty::Never),
        Stmt::Store { addr, value, .. } => addr.ty == Ty::Never || value.ty == Ty::Never,
        Stmt::While { cond, .. } => cond.ty == Ty::Never,
    }
}

/// Whether control never reaches the end of a block.
#[must_use]
pub fn block_diverges(block: &Block) -> bool {
    block.value.as_ref().is_some_and(|v| v.ty == Ty::Never) || block.stmts.iter().any(stmt_diverges)
}

fn block_ty(block: &Block) -> Ty {
    match &block.value {
        Some(v) => v.ty,
        None if block_diverges(block) => Ty::Never,
        None => Ty::Void,
    }
}

impl Checked {
    /// The definition of the name written at byte `at`, if a name is
    /// written there: the symbol of a use, or of a definition.
    #[must_use]
    pub fn symbol_at(&self, at: usize) -> Option<&Symbol> {
        self.references
            .iter()
            .find(|r| r.span.0 <= at && at < r.span.1)
            .map(|r| &self.symbols[r.symbol])
            .or_else(|| {
                self.symbols
                    .iter()
                    .find(|s| !s.builtin && s.span.start <= at && at < s.span.end)
            })
    }

    /// The text form of each function's signature that other languages
    /// may call: `(name, signature)` for every exported function.
    pub fn exports(&self) -> impl Iterator<Item = &Function> {
        self.module
            .functions
            .iter()
            .filter(|f| f.linkage == Linkage::Export)
    }

    /// Every function the module calls from elsewhere.
    pub fn imports(&self) -> impl Iterator<Item = &Function> {
        self.module
            .functions
            .iter()
            .filter(|f| f.linkage == Linkage::Import)
    }
}

/// A signature in the text form, with the function's name:
/// `(f (i64 f64) i64)`.
#[must_use]
pub fn describe(name: &str, sig: &Signature) -> String {
    let params: Vec<&str> = sig.params.iter().map(|t| t.name()).collect();
    format!("({name} ({}) {})", params.join(" "), ret_name(sig.ret))
}
