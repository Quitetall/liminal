//! The LLVM backend: a checked module as LLVM IR text, for `clang`.
//!
//! The text uses opaque pointers and names no data layout: clang sets it
//! from `--target` ([`clang_args`]). How the IR's meaning
//! ([`liminal_ir::checked`]) is kept:
//!
//! - Every parameter and local lives in an `alloca` in the entry block,
//!   which clang's `mem2reg` makes registers. A `let` without a value
//!   stores zero where it stands, so a local declared in a loop starts at
//!   zero each time round. Each stack slot is an `alloca` of the entry
//!   block too, so it is the same memory each time its expression runs.
//! - A `bool` is an `i1` in registers and in calls (with `zeroext` where
//!   the C ABI widens it, as clang writes C's `_Bool`), and a byte in
//!   memory: a store writes 0 or 1, a load reads "not zero".
//! - Control flow becomes labelled blocks. An `if` with a value, `&&` and
//!   `||` join their branches with a `phi`.
//! - Nothing is written after code that never comes back (`return`,
//!   `break`, `continue`, a call of a `noreturn` function, an `if` whose
//!   branches both never come back): its block ends there, with
//!   `unreachable` if nothing else ends it.
//! - Division and remainder trap (`llvm.trap`) on zero and on the smallest
//!   signed value over -1, which LLVM leaves undefined. Shift amounts are
//!   masked to the width. Float to integer casts use the saturating
//!   intrinsics, which give 0 for NaN.
//! - Loads and stores claim no alignment (`align 1`), as an address may be
//!   any byte; LLVM raises it where it can prove more.
//! - Small integers and `bool`s cross calls with the `signext` and
//!   `zeroext` attributes clang gives C's types on the target, so C may
//!   call any function, internal ones through their address too.
//! - A function marked `noreturn` that comes to its end traps.
//! - Exported and imported symbols keep their names. Internal ones keep
//!   theirs unless C or LLVM could have the same name (a C identifier, a
//!   name starting with `.` or `llvm.`): those get a `lim.` prefix, and a
//!   `.N` suffix where two would clash. The entry function is internal,
//!   and a generated C `main` calls it.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use liminal_ir::Type;
use liminal_ir::checked::{
    BinOp, Block, Body, Expr, ExprKind, Function, Global, Linkage, Local, Module, Stmt, Ty, UnOp,
};

use crate::{Arch, Backend, Error, Os, Target};

/// Nesting written on the caller's stack; deeper modules are written on a
/// thread of their own with [`DEEP_STACK`] bytes of stack.
const SHALLOW: usize = 48;

/// The stack of the thread a deeply nested module is written on.
const DEEP_STACK: usize = 64 << 20;

/// `module` as LLVM IR text for `target`.
///
/// # Errors
///
/// [`Error`] if the module holds something this backend cannot write: an
/// entry function beside another symbol named `main`, or a module the
/// checker did not pass.
pub fn text(module: &Module, target: &Target) -> Result<String, Error> {
    if depth(module) > SHALLOW {
        let deep = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("liminal-codegen llvm".to_owned())
                .stack_size(DEEP_STACK)
                .spawn_scoped(scope, || write_module(module, target))
                .ok()
                .map(std::thread::ScopedJoinHandle::join)
        });
        match deep {
            Some(Ok(text)) => return text,
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            // No thread to be had: write it here.
            None => {}
        }
    }
    write_module(module, target)
}

/// The arguments with which `clang` compiles the LLVM IR file `input` for
/// `target` to the object file `output`, optimised unless `debug`.
///
/// The triple is spelled as clang takes it (`riscv64`, not `riscv64gc`,
/// whose extensions are clang's default for Linux). On macOS and Windows
/// clang adds an OS version to the triple, so it never equals the one the
/// module names, and `-Wno-override-module` keeps it from saying so on
/// every compile.
#[must_use]
pub fn clang_args(target: &Target, debug: bool, input: &str, output: &str) -> Vec<String> {
    vec![
        format!("--target={}", clang_triple(target)),
        "-Wno-override-module".to_owned(),
        "-c".to_owned(),
        if debug { "-O0" } else { "-O2" }.to_owned(),
        "-x".to_owned(),
        "ir".to_owned(),
        input.to_owned(),
        "-o".to_owned(),
        output.to_owned(),
    ]
}

/// The target's triple as clang and LLVM spell it.
fn clang_triple(target: &Target) -> String {
    match target.triple.strip_prefix("riscv64gc-") {
        Some(rest) => format!("riscv64-{rest}"),
        None => target.triple.clone(),
    }
}

// ---- types and the C ABI ----

/// A type as LLVM holds it in a register: `bool` is `i1`.
fn reg(t: Type) -> &'static str {
    match t {
        Type::I8 | Type::U8 => "i8",
        Type::I16 | Type::U16 => "i16",
        Type::I32 | Type::U32 => "i32",
        Type::I64 | Type::U64 => "i64",
        Type::F32 => "float",
        Type::F64 => "double",
        Type::Bool => "i1",
        Type::Ptr => "ptr",
    }
}

/// A type as it lies in memory: `bool` is a byte.
fn mem(t: Type) -> &'static str {
    if t == Type::Bool { "i8" } else { reg(t) }
}

/// A type's zero.
fn zero(t: Type) -> &'static str {
    match t {
        Type::F32 | Type::F64 => "0.0",
        Type::Bool => "false",
        Type::Ptr => "null",
        _ => "0",
    }
}

/// How the C ABI of a target passes small values.
#[derive(Debug, Clone, Copy)]
struct Abi {
    arch: Arch,
    os: Os,
}

