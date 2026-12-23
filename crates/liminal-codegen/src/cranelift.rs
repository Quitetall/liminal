//! The Cranelift backend: a checked module to an object file, in memory.
//!
//! Each function is built with `cranelift_frontend`: a variable for each
//! local, a block for each arm of an `if`, for the right side of each `&&`
//! and `||`, and for the head, body and exit of each `while`. Code that
//! control cannot reach (after a `return`, a `break`, or a call of a
//! function that never returns) is not emitted, so every block ends in
//! one jump, return or trap. Strings and globals are data objects. A module
//! with an entry function gets a C `main` that calls it.
//!
//! Calls use the target's C calling convention (System V, AAPCS64, Apple's
//! ARM64 variant or Windows x64), with integers narrower than 32 bits, and
//! `bool`, extended as C extends them.
//!
//! # Symbols
//!
//! Exported and imported functions and globals keep their names, which the
//! checker made sure are C identifiers. Every other function and global,
//! and the entry function, is a local symbol: a name that is a C identifier
//! is kept, and another is spelled with `_XX_` (the byte in hex) for each
//! byte that cannot be in one, after a `_` if it would not start as an
//! identifier does. A local name already taken, by a symbol the linker sees
//! (even one of the same name: a runtime may import `write` while the
//! program defines a `write` of its own) or by another local one, gets
//! `_1`, `_2` and so on, in the order of the module's functions, then its
//! globals. Strings are anonymous.
//!
//! # Choices the IR leaves to a backend
//!
//! - `rem` of the smallest signed value by -1 traps, as `div` does.
//! - `rem` of floats calls the C library's `fmod` and `fmodf`, which on
//!   Linux are in `libm`: a program that uses it links with `-lm`.
//! - A `bool` read from memory is "not zero", so a byte other than 0 or 1
//!   reads as `true`.
//! - A function that never returns traps if its code comes to an end, and
//!   so does the code after a call of one.
//!
//! Windows on ARM64 is refused: cranelift-object cannot write the
//! relocations its code needs in a COFF file.

use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Write as _};
use std::str::FromStr;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{
    self, AbiParam, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, TrapCode,
    UserFuncName, Value, types,
};
use cranelift_codegen::isa::{self, CallConv, OwnedTargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{
    DataDescription, DataId, FuncId as ClifFunc, Linkage as ClifLinkage, Module as _, ModuleError,
};
use cranelift_object::{ObjectBuilder, ObjectModule};
use liminal_ir::Type;
use liminal_ir::checked::{
    BinOp, Block, Body, Expr, ExprKind, Function, Linkage, Module, Signature, Stmt, Ty, UnOp,
};
use target_lexicon::{Architecture, BinaryFormat, Triple};

use crate::{Arch, Backend, Error, Os, Target};

/// Nesting compiled on the caller's stack; deeper modules are compiled on
/// a thread of their own with [`DEEP_STACK`] bytes of stack.
const SHALLOW: usize = 48;

/// The stack of the thread a deeply nested module is compiled on.
const DEEP_STACK: usize = 64 << 20;

/// The deepest nesting compiled. The checker reads text nested at most
/// 512 levels deep, which is a few times that many levels of blocks and
/// expressions at most.
const MAX_DEPTH: usize = 4096;

/// The most bytes of contents a global may have: more is refused, rather
/// than held in memory while the object is written. Globals that start as
/// zeros take no room in the object and may be larger.
const MAX_CONTENTS: u64 = 1 << 30;

/// The most bytes a function's stack slots take together, as Cranelift
/// counts them (in 32 bits).
const MAX_FRAME: u64 = u32::MAX as u64;

/// The trap after a call of a function that never returns, and at the end
/// of one whose code comes to an end.
const UNREACHABLE: TrapCode = TrapCode::unwrap_user(1);

/// Compile `module` for `target` to the bytes of an object file: ELF on
/// Linux, Mach-O on macOS, COFF on Windows.
///
/// # Errors
///
/// [`Error`] if the target is not one Cranelift compiles for here, or the
/// module holds something this backend cannot compile.
pub fn object(module: &Module, target: &Target) -> Result<Vec<u8>, Error> {
    let depth = depth(module);
    if depth > MAX_DEPTH {
        return Err(Error::Unsupported(format!(
            "`{}` nests {depth} levels deep; Cranelift compiles at most {MAX_DEPTH}",
            module.name
        )));
    }
    if depth > SHALLOW {
        let deep = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("liminal-codegen cranelift".to_owned())
                .stack_size(DEEP_STACK)
                .spawn_scoped(scope, || compile(module, target))
                .ok()
                .map(std::thread::ScopedJoinHandle::join)
        });
        match deep {
            Some(Ok(result)) => return result,
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            // No thread to be had: compile here.
            None => {}
        }
    }
    compile(module, target)
}

fn compile(module: &Module, target: &Target) -> Result<Vec<u8>, Error> {
    let isa = target_isa(target)?;
    let builder = ObjectBuilder::new(
        isa,
        module.name.as_bytes(),
        cranelift_module::default_libcall_names(),
    )
    .map_err(|e| failed(module, e))?;
    // No `.eh_frame`: Cranelift's tables address functions absolutely,
    // which a position-independent executable can only take as relocations
    // of its read-only data (lld refuses them). Nothing unwinds through
    // these functions; debuggers and profilers walk their frame pointers.
    let mut compiler = Compiler::declare(module, target, ObjectModule::new(builder))?;
    compiler.define_data()?;
    compiler.define_functions()?;
    compiler.define_main()?;
    compiler.obj.finish().emit().map_err(|e| failed(module, e))
}

/// The Cranelift ISA for `target`, from its triple.
fn target_isa(target: &Target) -> Result<OwnedTargetIsa, Error> {
    let unsupported = || Error::UnsupportedTarget(target.triple.clone());
    let triple = Triple::from_str(&target.triple).map_err(|_| unsupported())?;
    let arch_matches = matches!(
        (target.arch, triple.architecture),
        (Arch::X86_64, Architecture::X86_64)
            | (Arch::Aarch64, Architecture::Aarch64(_))
            | (Arch::Riscv64, Architecture::Riscv64(_))
    );
    let format = match target.os {
        Os::Linux => BinaryFormat::Elf,
        Os::Macos => BinaryFormat::Macho,
        Os::Windows => BinaryFormat::Coff,
    };
    if !arch_matches || triple.binary_format != format {
        return Err(unsupported());
    }
    let cranelift_failed = |message: String| Error::Backend {
        backend: Backend::Cranelift,
        module: String::new(),
        message,
    };
    if (target.arch, target.os) == (Arch::Aarch64, Os::Windows) {
        // cranelift-object has no COFF relocations for ARM64 code.
        return Err(cranelift_failed(format!(
            "Cranelift does not write ARM64 Windows objects (`{}`); the LLVM backend does",
            target.triple
        )));
    }
    let mut flags = settings::builder();
    let pic = if target.os == Os::Windows {
        "false"
    } else {
        "true"
    };
    for (name, value) in [
        ("opt_level", "speed"),
        // ELF and Mach-O code reaches symbols through the GOT, as
        // position-independent executables need. COFF has no GOT: the
        // linker writes addresses into the code there.
        ("is_pic", pic),
        // A frame larger than a page touches each page in turn, so a large
        // stack slot cannot step over the stack's guard page.
        ("enable_probestack", "true"),
        ("probestack_strategy", "inline"),
        // Every frame keeps its frame pointer, so the stack can be walked
        // without unwind tables.
        ("preserve_frame_pointers", "true"),
    ] {
        flags
            .set(name, value)
            .map_err(|e| cranelift_failed(format!("setting `{name}`: {e}")))?;
    }
    isa::lookup(triple)
        .map_err(|_| unsupported())?
        .finish(settings::Flags::new(flags))
        .map_err(|e| cranelift_failed(e.to_string()))
}