impl Abi {
    /// The attribute with which C passes and returns a `t`, as clang
    /// writes it for the target: the caller or callee widens it by its
    /// sign, and the other side may rely on that.
    fn ext(self, t: Type) -> Option<&'static str> {
        // System V x86-64 and Apple's ARM64 widen 8- and 16-bit integers
        // to 32 bits; RISC-V widens every integer to 64 bits, 32-bit ones
        // by their sign even when unsigned. AAPCS64 and Windows widen
        // nothing but `bool`, and AAPCS64 not even that.
        let small = matches!(
            (self.arch, self.os),
            (Arch::X86_64, Os::Linux | Os::Macos) | (Arch::Aarch64, Os::Macos) | (Arch::Riscv64, _)
        );
        match t {
            Type::Bool if !(self.arch == Arch::Aarch64 && self.os != Os::Macos) => Some("zeroext"),
            Type::I8 | Type::I16 if small => Some("signext"),
            Type::U8 | Type::U16 if small => Some("zeroext"),
            Type::I32 | Type::U32 if self.arch == Arch::Riscv64 => Some("signext"),
            _ => None,
        }
    }

    /// A parameter's type with its attribute: `i8 signext`.
    fn param(self, t: Type) -> String {
        match self.ext(t) {
            Some(ext) => format!("{} {ext}", reg(t)),
            None => reg(t).to_owned(),
        }
    }

    /// A return type with its attribute: `signext i8`.
    fn ret(self, t: Type) -> String {
        match self.ext(t) {
            Some(ext) => format!("{ext} {}", reg(t)),
            None => reg(t).to_owned(),
        }
    }
}

// ---- literals and names ----

/// An integer of type `t` from its bits, as LLVM reads it: signed decimal.
fn int_lit(bits: u64, t: Type) -> String {
    let shift = 64 - t.bits().min(64);
    ((bits << shift).cast_signed() >> shift).to_string()
}

/// A float of type `t`, as the bits of the double LLVM writes it as.
fn float_lit(value: f64, t: Type) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let value = if t == Type::F32 {
        // LLVM takes an f32 only as a double it holds exactly.
        f64::from(value as f32)
    } else {
        value
    };
    format!("0x{:016X}", value.to_bits())
}

/// Bytes as the inside of an LLVM string: printable ASCII but `"` and `\`
/// as is, the rest as `\XX`.
fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (b == b' ' || b.is_ascii_graphic()) && b != b'"' && b != b'\\' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "\\{b:02X}");
        }
    }
    out
}

/// `@name`, quoted if LLVM needs it.
fn global_ref(name: &str) -> String {
    let plain = !name.is_empty()
        && name.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphabetic()
                || matches!(b, b'-' | b'$' | b'.' | b'_')
                || (i > 0 && b.is_ascii_digit())
        });
    if plain {
        format!("@{name}")
    } else {
        format!("@\"{}\"", escape(name.as_bytes()))
    }
}

/// Whether `name` is a C identifier.
fn is_c_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The LLVM name of every function, global and string of a module.
#[derive(Debug)]
struct Names {
    functions: Vec<String>,
    globals: Vec<String>,
    strings: Vec<String>,
}

impl Names {
    fn new(module: &Module) -> Result<Self, Error> {
        let symbol = |linkage: Linkage| matches!(linkage, Linkage::Export | Linkage::Import);
        let mut taken: BTreeSet<String> = module
            .functions
            .iter()
            .filter(|f| symbol(f.linkage))
            .map(|f| f.name.clone())
            .chain(
                module
                    .globals
                    .iter()
                    .filter(|g| symbol(g.linkage))
                    .map(|g| g.name.clone()),
            )
            .collect();
        if let Some(entry) = module.entry()
            && !taken.insert("main".to_owned())
        {
            return Err(Error::Unsupported(format!(
                "`{}` starts the program, so its C `main` is generated: no function or global may be the symbol `main` too",
                entry.name
            )));
        }
        let mut local = |name: &str| -> String {
            let name = name.replace('\0', "?");
            let base = if name.is_empty()
                || is_c_ident(&name)
                || name.starts_with('.')
                || name.starts_with("llvm.")
            {
                format!("lim.{name}")
            } else {
                name
            };
            let mut candidate = base.clone();
            let mut n = 0;
            while !taken.insert(candidate.clone()) {
                n += 1;
                candidate = format!("{base}.{n}");
            }
            global_ref(&candidate)
        };
        let functions = module
            .functions
            .iter()
            .map(|f| {
                if symbol(f.linkage) {
                    global_ref(&f.name)
                } else {
                    local(&f.name)
                }
            })
            .collect();
        let globals = module
            .globals
            .iter()
            .map(|g| {
                if symbol(g.linkage) {
                    global_ref(&g.name)
                } else {
                    local(&g.name)
                }
            })
            .collect();
        // No other name starts with `.`.
        let strings = (0..module.strings.len())
            .map(|i| format!("@.str.{i}"))
            .collect();
        Ok(Self {
            functions,
            globals,
            strings,
        })
    }
}

// ---- the module ----

fn write_module(module: &Module, target: &Target) -> Result<String, Error> {
    let names = Names::new(module)?;
    let abi = Abi {
        arch: target.arch,
        os: target.os,
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "source_filename = \"{}\"",
        escape(module.name.as_bytes())
    );
    let _ = writeln!(out, "target triple = \"{}\"", clang_triple(target));
    if !module.strings.is_empty() {
        out.push('\n');
    }
    for (bytes, name) in module.strings.iter().zip(&names.strings) {
        let _ = writeln!(
            out,
            "{name} = private unnamed_addr constant [{} x i8] c\"{}\", align 1",
            bytes.len(),
            escape(bytes)
        );
    }
    if !module.globals.is_empty() {
        out.push('\n');
    }
    for (g, name) in module.globals.iter().zip(&names.globals) {
        write_global(&mut out, g, name);
    }
    let mut intrinsics = BTreeSet::new();
    for (id, f) in module.functions.iter().enumerate() {
        out.push('\n');
        let name = &names.functions[id];
        match (&f.body, f.linkage) {
            (_, Linkage::Import) => {
                let params: Vec<String> = f.sig.params.iter().map(|&t| abi.param(t)).collect();
                let _ = writeln!(
                    out,
                    "declare {} {name}({}){}",
                    f.sig.ret.map_or_else(|| "void".to_owned(), |t| abi.ret(t)),
                    params.join(", "),
                    if f.noreturn { " noreturn" } else { "" }
                );
            }
            (Some(body), _) => {
                let writer = FnWriter::new(module, &names, abi, &mut intrinsics, f, body);
                out.push_str(
                    &writer
                        .function(name, body)
                        .map_err(|message| Error::Backend {
                            backend: Backend::Llvm,
                            module: module.name.clone(),
                            message: format!("in `{}`: {message}", f.name),
                        })?,
                );
            }
            (None, _) => {
                return Err(Error::Backend {
                    backend: Backend::Llvm,
                    module: module.name.clone(),
                    message: format!("`{}` is defined here but has no code", f.name),
                });
            }
        }
    }
    write_main(&mut out, module, &names, abi)?;
    if !intrinsics.is_empty() {
        out.push('\n');
    }
    for declaration in &intrinsics {
        let _ = writeln!(out, "{declaration}");
    }
    Ok(out)
}

/// A global: defined with its first contents, or declared.
fn write_global(out: &mut String, g: &Global, name: &str) {
    let kind = if g.mutable { "global" } else { "constant" };
    let align = g.align.max(1);
    if g.linkage == Linkage::Import {
        let _ = writeln!(
            out,
            "{name} = external {kind} [{} x i8], align {align}",
            g.size
        );
        return;
    }
    let linkage = if g.linkage == Linkage::Export {
        ""
    } else {
        "internal "
    };
    // The bytes the init gives, without the zeros that end it.
    let size = usize::try_from(g.size).unwrap_or(usize::MAX);
    let init = g.init.as_deref().unwrap_or_default();
    let init = &init[..init.len().min(size)];
    let given = init.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let init = &init[..given];
    let rest = g.size - given as u64;
    let value = if init.is_empty() {
        format!("[{} x i8] zeroinitializer", g.size)
    } else if rest == 0 {
        format!("[{given} x i8] c\"{}\"", escape(init))
    } else {
        format!(
            "<{{ [{given} x i8], [{rest} x i8] }}> <{{ [{given} x i8] c\"{}\", [{rest} x i8] zeroinitializer }}>",
            escape(init)
        )
    };
    let _ = writeln!(out, "{name} = {linkage}{kind} {value}, align {align}");
}

/// The C `main` that calls the entry function and returns its value as
/// the exit status.
fn write_main(out: &mut String, module: &Module, names: &Names, abi: Abi) -> Result<(), Error> {
    let Some(id) = module
        .functions
        .iter()
        .position(|f| f.linkage == Linkage::Entry)
    else {
        return Ok(());
    };
    let f = &module.functions[id];
    if !f.sig.params.is_empty() {
        return Err(Error::Unsupported(format!(
            "`{}` starts the program, so it takes no parameters",
            f.name
        )));
    }
    let callee = &names.functions[id];
    out.push_str("\ndefine i32 @main(i32 %argc, ptr %argv) {\nentry:\n");
    let status = match f.sig.ret {
        None => {
            let _ = writeln!(out, "  call void {callee}()");
            "0".to_owned()
        }
        Some(t) => {
            let _ = writeln!(out, "  %value = call {} {callee}()", abi.ret(t));
            let cast = match t {
                Type::I32 | Type::U32 => None,
                Type::I64 | Type::U64 => Some("trunc"),
                Type::I8 | Type::I16 => Some("sext"),
                Type::U8 | Type::U16 | Type::Bool => Some("zext"),
                Type::F32 | Type::F64 | Type::Ptr => {
                    return Err(Error::Unsupported(format!(
                        "`{}` starts the program, so it gives an integer or nothing, not `{t}`",
                        f.name
                    )));
                }
            };
            match cast {
                Some(cast) => {
                    let _ = writeln!(out, "  %status = {cast} {} %value to i32", reg(t));
                    "%status".to_owned()
                }
                None => "%value".to_owned(),
            }
        }
    };
    if f.noreturn {
        out.push_str("  unreachable\n}\n");
    } else {
        let _ = writeln!(out, "  ret i32 {status}\n}}");
    }
    Ok(())
}

// ---- functions ----

/// Writes one function. Values are named `%tN`, parameters `%aN`, the
/// `alloca` of local N `%lN` and of slot N `%sN`.
struct FnWriter<'a> {
    module: &'a Module,
    names: &'a Names,
    abi: Abi,
    intrinsics: &'a mut BTreeSet<String>,
    locals: &'a [Local],
    /// How many of the locals are parameters.
    params: usize,
    ret: Option<Type>,
    noreturn: bool,
    linkage: Linkage,
    /// The code after the entry block's `alloca`s.
    code: String,
    temps: usize,
    labels: usize,
    /// The label of the block being written.
    block: String,
    /// Whether the block being written has ended: code written now could
    /// never run, and is not written.
    dead: bool,
    /// The labels `continue` and `break` go to, innermost last.
    loops: Vec<(String, String)>,
    /// Whether some code goes to the block that traps.
    trap: bool,
    /// What was wrong with the function, if the checker let something
    /// through that this backend cannot write.
    problem: Option<String>,
}

impl<'a> FnWriter<'a> {
    fn new(
        module: &'a Module,
        names: &'a Names,
        abi: Abi,
        intrinsics: &'a mut BTreeSet<String>,
        f: &Function,
        body: &'a Body,
    ) -> Self {
        Self {
            module,
            names,
            abi,
            intrinsics,
            locals: &body.locals,
            params: f.sig.params.len().min(body.locals.len()),
            ret: f.sig.ret,
            noreturn: f.noreturn,
            linkage: f.linkage,
            code: String::new(),
            temps: 0,
            labels: 0,
            block: "entry".to_owned(),
            dead: false,
            loops: Vec::new(),
            trap: false,
            problem: None,
        }
    }