/// Cranelift failed on `module`.
fn failed(module: &Module, message: impl Display) -> Error {
    Error::Backend {
        backend: Backend::Cranelift,
        module: module.name.clone(),
        message: message.to_string(),
    }
}

/// `module` breaks a rule of the checked IR.
fn malformed(module: &Module, what: impl Display) -> Error {
    Error::Unsupported(format!("`{}` is not checked IR: {what}", module.name))
}

/// The Cranelift type of a value of `t`. A `bool` is a byte, 0 or 1.
fn clif_type(t: Type) -> ir::Type {
    match t {
        Type::I8 | Type::U8 | Type::Bool => types::I8,
        Type::I16 | Type::U16 => types::I16,
        Type::I32 | Type::U32 => types::I32,
        Type::I64 | Type::U64 | Type::Ptr => types::I64,
        Type::F32 => types::F32,
        Type::F64 => types::F64,
    }
}

/// A parameter or result of `t`, extended as C extends it: integers
/// narrower than 32 bits by their sign, `bool` with zeros, and on RISC-V
/// 32-bit integers to 64 bits by sign, whatever theirs.
fn abi_param(t: Type, arch: Arch) -> AbiParam {
    let param = AbiParam::new(clif_type(t));
    match t {
        Type::I8 | Type::I16 => param.sext(),
        Type::U8 | Type::U16 | Type::Bool => param.uext(),
        Type::I32 | Type::U32 if arch == Arch::Riscv64 => param.sext(),
        _ => param,
    }
}

fn clif_signature(sig: &Signature, call_conv: CallConv, arch: Arch) -> ir::Signature {
    let mut out = ir::Signature::new(call_conv);
    out.params
        .extend(sig.params.iter().map(|&t| abi_param(t, arch)));
    out.returns.extend(sig.ret.map(|t| abi_param(t, arch)));
    out
}

/// Whether `name` can be a C symbol.
fn is_c_ident(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `name` as a C identifier: each byte that cannot be in one is `_XX_`,
/// and a `_` goes first if the name would not start as an identifier does.
fn mangle(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        out.push('_');
    }
    for &byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "_{byte:02x}_");
        }
    }
    out
}