    /// The whole definition of the function named `name`.
    fn function(mut self, name: &str, body: &Body) -> Result<String, String> {
        if let Some(value) = self.block(&body.block) {
            self.ret(Some(value));
        }
        if let Some(problem) = self.problem {
            return Err(problem);
        }
        let mut out = String::new();
        let linkage = if self.linkage == Linkage::Export {
            ""
        } else {
            "internal "
        };
        let ret = self
            .ret
            .map_or_else(|| "void".to_owned(), |t| self.abi.ret(t));
        let params: Vec<String> = self.locals[..self.params]
            .iter()
            .enumerate()
            .map(|(i, l)| format!("{} %a{i}", self.abi.param(l.ty)))
            .collect();
        let _ = writeln!(
            out,
            "define {linkage}{ret} {name}({}){} {{\nentry:",
            params.join(", "),
            if self.noreturn { " noreturn" } else { "" }
        );
        for (i, l) in self.locals.iter().enumerate() {
            let _ = writeln!(out, "  %l{i} = alloca {}, align {}", reg(l.ty), l.ty.size());
        }
        for (i, slot) in body.slots.iter().enumerate() {
            let _ = writeln!(
                out,
                "  %s{i} = alloca [{} x i8], align {}",
                slot.size,
                slot.align.max(1)
            );
        }
        for (i, l) in self.locals[..self.params].iter().enumerate() {
            let _ = writeln!(
                out,
                "  store {} %a{i}, ptr %l{i}, align {}",
                reg(l.ty),
                l.ty.size()
            );
        }
        out.push_str(&self.code);
        if self.trap {
            self.intrinsics
                .insert("declare void @llvm.trap()".to_owned());
            out.push_str("trap:\n  call void @llvm.trap()\n  unreachable\n");
        }
        out.push_str("}\n");
        Ok(out)
    }

    // ---- writing ----

    /// Write an instruction that gives no value.
    fn emit(&mut self, args: fmt::Arguments<'_>) {
        if !self.dead {
            let _ = writeln!(self.code, "  {args}");
        }
    }

    /// Write an instruction and give the name of its value.
    fn value(&mut self, args: fmt::Arguments<'_>) -> String {
        self.temps += 1;
        let name = format!("%t{}", self.temps);
        if !self.dead {
            let _ = writeln!(self.code, "  {name} = {args}");
        }
        name
    }

    /// End the block with a terminator.
    fn end(&mut self, args: fmt::Arguments<'_>) {
        self.emit(args);
        self.dead = true;
    }

    fn unreachable(&mut self) {
        self.end(format_args!("unreachable"));
    }

    /// End the block by going to the block that traps.
    fn trap(&mut self) {
        if !self.dead {
            self.trap = true;
        }
        self.end(format_args!("br label %trap"));
    }

    /// A fresh number for a group of labels.
    fn next_label(&mut self) -> usize {
        self.labels += 1;
        self.labels
    }

    /// Start writing the block `label`.
    fn start(&mut self, label: &str) {
        if !self.dead {
            // Every path here ends its block first; should one not, fall
            // through rather than write a block without an end.
            self.end(format_args!("br label %{label}"));
        }
        let _ = writeln!(self.code, "{label}:");
        label.clone_into(&mut self.block);
        self.dead = false;
    }

    fn fail(&mut self, problem: &str) {
        self.problem.get_or_insert_with(|| problem.to_owned());
    }

    // ---- statements ----

    /// A block's statements, then its value: `None` when control does not
    /// reach its end, an empty string when it gives no value.
    fn block(&mut self, block: &Block) -> Option<String> {
        for stmt in &block.stmts {
            self.stmt(stmt);
            if self.dead {
                return None;
            }
        }
        match &block.value {
            Some(value) => self.expr(value),
            None => Some(String::new()),
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let(id, None) => {
                let Some(t) = self.locals.get(*id).map(|l| l.ty) else {
                    return self.fail("a local that is not there");
                };
                self.emit(format_args!(
                    "store {} {}, ptr %l{id}, align {}",
                    reg(t),
                    zero(t),
                    t.size()
                ));
            }
            Stmt::Let(id, Some(value)) | Stmt::Set(id, value) => {
                let Some(v) = self.expr(value) else { return };
                let Some(t) = self.locals.get(*id).map(|l| l.ty) else {
                    return self.fail("a local that is not there");
                };
                self.emit(format_args!(
                    "store {} {v}, ptr %l{id}, align {}",
                    reg(t),
                    t.size()
                ));
            }
            Stmt::Store { ty, addr, value } => {
                let Some(p) = self.expr(addr) else { return };
                let Some(v) = self.expr(value) else { return };
                let v = if *ty == Type::Bool {
                    self.value(format_args!("zext i1 {v} to i8"))
                } else {
                    v
                };
                self.emit(format_args!("store {} {v}, ptr {p}, align 1", mem(*ty)));
            }
            Stmt::While { cond, body } => self.while_loop(cond, body),
            Stmt::Break | Stmt::Continue => {
                let Some((head, exit)) = self.loops.last() else {
                    self.fail("`break` or `continue` outside a loop");
                    return self.unreachable();
                };
                let to = if matches!(stmt, Stmt::Break) {
                    exit
                } else {
                    head
                };
                let to = to.clone();
                self.end(format_args!("br label %{to}"));
            }
            Stmt::Return(value) => {
                let value = match value {
                    Some(e) => match self.expr(e) {
                        Some(v) => Some(v),
                        None => return,
                    },
                    None => None,
                };
                self.ret(value);
            }
            Stmt::Expr(e) => {
                let _ = self.expr(e);
            }
        }
    }

    /// Leave the function with `value`, if it gives one.
    fn ret(&mut self, value: Option<String>) {
        if self.noreturn {
            // It promised never to come back, and callers rely on that.
            return self.trap();
        }
        match (self.ret, value) {
            (None, _) => self.end(format_args!("ret void")),
            (Some(t), Some(v)) if !v.is_empty() => self.end(format_args!("ret {} {v}", reg(t))),
            (Some(_), _) => {
                self.fail("the function ends without its value");
                self.unreachable();
            }
        }
    }

    fn while_loop(&mut self, cond: &Expr, body: &Block) {
        let n = self.next_label();
        let (head, inside, exit) = (format!("loop{n}"), format!("body{n}"), format!("done{n}"));
        self.end(format_args!("br label %{head}"));
        self.start(&head);
        let Some(c) = self.expr(cond) else {
            // The condition never comes back, so neither does the loop.
            return;
        };
        self.end(format_args!("br i1 {c}, label %{inside}, label %{exit}"));
        self.start(&inside);
        self.loops.push((head.clone(), exit.clone()));
        if self.block(body).is_some() {
            self.end(format_args!("br label %{head}"));
        }
        self.loops.pop();
        self.dead = true;
        self.start(&exit);
    }

    // ---- expressions ----

    /// An expression's value: `None` when control does not come back from
    /// it, an empty string when it gives no value.
    fn expr(&mut self, e: &Expr) -> Option<String> {
        let v = self.eval(e);
        if !self.dead {
            if v.is_none() && e.ty != Ty::Never {
                self.fail("an expression without a value");
            }
            if v.is_none() || e.ty == Ty::Never {
                self.unreachable();
            }
        }
        if self.dead { None } else { v }
    }

    fn eval(&mut self, expr: &Expr) -> Option<String> {
        let names = self.names;
        let ty = expr.ty.value();
        match &expr.kind {
            ExprKind::Int(bits) => Some(int_lit(*bits, ty?)),
            ExprKind::Float(f) => Some(float_lit(*f, ty?)),
            ExprKind::Bool(b) => Some(b.to_string()),
            ExprKind::Null => Some("null".to_owned()),
            ExprKind::Str(id) => names.strings.get(*id).cloned(),
            ExprKind::Local(id) => {
                let t = self.locals.get(*id)?.ty;
                Some(self.value(format_args!(
                    "load {}, ptr %l{id}, align {}",
                    reg(t),
                    t.size()
                )))
            }
            ExprKind::Global(id) => names.globals.get(*id).cloned(),
            ExprKind::FuncAddr(id) => names.functions.get(*id).cloned(),
            ExprKind::Call { func, args } => self.call(*func, args),
            ExprKind::Unary(op, a) => {
                let t = a.ty.value()?;
                let v = self.expr(a)?;
                Some(self.unary(*op, t, &v))
            }
            ExprKind::Binary(op, left, right) => {
                let t = left.ty.value().or(right.ty.value())?;
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                Some(self.binary(*op, t, &l, &r))
            }
            ExprKind::And(a, b) => self.logic(a, b, true),
            ExprKind::Or(a, b) => self.logic(a, b, false),
            ExprKind::Cast(a) => {
                let v = self.expr(a)?;
                Some(self.cast(&v, a.ty.value()?, ty?))
            }
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => self.branch(cond, then, otherwise, ty),
            ExprKind::Block(b) => self.block(b),
            ExprKind::Load(a) => {
                let p = self.expr(a)?;
                let t = ty?;
                let v = self.value(format_args!("load {}, ptr {p}, align 1", mem(t)));
                Some(if t == Type::Bool {
                    self.value(format_args!("icmp ne i8 {v}, 0"))
                } else {
                    v
                })
            }
            ExprKind::Slot(id) => Some(format!("%s{id}")),
            ExprKind::Offset(a, n) => {
                let p = self.expr(a)?;
                Some(self.offset(&p, *n))
            }
            ExprKind::Index {
                base,
                index,
                stride,
            } => {
                let p = self.expr(base)?;
                let i = self.expr(index)?;
                let it = index.ty.value()?;
                let wide = if it.bits() == 64 && it != Type::Bool {
                    i
                } else {
                    let ext = if it.is_signed() { "sext" } else { "zext" };
                    self.value(format_args!("{ext} {} {i} to i64", reg(it)))
                };
                let bytes = if *stride == 1 {
                    wide
                } else {
                    self.value(format_args!("mul i64 {wide}, {}", stride.cast_signed()))
                };
                Some(self.value(format_args!("getelementptr i8, ptr {p}, i64 {bytes}")))
            }
        }
    }

    fn offset(&mut self, p: &str, n: u64) -> String {
        if n == 0 {
            p.to_owned()
        } else {
            self.value(format_args!(
                "getelementptr i8, ptr {p}, i64 {}",
                n.cast_signed()
            ))
        }
    }

    fn call(&mut self, id: usize, args: &[Expr]) -> Option<String> {
        let module = self.module;
        let names = self.names;
        let f = module.functions.get(id)?;
        let mut list = Vec::with_capacity(args.len());
        for (arg, &t) in args.iter().zip(&f.sig.params) {
            let v = self.expr(arg)?;
            list.push(format!("{} {v}", self.abi.param(t)));
        }
        let callee = &names.functions[id];
        let list = list.join(", ");
        let value = if let Some(t) = f.sig.ret {
            self.value(format_args!("call {} {callee}({list})", self.abi.ret(t)))
        } else {
            self.emit(format_args!("call void {callee}({list})"));
            String::new()
        };
        if f.noreturn {
            self.unreachable();
            return None;
        }
        Some(value)
    }

    fn unary(&mut self, op: UnOp, t: Type, v: &str) -> String {
        let ty = reg(t);
        match op {
            UnOp::Neg if t.is_float() => self.value(format_args!("fneg {ty} {v}")),
            UnOp::Neg => self.value(format_args!("sub {ty} 0, {v}")),
            UnOp::Not if t == Type::Bool => self.value(format_args!("xor i1 {v}, true")),
            UnOp::Not => self.value(format_args!("xor {ty} {v}, -1")),
        }
    }