/// The local symbol for `name`: a C identifier none of `taken` is, which
/// it then joins.
fn local_symbol(name: &str, taken: &mut HashSet<String>) -> String {
    let base = if is_c_ident(name) {
        name.to_owned()
    } else {
        mangle(name)
    };
    if taken.insert(base.clone()) {
        return base;
    }
    let mut n: u64 = 1;
    loop {
        let candidate = format!("{base}_{n}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

/// The module being compiled, and what Cranelift knows of it.
struct Compiler<'m> {
    ir: &'m Module,
    arch: Arch,
    obj: ObjectModule,
    /// Each function's declaration, by its index in the module.
    funcs: Vec<ClifFunc>,
    /// Each global's declaration.
    globals: Vec<DataId>,
    /// Each string's declaration.
    strings: Vec<DataId>,
    /// The C `main`, and the index of the entry function it calls.
    main: Option<(ClifFunc, usize)>,
    /// `fmodf` and `fmod`, once a float `rem` calls them.
    fmod: [Option<ClifFunc>; 2],
}

impl<'m> Compiler<'m> {
    /// Declare every function, global and string of `ir` in `obj`.
    fn declare(ir: &'m Module, target: &Target, mut obj: ObjectModule) -> Result<Self, Error> {
        let call_conv = obj.isa().default_call_conv();
        let linked = |linkage| matches!(linkage, Linkage::Export | Linkage::Import);
        // The names the linker sees, taken first: local symbols keep clear
        // of them.
        let mut taken: HashSet<String> = ir
            .functions
            .iter()
            .filter(|f| linked(f.linkage))
            .map(|f| f.name.clone())
            .chain(
                ir.globals
                    .iter()
                    .filter(|g| linked(g.linkage))
                    .map(|g| g.name.clone()),
            )
            .collect();
        let entry = ir
            .functions
            .iter()
            .position(|f| f.linkage == Linkage::Entry);
        if entry.is_some() && !taken.insert("main".to_owned()) {
            return Err(Error::Unsupported(format!(
                "`{}` has an entry function, which gets a C `main` of its own, and also \
                 exports or imports `main`",
                ir.name
            )));
        }
        taken.extend(["fmod", "fmodf"].map(str::to_owned));

        let mut funcs = Vec::with_capacity(ir.functions.len());
        for f in &ir.functions {
            let (name, linkage) = match f.linkage {
                Linkage::Export => (f.name.clone(), ClifLinkage::Export),
                Linkage::Import => (f.name.clone(), ClifLinkage::Import),
                Linkage::Internal | Linkage::Entry => {
                    (local_symbol(&f.name, &mut taken), ClifLinkage::Local)
                }
            };
            let sig = clif_signature(&f.sig, call_conv, target.arch);
            let id = obj
                .declare_function(&name, linkage, &sig)
                .map_err(|e| failed(ir, e))?;
            funcs.push(id);
        }
        let mut globals = Vec::with_capacity(ir.globals.len());
        for g in &ir.globals {
            let (name, linkage) = match g.linkage {
                Linkage::Export => (g.name.clone(), ClifLinkage::Export),
                Linkage::Import => (g.name.clone(), ClifLinkage::Import),
                Linkage::Internal | Linkage::Entry => {
                    (local_symbol(&g.name, &mut taken), ClifLinkage::Local)
                }
            };
            let id = obj
                .declare_data(&name, linkage, g.mutable, false)
                .map_err(|e| failed(ir, e))?;
            globals.push(id);
        }
        let mut strings = Vec::with_capacity(ir.strings.len());
        for _ in &ir.strings {
            let id = obj
                .declare_anonymous_data(false, false)
                .map_err(|e| failed(ir, e))?;
            strings.push(id);
        }
        let main = match entry {
            Some(index) => {
                // int main(int argc, char **argv)
                let mut sig = ir::Signature::new(call_conv);
                sig.params.push(abi_param(Type::I32, target.arch));
                sig.params.push(AbiParam::new(types::I64));
                sig.returns.push(abi_param(Type::I32, target.arch));
                let id = obj
                    .declare_function("main", ClifLinkage::Export, &sig)
                    .map_err(|e| failed(ir, e))?;
                Some((id, index))
            }
            None => None,
        };
        Ok(Self {
            ir,
            arch: target.arch,
            obj,
            funcs,
            globals,
            strings,
            main,
            fmod: [None, None],
        })
    }

    /// Give each global and string its contents.
    fn define_data(&mut self) -> Result<(), Error> {
        let ir = self.ir;
        for (g, &id) in ir.globals.iter().zip(&self.globals) {
            if g.linkage == Linkage::Import {
                continue;
            }
            let mut data = DataDescription::new();
            let size = usize::try_from(g.size).map_err(|_| {
                Error::Unsupported(format!(
                    "`{}` is {} bytes, more than this machine can address",
                    g.name, g.size
                ))
            })?;
            match g.init.as_deref().filter(|b| b.iter().any(|&x| x != 0)) {
                None => data.define_zeroinit(size),
                Some(init) => {
                    if g.size > MAX_CONTENTS {
                        return Err(Error::Unsupported(format!(
                            "`{}` is {} bytes with contents; Cranelift writes at most \
                             {MAX_CONTENTS} bytes of contents for a global",
                            g.name, g.size
                        )));
                    }
                    if init.len() > size {
                        return Err(malformed(
                            ir,
                            format_args!("`{}` starts as more bytes than it holds", g.name),
                        ));
                    }
                    let mut bytes = vec![0; size];
                    bytes[..init.len()].copy_from_slice(init);
                    data.define(bytes.into_boxed_slice());
                }
            }
            data.set_align(g.align.max(1));
            self.obj.define_data(id, &data).map_err(|e| failed(ir, e))?;
        }
        for (s, &id) in ir.strings.iter().zip(&self.strings) {
            let mut data = DataDescription::new();
            data.define(s.clone().into_boxed_slice());
            self.obj.define_data(id, &data).map_err(|e| failed(ir, e))?;
        }
        Ok(())
    }

    /// Compile every function with code.
    fn define_functions(&mut self) -> Result<(), Error> {
        let ir = self.ir;
        let mut ctx = self.obj.make_context();
        let mut fctx = FunctionBuilderContext::new();
        for (index, f) in ir.functions.iter().enumerate() {
            let body = match (&f.body, f.linkage) {
                (None, Linkage::Import) => continue,
                (Some(body), Linkage::Export | Linkage::Internal | Linkage::Entry) => body,
                (Some(_), Linkage::Import) => {
                    return Err(malformed(
                        ir,
                        format_args!("imported `{}` has code", f.name),
                    ));
                }
                (None, _) => {
                    return Err(malformed(ir, format_args!("`{}` has no code", f.name)));
                }
            };
            let id = self.funcs[index];
            ctx.func.signature = self
                .obj
                .declarations()
                .get_function_decl(id)
                .signature
                .clone();
            ctx.func.name = UserFuncName::user(0, id.as_u32());
            FnCompiler::build(self, f, body, &mut ctx.func, &mut fctx)?;
            if let Err(e) = self.obj.define_function(id, &mut ctx) {
                let message = match e {
                    ModuleError::Compilation(e) => {
                        cranelift_codegen::print_errors::pretty_error(&ctx.func, e)
                    }
                    other => other.to_string(),
                };
                return Err(failed(ir, format_args!("`{}`: {message}", f.name)));
            }
            self.obj.clear_context(&mut ctx);
        }
        Ok(())
    }

    /// Write the C `main` that calls the entry function, if there is one.
    fn define_main(&mut self) -> Result<(), Error> {
        let Some((main, index)) = self.main else {
            return Ok(());
        };
        let ir = self.ir;
        let entry = &ir.functions[index];
        let mut ctx = self.obj.make_context();
        ctx.func.signature = self
            .obj
            .declarations()
            .get_function_decl(main)
            .signature
            .clone();
        let mut fctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let block = b.create_block();
        b.append_block_params_for_function_params(block);
        b.switch_to_block(block);
        b.seal_block(block);
        let callee = self.obj.declare_func_in_func(self.funcs[index], b.func);
        let call = b.ins().call(callee, &[]);
        if entry.noreturn {
            b.ins().trap(UNREACHABLE);
        } else {
            // The entry's value as an `int`, or 0 if it gives none.
            let status = match (entry.sig.ret, b.inst_results(call).first().copied()) {
                (Some(t), Some(v)) => cast(&mut b, v, t, Type::I32),
                _ => b.ins().iconst(types::I32, 0),
            };
            b.ins().return_(&[status]);
        }
        b.finalize(self.obj.target_config());
        self.obj
            .define_function(main, &mut ctx)
            .map_err(|e| failed(ir, format_args!("`main`: {e}")))
    }

    /// `fmodf` or `fmod`, declared the first time a float `rem` needs it.
    fn fmod(&mut self, t: Type) -> Result<ClifFunc, Error> {
        let (index, name) = if t == Type::F32 {
            (0, "fmodf")
        } else {
            (1, "fmod")
        };
        if let Some(id) = self.fmod[index] {
            return Ok(id);
        }
        let sig = clif_signature(
            &Signature {
                params: vec![t, t],
                ret: Some(t),
            },
            self.obj.isa().default_call_conv(),
            self.arch,
        );
        let id = self
            .obj
            .declare_function(name, ClifLinkage::Import, &sig)
            .map_err(|e| failed(self.ir, e))?;
        self.fmod[index] = Some(id);
        Ok(id)
    }
}

/// What compiling an expression gave.
#[derive(Debug, Clone, Copy)]
enum Gave {
    /// A value.
    Value(Value),
    /// No value: a call of a `void` function, a statement.
    Nothing,
    /// Control does not come back: nothing more is emitted until a block
    /// some jump reaches.
    Never,
}

/// A stack slot of the function being compiled.
#[derive(Debug, Clone, Copy)]
struct Slot {
    slot: ir::StackSlot,
    /// The alignment its address is rounded up to, when Cranelift cannot
    /// align the slot that much itself.
    align: Option<u64>,
}

/// One function being compiled.
struct FnCompiler<'c, 'm, 'f> {
    cx: &'c mut Compiler<'m>,
    b: FunctionBuilder<'f>,
    func: &'m Function,
    /// Each local's variable and type.
    vars: Vec<(Variable, Type)>,
    slots: Vec<Slot>,
    /// Where `continue` and `break` go, innermost loop last.
    loops: Vec<(ir::Block, ir::Block)>,
    func_refs: HashMap<ClifFunc, ir::FuncRef>,
    data_refs: HashMap<DataId, ir::GlobalValue>,
}

impl<'c, 'm, 'f> FnCompiler<'c, 'm, 'f> {
    /// Build `func`'s code into `out`.
    fn build(
        cx: &'c mut Compiler<'m>,
        func: &'m Function,
        body: &'m Body,
        out: &'f mut ir::Function,
        fctx: &'f mut FunctionBuilderContext,
    ) -> Result<(), Error> {
        let ir = cx.ir;
        let mut b = FunctionBuilder::new(out, fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        b.seal_block(entry);
        let vars: Vec<(Variable, Type)> = body
            .locals
            .iter()
            .map(|local| (b.declare_var(clif_type(local.ty)), local.ty))
            .collect();
        let params = b.block_params(entry).to_vec();
        if params.len() != func.sig.params.len() || vars.len() < params.len() {
            return Err(malformed(
                ir,
                format_args!("`{}` has fewer locals than parameters", func.name),
            ));
        }
        for (&(var, _), param) in vars.iter().zip(params) {
            b.try_def_var(var, param)
                .map_err(|e| malformed(ir, format_args!("in `{}`, {e}", func.name)))?;
        }
        let slots = Self::slots(ir, func, body, &mut b)?;
        let mut this = Self {
            cx,
            b,
            func,
            vars,
            slots,
            loops: Vec::new(),
            func_refs: HashMap::new(),
            data_refs: HashMap::new(),
        };
        match this.block(&body.block)? {
            Gave::Never => {}
            _ if func.noreturn => {
                this.b.ins().trap(UNREACHABLE);
            }
            Gave::Value(v) if func.sig.ret.is_some() => {
                this.b.ins().return_(&[v]);
            }
            Gave::Value(_) | Gave::Nothing if func.sig.ret.is_none() => {
                this.b.ins().return_(&[]);
            }
            Gave::Value(_) | Gave::Nothing => {
                return Err(malformed(
                    ir,
                    format_args!("`{}` ends without a value", func.name),
                ));
            }
        }
        let config = this.cx.obj.target_config();
        this.b.finalize(config);
        Ok(())
    }

    /// A Cranelift stack slot for each of `body`'s.
    fn slots(
        ir: &Module,
        func: &Function,
        body: &Body,
        b: &mut FunctionBuilder<'_>,
    ) -> Result<Vec<Slot>, Error> {
        let mut slots = Vec::with_capacity(body.slots.len());
        let mut frame: u64 = 0;
        for slot in &body.slots {
            let align = slot.align.max(1);
            if !align.is_power_of_two() {
                return Err(malformed(
                    ir,
                    format_args!("a stack slot of `{}` is aligned to {align}", func.name),
                ));
            }
            // Cranelift aligns a slot to at most the stack's own 16 bytes;
            // for more, the slot has room to round its address up.
            let (size, manual) = if align > 16 {
                (slot.size.saturating_add(align - 16), Some(align))
            } else {
                (slot.size, None)
            };
            frame = frame.saturating_add(size.saturating_add(15));
            let size = u32::try_from(size)
                .ok()
                .filter(|_| frame <= MAX_FRAME)
                .ok_or_else(|| {
                    Error::Unsupported(format!(
                        "`{}` needs more stack than Cranelift gives a frame",
                        func.name
                    ))
                })?;
            // At most 4, as the alignment asked of Cranelift is at most 16.
            let shift = u8::try_from(align.min(16).trailing_zeros()).unwrap_or(4);
            let data = StackSlotData::new(StackSlotKind::ExplicitSlot, size, shift);
            slots.push(Slot {
                slot: b.create_sized_stack_slot(data),
                align: manual,
            });
        }
        Ok(slots)
    }

    fn malformed(&self, what: impl Display) -> Error {
        malformed(self.cx.ir, format_args!("in `{}`, {what}", self.func.name))
    }

    /// A block's statements, then its value.
    fn block(&mut self, block: &'m Block) -> Result<Gave, Error> {
        for stmt in &block.stmts {
            if let Gave::Never = self.stmt(stmt)? {
                return Ok(Gave::Never);
            }
        }
        match &block.value {
            Some(value) => self.expr(value),
            None => Ok(Gave::Nothing),
        }
    }

    /// A statement: [`Gave::Nothing`], or [`Gave::Never`] if control does
    /// not come back.
    fn stmt(&mut self, stmt: &'m Stmt) -> Result<Gave, Error> {
        match stmt {
            Stmt::Let(local, None) => {
                let (var, ty) = self.var(*local)?;
                let zero = self.zero(ty);
                self.def(var, zero)?;
            }
            Stmt::Let(local, Some(value)) | Stmt::Set(local, value) => {
                let (var, _) = self.var(*local)?;
                let Some(v) = self.value(value)? else {
                    return Ok(Gave::Never);
                };
                self.def(var, v)?;
            }
            Stmt::Store { ty, addr, value } => {
                let Some(a) = self.value(addr)? else {
                    return Ok(Gave::Never);
                };
                let Some(v) = self.value(value)? else {
                    return Ok(Gave::Never);
                };
                if self.b.func.dfg.value_type(v) != clif_type(*ty) {
                    return Err(self.malformed(format_args!("a `{ty}` is stored as another type")));
                }
                self.b.ins().store(MemFlagsData::new(), v, a, 0);
            }
            Stmt::While { cond, body } => return self.while_loop(cond, body),
            Stmt::Break | Stmt::Continue => {
                let &(head, exit) = self
                    .loops
                    .last()
                    .ok_or_else(|| self.malformed("`break` or `continue` is outside a loop"))?;
                let to = if matches!(stmt, Stmt::Break) {
                    exit
                } else {
                    head
                };
                self.b.ins().jump(to, &[]);
                return Ok(Gave::Never);
            }
            Stmt::Return(value) => return self.ret(value.as_ref()),
            Stmt::Expr(e) => {
                if let Gave::Never = self.expr(e)? {
                    return Ok(Gave::Never);
                }
            }
        }
        Ok(Gave::Nothing)
    }

    /// `return`, which in a function that never returns traps.
    fn ret(&mut self, value: Option<&'m Expr>) -> Result<Gave, Error> {
        let v = match value {
            Some(e) => match self.value(e)? {
                Some(v) => Some(v),
                None => return Ok(Gave::Never),
            },
            None => None,
        };
        if self.func.noreturn {
            self.b.ins().trap(UNREACHABLE);
            return Ok(Gave::Never);
        }
        match (v, self.func.sig.ret) {
            (Some(v), Some(_)) => self.b.ins().return_(&[v]),
            (None, None) => self.b.ins().return_(&[]),
            _ => return Err(self.malformed("a `return` does not match the function")),
        };
        Ok(Gave::Never)
    }

    /// `while`: a head block that tests the condition, the body, which
    /// jumps back to the head, and an exit.
    fn while_loop(&mut self, cond: &'m Expr, body: &'m Block) -> Result<Gave, Error> {
        let head = self.b.create_block();
        let looped = self.b.create_block();
        let exit = self.b.create_block();
        self.b.ins().jump(head, &[]);
        self.b.switch_to_block(head);
        let Some(c) = self.value(cond)? else {
            self.b.seal_block(head);
            return Ok(Gave::Never);
        };
        self.b.ins().brif(c, looped, &[], exit, &[]);
        self.b.seal_block(looped);
        self.b.switch_to_block(looped);
        self.loops.push((head, exit));
        let gave = self.block(body);
        self.loops.pop();
        if !matches!(gave?, Gave::Never) {
            self.b.ins().jump(head, &[]);
        }
        self.b.seal_block(head);
        self.b.seal_block(exit);
        self.b.switch_to_block(exit);
        Ok(Gave::Nothing)
    }

    /// The local `id`'s variable and type.
    fn var(&self, id: usize) -> Result<(Variable, Type), Error> {
        self.vars
            .get(id)
            .copied()
            .ok_or_else(|| self.malformed(format_args!("there is no local {id}")))
    }

    fn def(&mut self, var: Variable, v: Value) -> Result<(), Error> {
        self.b.try_def_var(var, v).map_err(|e| self.malformed(e))
    }

    /// An expression's value: `None` if control does not come back, and
    /// an error if it gives none.
    fn value(&mut self, e: &'m Expr) -> Result<Option<Value>, Error> {
        match self.expr(e)? {
            Gave::Value(v) => Ok(Some(v)),
            Gave::Never => Ok(None),
            Gave::Nothing => Err(self.malformed("an expression that gives nothing is used")),
        }
    }

    /// An expression.
    fn expr(&mut self, e: &'m Expr) -> Result<Gave, Error> {
        let gave = self.expr_kind(e)?;
        if e.ty == Ty::Never && !matches!(gave, Gave::Never) {
            // The checker says control never comes back from here.
            self.b.ins().trap(UNREACHABLE);
            return Ok(Gave::Never);
        }
        Ok(gave)
    }

    fn expr_kind(&mut self, e: &'m Expr) -> Result<Gave, Error> {
        let v = match &e.kind {
            ExprKind::Int(bits) => {
                let t = self.ty(e)?;
                int_const(&mut self.b, t, *bits)
            }
            ExprKind::Float(f) => match self.ty(e)? {
                // An `f32`'s value is exact as an `f64`.
                #[allow(clippy::cast_possible_truncation)]
                Type::F32 => self.b.ins().f32const(*f as f32),
                _ => self.b.ins().f64const(*f),
            },
            ExprKind::Bool(value) => self.b.ins().iconst(types::I8, i64::from(*value)),
            ExprKind::Null => self.b.ins().iconst(types::I64, 0),
            ExprKind::Str(_) | ExprKind::Global(_) | ExprKind::FuncAddr(_) | ExprKind::Slot(_) => {
                self.address(&e.kind)?
            }
            ExprKind::Local(id) => {
                let (var, _) = self.var(*id)?;
                self.b.try_use_var(var).map_err(|e| self.malformed(e))?
            }
            ExprKind::Call { func, args } => return self.call(*func, args),
            ExprKind::Unary(op, operand) => {
                let Some(x) = self.value(operand)? else {
                    return Ok(Gave::Never);
                };
                match (op, self.ty(operand)?) {
                    (UnOp::Neg, t) if t.is_float() => self.b.ins().fneg(x),
                    (UnOp::Neg, _) => self.b.ins().ineg(x),
                    (UnOp::Not, Type::Bool) => {
                        let one = self.b.ins().iconst(types::I8, 1);
                        self.b.ins().bxor(x, one)
                    }
                    (UnOp::Not, _) => self.b.ins().bnot(x),
                }
            }
            ExprKind::Binary(op, left, right) => return self.binary(*op, left, right),
            ExprKind::And(left, right) => return self.logic(true, left, right),
            ExprKind::Or(left, right) => return self.logic(false, left, right),
            ExprKind::Cast(operand) => {
                let Some(x) = self.value(operand)? else {
                    return Ok(Gave::Never);
                };
                let from = self.ty(operand)?;
                let to = self.ty(e)?;
                cast(&mut self.b, x, from, to)
            }
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => return self.if_expr(e, cond, then, otherwise),
            ExprKind::Block(block) => return self.block(block),
            ExprKind::Load(addr) => {
                let Some(a) = self.value(addr)? else {
                    return Ok(Gave::Never);
                };
                let t = self.ty(e)?;
                let loaded = self.b.ins().load(clif_type(t), MemFlagsData::new(), a, 0);
                if t == Type::Bool {
                    self.b.ins().icmp_imm_u(IntCC::NotEqual, loaded, 0)
                } else {
                    loaded
                }
            }
            ExprKind::Offset(base, bytes) => {
                let Some(a) = self.value(base)? else {
                    return Ok(Gave::Never);
                };
                if *bytes == 0 {
                    a
                } else {
                    self.b.ins().iadd_imm_s(a, bytes.cast_signed())
                }
            }
            ExprKind::Index {
                base,
                index,
                stride,
            } => return self.index(base, index, *stride),
        };
        Ok(Gave::Value(v))
    }

    /// The address of a string, a global, a function or a stack slot.
    fn address(&mut self, kind: &ExprKind) -> Result<Value, Error> {
        let missing =
            |what: &str, id: &usize| self.malformed(format_args!("there is no {what} {id}"));
        Ok(match kind {
            ExprKind::Str(id) => {
                let data = *self
                    .cx
                    .strings
                    .get(*id)
                    .ok_or_else(|| missing("string", id))?;
                self.data_addr(data)
            }
            ExprKind::Global(id) => {
                let data = *self
                    .cx
                    .globals
                    .get(*id)
                    .ok_or_else(|| missing("global", id))?;
                self.data_addr(data)
            }
            ExprKind::FuncAddr(id) => {
                let func = *self
                    .cx
                    .funcs
                    .get(*id)
                    .ok_or_else(|| missing("function", id))?;
                let callee = self.func_ref(func);
                self.b.ins().func_addr(types::I64, callee)
            }
            ExprKind::Slot(id) => {
                let slot = *self
                    .slots
                    .get(*id)
                    .ok_or_else(|| missing("stack slot", id))?;
                let addr = self.b.ins().stack_addr(types::I64, slot.slot, 0);
                match slot.align {
                    // Rounded up to the alignment the slot has room for.
                    Some(align) => {
                        let bumped = self.b.ins().iadd_imm_s(addr, (align - 1).cast_signed());
                        self.b
                            .ins()
                            .band_imm_s(bumped, (!(align - 1)).cast_signed())
                    }
                    None => addr,
                }
            }
            _ => return Err(self.malformed("an expression is not an address")),
        })
    }

    /// The type of `e`'s value.
    fn ty(&self, e: &Expr) -> Result<Type, Error> {
        e.ty.value()
            .ok_or_else(|| self.malformed("an expression with a value has no type"))
    }

    fn func_ref(&mut self, func: ClifFunc) -> ir::FuncRef {
        if let Some(&r) = self.func_refs.get(&func) {
            return r;
        }
        let r = self.cx.obj.declare_func_in_func(func, self.b.func);
        self.func_refs.insert(func, r);
        r
    }

    fn data_addr(&mut self, data: DataId) -> Value {
        let gv = if let Some(&gv) = self.data_refs.get(&data) {
            gv
        } else {
            let gv = self.cx.obj.declare_data_in_func(data, self.b.func);
            self.data_refs.insert(data, gv);
            gv
        };
        self.b.ins().symbol_value(types::I64, gv)
    }

    fn zero(&mut self, t: Type) -> Value {
        match t {
            Type::F32 => self.b.ins().f32const(0.0),
            Type::F64 => self.b.ins().f64const(0.0),
            _ => int_const(&mut self.b, t, 0),
        }
    }

    /// A call. After one of a function that never returns, a trap.
    fn call(&mut self, func: usize, args: &'m [Expr]) -> Result<Gave, Error> {
        let ir = self.cx.ir;
        let callee = ir
            .functions
            .get(func)
            .ok_or_else(|| self.malformed(format_args!("there is no function {func}")))?;
        if args.len() != callee.sig.params.len() {
            return Err(self.malformed(format_args!(
                "`{}` is called with {} values",
                callee.name,
                args.len()
            )));
        }
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let Some(v) = self.value(arg)? else {
                return Ok(Gave::Never);
            };
            values.push(v);
        }
        let callee_ref = self.func_ref(self.cx.funcs[func]);
        let call = self.b.ins().call(callee_ref, &values);
        if callee.noreturn {
            self.b.ins().trap(UNREACHABLE);
            return Ok(Gave::Never);
        }
        Ok(match self.b.inst_results(call).first() {
            Some(&v) => Gave::Value(v),
            None => Gave::Nothing,
        })
    }

    /// The address of element `index` of the array at `base`.
    fn index(&mut self, base: &'m Expr, index: &'m Expr, stride: u64) -> Result<Gave, Error> {
        let Some(a) = self.value(base)? else {
            return Ok(Gave::Never);
        };
        let Some(i) = self.value(index)? else {
            return Ok(Gave::Never);
        };
        let t = self.ty(index)?;
        if !t.is_int() {
            return Err(self.malformed(format_args!("an index is a `{t}`")));
        }
        // To 64 bits by the sign of its type, as a cast to `i64` or `u64`.
        let wide = cast(
            &mut self.b,
            i,
            t,
            if t.is_signed() { Type::I64 } else { Type::U64 },
        );
        let offset = match stride {
            0 => return Ok(Gave::Value(a)),
            1 => wide,
            n => self.b.ins().imul_imm_s(wide, n.cast_signed()),
        };
        Ok(Gave::Value(self.b.ins().iadd(a, offset)))
    }

    fn binary(&mut self, op: BinOp, left: &'m Expr, right: &'m Expr) -> Result<Gave, Error> {
        let Some(x) = self.value(left)? else {
            return Ok(Gave::Never);
        };
        let Some(y) = self.value(right)? else {
            return Ok(Gave::Never);
        };
        let t = self.ty(left)?;
        let float = t.is_float();
        let signed = t.is_signed();
        if op == BinOp::Rem && float {
            return self.fmod(t, x, y).map(Gave::Value);
        }
        if op == BinOp::Rem && signed {
            return Ok(Gave::Value(self.srem(t, x, y)));
        }
        let ins = self.b.ins();
        let v = match op {
            BinOp::Add if float => ins.fadd(x, y),
            BinOp::Add => ins.iadd(x, y),
            BinOp::Sub if float => ins.fsub(x, y),
            BinOp::Sub => ins.isub(x, y),
            BinOp::Mul if float => ins.fmul(x, y),
            BinOp::Mul => ins.imul(x, y),
            BinOp::Div if float => ins.fdiv(x, y),
            // Both trap on a zero divisor, and `sdiv` on the smallest
            // value divided by -1.
            BinOp::Div if signed => ins.sdiv(x, y),
            BinOp::Div => ins.udiv(x, y),
            BinOp::Rem => ins.urem(x, y),
            BinOp::And => ins.band(x, y),
            BinOp::Or => ins.bor(x, y),
            BinOp::Xor => ins.bxor(x, y),
            // Cranelift takes the amount modulo the width.
            BinOp::Shl => ins.ishl(x, y),
            BinOp::Shr if signed => ins.sshr(x, y),
            BinOp::Shr => ins.ushr(x, y),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge if float => {
                let cc = match op {
                    BinOp::Eq => FloatCC::Equal,
                    // True when either side is NaN, as C's `!=` is.
                    BinOp::Ne => FloatCC::NotEqual,
                    BinOp::Lt => FloatCC::LessThan,
                    BinOp::Le => FloatCC::LessThanOrEqual,
                    BinOp::Gt => FloatCC::GreaterThan,
                    _ => FloatCC::GreaterThanOrEqual,
                };
                ins.fcmp(cc, x, y)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let cc = match (op, signed) {
                    (BinOp::Eq, _) => IntCC::Equal,
                    (BinOp::Ne, _) => IntCC::NotEqual,
                    (BinOp::Lt, true) => IntCC::SignedLessThan,
                    (BinOp::Lt, false) => IntCC::UnsignedLessThan,
                    (BinOp::Le, true) => IntCC::SignedLessThanOrEqual,
                    (BinOp::Le, false) => IntCC::UnsignedLessThanOrEqual,
                    (BinOp::Gt, true) => IntCC::SignedGreaterThan,
                    (BinOp::Gt, false) => IntCC::UnsignedGreaterThan,
                    (_, true) => IntCC::SignedGreaterThanOrEqual,
                    (_, false) => IntCC::UnsignedGreaterThanOrEqual,
                };
                ins.icmp(cc, x, y)
            }
        };
        Ok(Gave::Value(v))
    }

    /// Signed remainder. Cranelift's `srem` gives 0 for the smallest value
    /// by -1; this traps there, as `div` does.
    fn srem(&mut self, t: Type, x: Value, y: Value) -> Value {
        let min = int_const(&mut self.b, t, 1 << (t.bits() - 1));
        let minus_one = int_const(&mut self.b, t, u64::MAX);
        let is_min = self.b.ins().icmp(IntCC::Equal, x, min);
        let by_minus_one = self.b.ins().icmp(IntCC::Equal, y, minus_one);
        let overflows = self.b.ins().band(is_min, by_minus_one);
        self.b.ins().trapnz(overflows, TrapCode::INTEGER_OVERFLOW);
        self.b.ins().srem(x, y)
    }

    /// Float remainder, rounding toward zero: C's `fmod` or `fmodf`.
    fn fmod(&mut self, t: Type, x: Value, y: Value) -> Result<Value, Error> {
        let func = self.cx.fmod(t)?;
        let callee = self.func_ref(func);
        let call = self.b.ins().call(callee, &[x, y]);
        Ok(self.b.inst_results(call)[0])
    }

    /// `&&` (`and`) or `||`: the right side in a block of its own, run only
    /// when the left does not decide.
    fn logic(&mut self, and: bool, left: &'m Expr, right: &'m Expr) -> Result<Gave, Error> {
        let Some(x) = self.value(left)? else {
            return Ok(Gave::Never);
        };
        let rhs = self.b.create_block();
        let merge = self.b.create_block();
        let out = self.b.append_block_param(merge, types::I8);
        // When the left side decides, it is the value: `false` for `&&`,
        // `true` for `||`.
        if and {
            self.b.ins().brif(x, rhs, &[], merge, &[x.into()]);
        } else {
            self.b.ins().brif(x, merge, &[x.into()], rhs, &[]);
        }
        self.b.seal_block(rhs);
        self.b.switch_to_block(rhs);
        if let Some(y) = self.value(right)? {
            self.b.ins().jump(merge, &[y.into()]);
        }
        self.b.seal_block(merge);
        self.b.switch_to_block(merge);
        Ok(Gave::Value(out))
    }

    /// `if`: a block for each arm, joined in a block whose parameter is the
    /// value, if the `if` has one.
    fn if_expr(
        &mut self,
        e: &'m Expr,
        cond: &'m Expr,
        then: &'m Block,
        otherwise: &'m Block,
    ) -> Result<Gave, Error> {
        let Some(c) = self.value(cond)? else {
            return Ok(Gave::Never);
        };
        let then_block = self.b.create_block();
        let else_block = self.b.create_block();
        let merge = self.b.create_block();
        let out =
            e.ty.value()
                .map(|t| self.b.append_block_param(merge, clif_type(t)));
        self.b.ins().brif(c, then_block, &[], else_block, &[]);
        self.b.seal_block(then_block);
        self.b.seal_block(else_block);
        let mut joined = false;
        for (block, arm) in [(then_block, then), (else_block, otherwise)] {
            self.b.switch_to_block(block);
            match (self.block(arm)?, out) {
                (Gave::Never, _) => continue,
                (Gave::Value(v), Some(_)) => {
                    self.b.ins().jump(merge, &[v.into()]);
                }
                (Gave::Nothing, Some(_)) => {
                    return Err(self.malformed("an arm of an `if` with a value gives none"));
                }
                (_, None) => {
                    self.b.ins().jump(merge, &[]);
                }
            }
            joined = true;
        }
        if !joined {
            // Neither arm comes back: `merge` stays empty and unreached.
            return Ok(Gave::Never);
        }
        self.b.seal_block(merge);
        self.b.switch_to_block(merge);
        Ok(out.map_or(Gave::Nothing, Gave::Value))
    }
}

/// An integer of type `t` from its two's complement bits.
fn int_const(b: &mut FunctionBuilder<'_>, t: Type, bits: u64) -> Value {
    let width = t.bits();
    // Cranelift takes a narrow constant without the bits above its width.
    let bits = if width >= 64 {
        bits
    } else {
        bits & ((1 << width) - 1)
    };
    b.ins().iconst(clif_type(t), bits.cast_signed())
}

/// `v`, a `from`, as a `to`, as the IR's `cast` says.
fn cast(b: &mut FunctionBuilder<'_>, v: Value, from: Type, to: Type) -> Value {
    if to == Type::Bool {
        // Not zero; NaN is not zero.
        return match from {
            Type::Bool => v,
            Type::F32 => {
                let zero = b.ins().f32const(0.0);
                b.ins().fcmp(FloatCC::NotEqual, v, zero)
            }
            Type::F64 => {
                let zero = b.ins().f64const(0.0);
                b.ins().fcmp(FloatCC::NotEqual, v, zero)
            }
            _ => b.ins().icmp_imm_u(IntCC::NotEqual, v, 0),
        };
    }
    // A `bool` is 0 or 1 in a byte, which widens as a `u8` does; a `ptr`
    // is 64 unsigned bits.
    let as_int = |t| match t {
        Type::Bool => Type::U8,
        Type::Ptr => Type::U64,
        t => t,
    };
    let (from, to) = (as_int(from), as_int(to));
    match (from.is_float(), to.is_float()) {
        (false, false) => resize(b, v, from, to),
        (false, true) => {
            let ty = clif_type(to);
            if from == Type::U64 {
                b.ins().fcvt_from_uint(ty, v)
            } else {
                // Exact as a signed 64-bit integer: one rounding, to the
                // float.
                let wide = resize(b, v, from, Type::I64);
                b.ins().fcvt_from_sint(ty, wide)
            }
        }
        (true, true) if from == to => v,
        (true, true) if to == Type::F64 => b.ins().fpromote(types::F64, v),
        (true, true) => b.ins().fdemote(types::F32, v),
        (true, false) => float_to_int(b, v, to),
    }
}

/// An integer truncated, or extended by the sign of `from`, to `to`'s
/// width. Between types of one width, the same bits.
fn resize(b: &mut FunctionBuilder<'_>, v: Value, from: Type, to: Type) -> Value {
    let ty = clif_type(to);
    match from.bits().cmp(&to.bits()) {
        std::cmp::Ordering::Equal => v,
        std::cmp::Ordering::Greater => b.ins().ireduce(ty, v),
        std::cmp::Ordering::Less if from.is_signed() => b.ins().sextend(ty, v),
        std::cmp::Ordering::Less => b.ins().uextend(ty, v),
    }
}

/// A float rounded toward zero to the integer type `to`, saturating, with
/// NaN as 0.
fn float_to_int(b: &mut FunctionBuilder<'_>, v: Value, to: Type) -> Value {
    match to {
        Type::I32 | Type::I64 => b.ins().fcvt_to_sint_sat(clif_type(to), v),
        Type::U32 | Type::U64 => b.ins().fcvt_to_uint_sat(clif_type(to), v),
        _ => {
            // Narrower types: saturate to 32 bits, which hold all of their
            // values, then clamp to the type's own range.
            let wide = b.ins().fcvt_to_sint_sat(types::I32, v);
            let (lo, hi) = to.int_range().unwrap_or((0, 0));
            let lo = int_const(b, Type::I32, u64::try_from(lo & 0xffff_ffff).unwrap_or(0));
            let hi = int_const(b, Type::I32, u64::try_from(hi).unwrap_or(0));
            let clamped = b.ins().smax(wide, lo);
            let clamped = b.ins().smin(clamped, hi);
            b.ins().ireduce(clif_type(to), clamped)
        }
    }
}

/// How deep the blocks and expressions of `module` nest, found without
/// recursion.
fn depth(module: &Module) -> usize {
    enum Node<'a> {
        Block(&'a Block),
        Expr(&'a Expr),
    }
    let mut deepest = 0;
    let mut stack: Vec<(Node<'_>, usize)> = module
        .functions
        .iter()
        .filter_map(|f| f.body.as_ref())
        .map(|body| (Node::Block(&body.block), 1))
        .collect();
    while let Some((node, d)) = stack.pop() {
        deepest = deepest.max(d);
        let d = d + 1;
        match node {
            Node::Block(block) => {
                for stmt in &block.stmts {
                    match stmt {
                        Stmt::Let(_, e) | Stmt::Return(e) => {
                            stack.extend(e.iter().map(|e| (Node::Expr(e), d)));
                        }
                        Stmt::Set(_, e) | Stmt::Expr(e) => stack.push((Node::Expr(e), d)),
                        Stmt::Store { addr, value, .. } => {
                            stack.push((Node::Expr(addr), d));
                            stack.push((Node::Expr(value), d));
                        }
                        Stmt::While { cond, body } => {
                            stack.push((Node::Expr(cond), d));
                            stack.push((Node::Block(body), d));
                        }
                        Stmt::Break | Stmt::Continue => {}
                    }
                }
                stack.extend(block.value.iter().map(|e| (Node::Expr(e), d)));
            }
            Node::Expr(e) => match &e.kind {
                ExprKind::Call { args, .. } => {
                    stack.extend(args.iter().map(|e| (Node::Expr(e), d)));
                }
                ExprKind::Unary(_, a)
                | ExprKind::Cast(a)
                | ExprKind::Load(a)
                | ExprKind::Offset(a, _) => stack.push((Node::Expr(a), d)),
                ExprKind::Binary(_, a, b)
                | ExprKind::And(a, b)
                | ExprKind::Or(a, b)
                | ExprKind::Index {
                    base: a, index: b, ..
                } => {
                    stack.push((Node::Expr(a), d));
                    stack.push((Node::Expr(b), d));
                }
                ExprKind::If {
                    cond,
                    then,
                    otherwise,
                } => {
                    stack.push((Node::Expr(cond), d));
                    stack.push((Node::Block(then), d));
                    stack.push((Node::Block(otherwise), d));
                }
                ExprKind::Block(block) => stack.push((Node::Block(block), d)),
                ExprKind::Int(_)
                | ExprKind::Float(_)
                | ExprKind::Bool(_)
                | ExprKind::Null
                | ExprKind::Str(_)
                | ExprKind::Local(_)
                | ExprKind::Global(_)
                | ExprKind::FuncAddr(_)
                | ExprKind::Slot(_) => {}
            },
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile_text(text: &str, triple: &str) -> Result<Vec<u8>, Error> {
        let checked = liminal_ir::check_text(text, "test");
        assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
        object(&checked.module, &Target::parse(triple).unwrap())
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    /// Something of everything a backend writes: calls in and out, data of
    /// each kind, a stack slot, a float remainder and an entry.
    const EVERYTHING: &str = r#"
        (import puts ((s ptr)) i32)
        (global count i64 export 5)
        (global table (array u16 4) const (bytes "\01\00\02\00"))
        (global other i32 import)
        (func tessel.div ((a i64) (b i64)) i64 (div a b))
        (func half export ((x f64)) f64 (rem x 2.0))
        (func small export ((a i8) (b u16) (c bool) (d f32)) u8
          (cast u8 (add (cast i64 a) (cast i64 b))))
        (func main entry () i32
          (let buf (stack (array u8 16)))
          (store u8 buf 65)
          (call puts "hi")
          (store i64 (addr count) (call tessel.div 9 3))
          (add (load i32 (addr other)) (cast i32 (load u16 (addr table)))))
    "#;

    #[test]
    fn every_target_gets_its_object_format() {
        for (triple, magic) in [
            ("x86_64-unknown-linux-gnu", &b"\x7fELF"[..]),
            ("aarch64-unknown-linux-gnu", b"\x7fELF"),
            ("riscv64gc-unknown-linux-gnu", b"\x7fELF"),
            ("x86_64-apple-darwin", b"\xcf\xfa\xed\xfe"),
            ("aarch64-apple-darwin", b"\xcf\xfa\xed\xfe"),
            // COFF starts with the machine, AMD64.
            ("x86_64-pc-windows-msvc", b"\x64\x86"),
        ] {
            let bytes =
                compile_text(EVERYTHING, triple).unwrap_or_else(|e| panic!("{triple}: {e}"));
            assert!(bytes.starts_with(magic), "{triple}");
            assert!(contains(&bytes, b"fmod"), "{triple}: no call of fmod");
        }
        let err = compile_text(EVERYTHING, "aarch64-pc-windows-msvc").unwrap_err();
        assert!(matches!(err, Error::Backend { .. }), "{err}");
    }

    #[test]
    fn local_symbols_are_c_identifiers_clear_of_others() {
        assert_eq!(mangle("tessel.div"), "tessel_2e_div");
        assert_eq!(mangle(".x"), "__2e_x");
        assert_eq!(mangle("ü"), "__c3__bc_");
        let mut taken: HashSet<String> = ["main".to_owned(), "puts".to_owned()].into();
        assert_eq!(local_symbol("helper", &mut taken), "helper");
        assert_eq!(local_symbol("main", &mut taken), "main_1");
        assert_eq!(local_symbol("tessel.div", &mut taken), "tessel_2e_div");
        assert_eq!(local_symbol("tessel_2e_div", &mut taken), "tessel_2e_div_1");
        assert_eq!(local_symbol("puts", &mut taken), "puts_1");
    }

    #[test]
    fn symbols_in_the_object() {
        let bytes = compile_text(EVERYTHING, "x86_64-unknown-linux-gnu").unwrap();
        for name in [
            "tessel_2e_div",
            "main_1",
            "main",
            "half",
            "small",
            "count",
            "puts",
        ] {
            assert!(contains(&bytes, name.as_bytes()), "no symbol {name}");
        }
        assert!(!contains(&bytes, b"tessel.div"));
    }

    #[test]
    fn an_internal_function_and_an_import_may_share_a_name() {
        // As when a runtime imports `write` and the program defines its
        // own: the import keeps the name, and the internal one is local.
        let mut module = liminal_ir::check_text(
            "(import write ((fd i32) (p ptr) (n u64)) i64)
             (func mine ((x i64)) i64 (add x 1))
             (func main entry () i64 (add (call write 1 \"a\" 1) (call mine 2)))",
            "clash",
        )
        .module;
        let mine = module
            .functions
            .iter()
            .position(|f| f.name == "mine")
            .unwrap();
        module.functions[mine].name = "write".to_owned();
        let bytes = object(&module, &Target::parse("x86_64-unknown-linux-gnu").unwrap()).unwrap();
        assert!(contains(&bytes, b"write_1\0"));
        assert!(contains(&bytes, b"write\0"));
    }

    #[test]
    fn an_entry_and_an_exported_main_clash() {
        let err = compile_text(
            "(func main export () i32 0) (func start entry () i32 0)",
            "x86_64-unknown-linux-gnu",
        )
        .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err}");
    }

    #[test]
    fn triples_must_name_the_target() {
        let empty = liminal_ir::check_text("", "empty").module;
        let linux = Target::parse("x86_64-unknown-linux-gnu").unwrap();
        // Not a triple, not a target Liminal compiles for, and a triple
        // for another machine than the target says.
        for triple in [
            "",
            "nonsense",
            "wasm32-unknown-unknown",
            "aarch64-apple-darwin",
        ] {
            let target = Target {
                triple: triple.to_owned(),
                ..linux.clone()
            };
            let err = object(&empty, &target).unwrap_err();
            assert!(
                matches!(err, Error::UnsupportedTarget(_)),
                "{triple}: {err}"
            );
        }
    }

    #[test]
    fn hand_made_ir_that_breaks_the_rules_is_refused() {
        let good = liminal_ir::check_text(
            "(func f ((x i64)) i64 (add x 1)) (func g () void (while true (break)))",
            "bad",
        )
        .module;
        let target = Target::parse("x86_64-unknown-linux-gnu").unwrap();
        assert!(object(&good, &target).is_ok());

        // A local that is not there.
        let mut module = good.clone();
        module.functions[0].body.as_mut().unwrap().locals.clear();
        assert!(matches!(
            object(&module, &target),
            Err(Error::Unsupported(_))
        ));

        // `break` outside a loop.
        let mut module = good.clone();
        module.functions[1].body.as_mut().unwrap().block.stmts = vec![Stmt::Break];
        assert!(matches!(
            object(&module, &target),
            Err(Error::Unsupported(_))
        ));

        // A defined function without code.
        let mut module = good;
        module.functions[0].body = None;
        assert!(matches!(
            object(&module, &target),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn deep_nesting_compiles() {
        // 200 `if`s, each in the arm of another, around a sum 200 deep:
        // 400 levels of text.
        let mut text = String::from("(func f ((c bool)) i64 ");
        for _ in 0..200 {
            text.push_str("(if c (add 1 ");
        }
        text.push('0');
        for _ in 0..200 {
            text.push_str(") 0)");
        }
        text.push(')');
        assert!(depth(&liminal_ir::check_text(&text, "deep").module) > SHALLOW);
        assert!(compile_text(&text, "x86_64-unknown-linux-gnu").is_ok());
    }

    #[test]
    fn empty_and_large_zero_globals() {
        let text = "(struct empty) (global nothing empty) \
                    (global big (array u8 4294967296))";
        assert!(compile_text(text, "x86_64-unknown-linux-gnu").is_ok());
    }
}