    fn binary(&mut self, op: BinOp, t: Type, l: &str, r: &str) -> String {
        let ty = reg(t);
        let float = t.is_float();
        let inst = match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                return self.compare(op, t, l, r);
            }
            BinOp::Add if float => "fadd",
            BinOp::Sub if float => "fsub",
            BinOp::Mul if float => "fmul",
            BinOp::Div if float => "fdiv",
            BinOp::Rem if float => "frem",
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::Div | BinOp::Rem => return self.divide(op, t, l, r),
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Xor => "xor",
            BinOp::Shl | BinOp::Shr => {
                // A shift by n shifts by n modulo the width.
                let mask = i64::from(t.bits() - 1);
                let amount = match r.parse::<i64>() {
                    Ok(n) => (n & mask).to_string(),
                    Err(_) => self.value(format_args!("and {ty} {r}, {mask}")),
                };
                let inst = match op {
                    BinOp::Shl => "shl",
                    _ if t.is_signed() => "ashr",
                    _ => "lshr",
                };
                return self.value(format_args!("{inst} {ty} {l}, {amount}"));
            }
        };
        self.value(format_args!("{inst} {ty} {l}, {r}"))
    }

    /// Integer division or remainder, which traps where LLVM's would be
    /// undefined.
    fn divide(&mut self, op: BinOp, t: Type, l: &str, r: &str) -> String {
        let ty = reg(t);
        let signed = t.is_signed();
        let min = i64::MIN >> (64 - t.bits());
        // A divisor written as a number needs only the checks it can fail.
        let bad = match r.parse::<i64>() {
            Ok(0) => {
                self.trap();
                None
            }
            Ok(-1) if signed => Some(self.value(format_args!("icmp eq {ty} {l}, {min}"))),
            Ok(_) => None,
            Err(_) => {
                let by_zero = self.value(format_args!("icmp eq {ty} {r}, 0"));
                Some(if signed {
                    let is_min = self.value(format_args!("icmp eq {ty} {l}, {min}"));
                    let minus_one = self.value(format_args!("icmp eq {ty} {r}, -1"));
                    let overflow = self.value(format_args!("and i1 {is_min}, {minus_one}"));
                    self.value(format_args!("or i1 {by_zero}, {overflow}"))
                } else {
                    by_zero
                })
            }
        };
        if let Some(bad) = bad {
            let ok = format!("ok{}", self.next_label());
            if !self.dead {
                self.trap = true;
            }
            self.end(format_args!("br i1 {bad}, label %trap, label %{ok}"));
            self.start(&ok);
        }
        let inst = match (op, signed) {
            (BinOp::Div, true) => "sdiv",
            (BinOp::Div, false) => "udiv",
            (_, true) => "srem",
            (_, false) => "urem",
        };
        self.value(format_args!("{inst} {ty} {l}, {r}"))
    }

    fn compare(&mut self, op: BinOp, t: Type, l: &str, r: &str) -> String {
        let ty = reg(t);
        if t.is_float() {
            // Ordered, but `ne`, which is true when either side is NaN.
            let pred = match op {
                BinOp::Eq => "oeq",
                BinOp::Ne => "une",
                BinOp::Lt => "olt",
                BinOp::Le => "ole",
                BinOp::Gt => "ogt",
                _ => "oge",
            };
            return self.value(format_args!("fcmp {pred} {ty} {l}, {r}"));
        }
        let signed = t.is_signed();
        let pred = match op {
            BinOp::Eq => "eq",
            BinOp::Ne => "ne",
            BinOp::Lt if signed => "slt",
            BinOp::Lt => "ult",
            BinOp::Le if signed => "sle",
            BinOp::Le => "ule",
            BinOp::Gt if signed => "sgt",
            BinOp::Gt => "ugt",
            _ if signed => "sge",
            _ => "uge",
        };
        self.value(format_args!("icmp {pred} {ty} {l}, {r}"))
    }

    fn cast(&mut self, v: &str, from: Type, to: Type) -> String {
        if from == to {
            return v.to_owned();
        }
        let (f, t) = (reg(from), reg(to));
        if to == Type::Bool {
            // Not zero; a NaN is not zero.
            return if from.is_float() {
                self.value(format_args!("fcmp une {f} {v}, 0.0"))
            } else {
                self.value(format_args!("icmp ne {f} {v}, {}", zero(from)))
            };
        }
        if from == Type::Bool {
            let inst = if to.is_float() { "uitofp" } else { "zext" };
            return self.value(format_args!("{inst} i1 {v} to {t}"));
        }
        match (from.is_float(), to.is_float()) {
            (true, true) => {
                let inst = if to.bits() > from.bits() {
                    "fpext"
                } else {
                    "fptrunc"
                };
                self.value(format_args!("{inst} {f} {v} to {t}"))
            }
            (true, false) => {
                // Toward zero, saturating, NaN giving 0.
                let sat = if to.is_signed() { "fptosi" } else { "fptoui" };
                let fsuffix = if from == Type::F32 { "f32" } else { "f64" };
                let name = format!("llvm.{sat}.sat.{t}.{fsuffix}");
                self.intrinsics.insert(format!("declare {t} @{name}({f})"));
                self.value(format_args!("call {t} @{name}({f} {v})"))
            }
            (false, true) => {
                let inst = if from.is_signed() { "sitofp" } else { "uitofp" };
                self.value(format_args!("{inst} {f} {v} to {t}"))
            }
            (false, false) => {
                if from == Type::Ptr {
                    self.value(format_args!("ptrtoint ptr {v} to {t}"))
                } else if to == Type::Ptr {
                    self.value(format_args!("inttoptr {f} {v} to ptr"))
                } else if from.bits() > to.bits() {
                    self.value(format_args!("trunc {f} {v} to {t}"))
                } else if from.bits() < to.bits() {
                    let inst = if from.is_signed() { "sext" } else { "zext" };
                    self.value(format_args!("{inst} {f} {v} to {t}"))
                } else {
                    v.to_owned()
                }
            }
        }
    }

    /// `&&` (`and`) or `||`: the right side only when the left does not
    /// decide.
    fn logic(&mut self, a: &Expr, b: &Expr, and: bool) -> Option<String> {
        let l = self.expr(a)?;
        let n = self.next_label();
        let (right, join) = (format!("rhs{n}"), format!("end{n}"));
        let from = self.block.clone();
        if and {
            self.end(format_args!("br i1 {l}, label %{right}, label %{join}"));
        } else {
            self.end(format_args!("br i1 {l}, label %{join}, label %{right}"));
        }
        let short = if and { "false" } else { "true" };
        let mut incoming = vec![(short.to_owned(), from)];
        self.start(&right);
        if let Some(r) = self.expr(b) {
            incoming.push((r, self.block.clone()));
            self.end(format_args!("br label %{join}"));
        }
        self.start(&join);
        Some(self.phi(Type::Bool, &incoming))
    }

    /// `if`: `then` or `otherwise`, joined with the value of the one that
    /// ran when `ty` is a value.
    fn branch(
        &mut self,
        cond: &Expr,
        then: &Block,
        otherwise: &Block,
        ty: Option<Type>,
    ) -> Option<String> {
        let c = self.expr(cond)?;
        let n = self.next_label();
        let (yes, no, join) = (format!("then{n}"), format!("else{n}"), format!("join{n}"));
        self.end(format_args!("br i1 {c}, label %{yes}, label %{no}"));
        let mut incoming = Vec::new();
        for (label, block) in [(&yes, then), (&no, otherwise)] {
            self.start(label);
            if let Some(v) = self.block(block) {
                incoming.push((v, self.block.clone()));
                self.end(format_args!("br label %{join}"));
            }
        }
        if incoming.is_empty() {
            // Neither branch comes back.
            return None;
        }
        self.start(&join);
        match ty {
            Some(t) => Some(self.phi(t, &incoming)),
            None => Some(String::new()),
        }
    }

    fn phi(&mut self, t: Type, incoming: &[(String, String)]) -> String {
        let list: Vec<String> = incoming
            .iter()
            .map(|(v, block)| {
                let v = if v.is_empty() { "poison" } else { v };
                format!("[ {v}, %{block} ]")
            })
            .collect();
        self.value(format_args!("phi {} {}", reg(t), list.join(", ")))
    }
}

/// How deep the expressions and blocks of a module nest, found without
/// recursion.
fn depth(module: &Module) -> usize {
    let mut deepest = 0;
    let mut exprs: Vec<(&Expr, usize)> = Vec::new();
    let mut blocks: Vec<(&Block, usize)> = module
        .functions
        .iter()
        .filter_map(|f| f.body.as_ref().map(|b| (&b.block, 1)))
        .collect();
    loop {
        if let Some((e, d)) = exprs.pop() {
            deepest = deepest.max(d);
            let d = d + 1;
            match &e.kind {
                ExprKind::Call { args, .. } => exprs.extend(args.iter().map(|a| (a, d))),
                ExprKind::Unary(_, a)
                | ExprKind::Cast(a)
                | ExprKind::Load(a)
                | ExprKind::Offset(a, _) => exprs.push((a, d)),
                ExprKind::Binary(_, a, b)
                | ExprKind::And(a, b)
                | ExprKind::Or(a, b)
                | ExprKind::Index {
                    base: a, index: b, ..
                } => exprs.extend([(&**a, d), (&**b, d)]),
                ExprKind::If {
                    cond,
                    then,
                    otherwise,
                } => {
                    exprs.push((cond, d));
                    blocks.extend([(then, d), (otherwise, d)]);
                }
                ExprKind::Block(b) => blocks.push((b, d)),
                _ => {}
            }
        } else if let Some((b, d)) = blocks.pop() {
            deepest = deepest.max(d);
            let d = d + 1;
            exprs.extend(b.value.as_deref().map(|v| (v, d)));
            for stmt in &b.stmts {
                match stmt {
                    Stmt::Let(_, value) | Stmt::Return(value) => {
                        exprs.extend(value.iter().map(|v| (v, d)));
                    }
                    Stmt::Set(_, e) | Stmt::Expr(e) => exprs.push((e, d)),
                    Stmt::Store { addr, value, .. } => exprs.extend([(addr, d), (value, d)]),
                    Stmt::While { cond, body } => {
                        exprs.push((cond, d));
                        blocks.push((body, d));
                    }
                    Stmt::Break | Stmt::Continue => {}
                }
            }
        } else {
            return deepest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(text: &str) -> Module {
        let checked = liminal_ir::check_text(text, "test");
        assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
        checked.module
    }

    fn linux() -> Target {
        Target::parse("x86_64-unknown-linux-gnu").unwrap()
    }

    fn ll(text: &str) -> String {
        super::text(&module(text), &linux()).unwrap()
    }

    #[test]
    fn a_tiny_function() {
        assert_eq!(
            ll("(func add export ((a i64) (b i64)) i64 (add a b))"),
            "source_filename = \"test\"
target triple = \"x86_64-unknown-linux-gnu\"

define i64 @add(i64 %a0, i64 %a1) {
entry:
  %l0 = alloca i64, align 8
  %l1 = alloca i64, align 8
  store i64 %a0, ptr %l0, align 8
  store i64 %a1, ptr %l1, align 8
  %t1 = load i64, ptr %l0, align 8
  %t2 = load i64, ptr %l1, align 8
  %t3 = add i64 %t1, %t2
  ret i64 %t3
}
"
        );
    }

    #[test]
    fn small_values_cross_calls_as_c_passes_them() {
        let m = module("(func f export ((a i8) (b u16) (c u32) (d bool)) u8 (cast u8 a))");
        let header = |triple: &str| {
            text(&m, &Target::parse(triple).unwrap())
                .unwrap()
                .lines()
                .find(|l| l.starts_with("define"))
                .unwrap()
                .to_owned()
        };
        let widened =
            "define zeroext i8 @f(i8 signext %a0, i16 zeroext %a1, i32 %a2, i1 zeroext %a3) {";
        assert_eq!(header("x86_64-unknown-linux-gnu"), widened);
        assert_eq!(header("x86_64-apple-darwin"), widened);
        assert_eq!(header("aarch64-apple-darwin"), widened);
        assert_eq!(
            header("riscv64gc-unknown-linux-gnu"),
            "define zeroext i8 @f(i8 signext %a0, i16 zeroext %a1, i32 signext %a2, i1 zeroext %a3) {"
        );
        assert_eq!(
            header("aarch64-unknown-linux-gnu"),
            "define i8 @f(i8 %a0, i16 %a1, i32 %a2, i1 %a3) {"
        );
        assert_eq!(
            header("x86_64-pc-windows-msvc"),
            "define i8 @f(i8 %a0, i16 %a1, i32 %a2, i1 zeroext %a3) {"
        );
    }

    #[test]
    fn internal_names_never_meet_symbols() {
        // A runtime may import `write` while the file defines its own
        // `write`; the text form cannot say so, so rename after checking.
        let mut m = module(
            "(import write ((fd i32) (p ptr) (n u64)) i64)
             (func my_write ((x i64)) i64 x)
             (func main entry () i64 (call write 1 null 0) (call my_write 2))",
        );
        m.functions[1].name = "write".to_owned();
        let out = text(&m, &linux()).unwrap();
        for line in [
            "declare i64 @write(i32, ptr, i64)",
            "define internal i64 @lim.write(i64 %a0) {",
            "call i64 @write(i32 1, ptr null, i64 0)",
            "call i64 @lim.write(i64 2)",
            "define internal i64 @lim.main() {",
            "define i32 @main(i32 %argc, ptr %argv) {",
            "%value = call i64 @lim.main()",
        ] {
            assert!(out.contains(line), "no `{line}` in\n{out}");
        }
        // Two internal names that would come out the same are kept apart.
        let out = ll("(func lim.f () i64 1) (func f () i64 (call lim.f))");
        assert!(out.contains("define internal i64 @lim.f() {"), "{out}");
        assert!(out.contains("define internal i64 @lim.f.1() {"), "{out}");
        assert!(out.contains("call i64 @lim.f()"), "{out}");
    }

    #[test]
    fn names_llvm_cannot_read_are_quoted() {
        assert_eq!(global_ref("tessel.div"), "@tessel.div");
        assert_eq!(global_ref("a-b$c"), "@a-b$c");
        assert_eq!(global_ref("9lives"), "@\"9lives\"");
        assert_eq!(global_ref("über"), "@\"\\C3\\BCber\"");
        assert_eq!(global_ref("x\\y\"z"), "@\"x\\5Cy\\22z\"");
        assert_eq!(escape(b"tab\tquote\"\0"), "tab\\09quote\\22\\00");
    }

    #[test]
    fn an_entry_beside_a_main_symbol_is_refused() {
        let m = module("(func main export () i32 0) (func start entry () i32 0)");
        assert!(matches!(text(&m, &linux()), Err(Error::Unsupported(_))));
    }

    #[test]
    fn globals_are_their_bytes_then_zeros() {
        let ll = ll("(global a (array u8 8) export (bytes \"ab\"))
             (global b i32 const 0)
             (global c i64 import)
             (global d (array u8 3) (bytes \"xyz\"))
             (global e f64 export -1.5)");
        for line in [
            "@a = global <{ [2 x i8], [6 x i8] }> <{ [2 x i8] c\"ab\", [6 x i8] zeroinitializer }>, align 1",
            "@lim.b = internal constant [4 x i8] zeroinitializer, align 4",
            "@c = external global [8 x i8], align 8",
            "@lim.d = internal global [3 x i8] c\"xyz\", align 1",
            "@e = global [8 x i8] c\"\\00\\00\\00\\00\\00\\00\\F8\\BF\", align 8",
        ] {
            assert!(ll.contains(line), "no `{line}` in\n{ll}");
        }
    }

    #[test]
    fn literals() {
        assert_eq!(int_lit(200, Type::U8), "-56");
        assert_eq!(int_lit(u64::MAX, Type::I64), "-1");
        assert_eq!(int_lit(u64::MAX, Type::U64), "-1");
        assert_eq!(int_lit(0x7fff, Type::I16), "32767");
        assert_eq!(float_lit(1.0, Type::F64), "0x3FF0000000000000");
        // An f32 as the double that holds it exactly.
        assert_eq!(float_lit(0.1, Type::F32), "0x3FB99999A0000000");
        assert_eq!(float_lit(16_777_217.0, Type::F32), "0x4170000000000000");
    }

    #[test]
    fn division_checks_only_what_it_can_fail() {
        let by_two = ll("(func f ((x i64)) i64 (div x 2))");
        assert!(!by_two.contains("trap"), "{by_two}");
        let by_minus_one = ll("(func f ((x i32)) i32 (rem x -1))");
        assert!(
            by_minus_one.contains("icmp eq i32 %t1, -2147483648"),
            "{by_minus_one}"
        );
        assert!(!by_minus_one.contains("icmp eq i32 -1"), "{by_minus_one}");
        let unsigned = ll("(func f ((x u8) (y u8)) u8 (div x y))");
        assert!(unsigned.contains("icmp eq i8 %t2, 0"), "{unsigned}");
        assert!(!unsigned.contains("-128"), "{unsigned}");
        assert!(unsigned.contains("call void @llvm.trap()"), "{unsigned}");
        let by_zero = ll("(func f ((x i64)) i64 (div x 0))");
        assert!(by_zero.contains("  br label %trap\n"), "{by_zero}");
        assert!(!by_zero.contains("sdiv"), "{by_zero}");
    }

    #[test]
    fn shifts_mask_their_amount() {
        let ll = ll("(func f ((x i16) (n i16)) i16 (add (shl x n) (shr x 17)))");
        assert!(ll.contains("and i16 %t2, 15"), "{ll}");
        assert!(ll.contains("ashr i16 %t5, 1"), "{ll}");
    }

    #[test]
    fn nothing_is_written_after_what_never_comes_back() {
        let out = ll("(func f ((x i64)) i64 (if (gt x 0) (return 1) (return 2)) (call f 3))");
        assert!(
            out.contains("ret i64 1") && out.contains("ret i64 2"),
            "{out}"
        );
        assert!(!out.contains("join"), "{out}");
        assert!(!out.contains("call"), "{out}");
        // A `noreturn` function that comes to its end traps.
        let out = ll("(func f () void noreturn (let x 1))");
        assert!(
            out.contains("define internal void @lim.f() noreturn {"),
            "{out}"
        );
        assert!(out.contains("  br label %trap\n"), "{out}");
        assert!(!out.contains("ret void"), "{out}");
    }

    #[test]
    fn deep_nesting_is_written() {
        let mut source = String::from("(func f ((x i64)) i64 ");
        source.push_str(&"(add x ".repeat(400));
        source.push('1');
        source.push_str(&")".repeat(401));
        assert_eq!(ll(&source).matches(" = add i64").count(), 400);
    }

    #[test]
    fn clang_args_name_the_target_as_clang_does() {
        let riscv = Target::parse("riscv64gc-unknown-linux-gnu").unwrap();
        let args = clang_args(&riscv, true, "a.ll", "a.o");
        assert_eq!(args[0], "--target=riscv64-unknown-linux-gnu");
        assert!(args.iter().any(|a| a == "-O0"));
        assert!(
            text(&module("(func f () i64 1)"), &riscv)
                .unwrap()
                .contains("target triple = \"riscv64-unknown-linux-gnu\"")
        );
        let args = clang_args(&linux(), false, "a.ll", "a.o");
        assert_eq!(args[0], "--target=x86_64-unknown-linux-gnu");
        assert!(args.iter().any(|a| a == "-O2"));
    }
}
