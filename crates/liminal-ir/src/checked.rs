//! The checked IR: what a backend compiles.
//!
//! [`crate::check()`] makes it from the text form. Every name is resolved to
//! an index, every expression carries its type, every literal fits its type,
//! and every call passes what its function takes (with the caller's line
//! filled in where a function asks for it). A backend may rely on all of
//! that and check nothing again.
//!
//! # Meaning
//!
//! - Integer `add`, `sub`, `mul`, `neg` and `shl` wrap, as two's complement
//!   does. A shift by `n` shifts by `n` modulo the type's width.
//! - Integer `div` and `rem` round toward zero. Dividing by zero, or the
//!   smallest signed value by -1, stops the program with a trap.
//! - Floating-point arithmetic is IEEE 754, rounding to nearest.
//! - `eq` and `ne` compare any two values of one type; `lt`, `le`, `gt`,
//!   `ge` compare numbers (by sign for integers) and addresses (unsigned).
//!   With floats, `ne` is true when either side is NaN and the others are
//!   false, as in C.
//! - A cast between integers truncates or extends by the sign of its
//!   operand's type. A cast from a float to an integer rounds toward zero
//!   and saturates, NaN giving 0. A cast to `bool` is "not zero"; a `bool`
//!   cast to a number is 0 or 1. `ptr` casts to and from 64-bit integers
//!   unchanged.
//! - `And` and `Or` evaluate their right side only when they must.
//! - Locals start as zero when a `Let` has no value of its own.

use std::ops::Range;

use crate::types::Type;

/// An index into [`Module::functions`].
pub type FuncId = usize;
/// An index into [`Module::globals`].
pub type GlobalId = usize;
/// An index into [`Module::strings`].
pub type StrId = usize;
/// An index into [`Body::locals`]. A function's parameters are its first
/// locals, in order.
pub type LocalId = usize;
/// An index into [`Body::slots`].
pub type SlotId = usize;

/// One unit of compiled code: one object file.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// The module's name, for messages and object file names.
    pub name: String,
    /// The functions it defines, then those it calls from elsewhere.
    pub functions: Vec<Function>,
    /// The data it defines or uses from elsewhere.
    pub globals: Vec<Global>,
    /// The string constants its code uses, each ending in a NUL byte.
    pub strings: Vec<Vec<u8>>,
}

impl Module {
    /// The function called `name`.
    #[must_use]
    pub fn function(&self, name: &str) -> Option<&Function> {
        self.functions.iter().find(|f| f.name == name)
    }

    /// The function the program starts with, if the module has one.
    #[must_use]
    pub fn entry(&self) -> Option<&Function> {
        self.functions.iter().find(|f| f.linkage == Linkage::Entry)
    }
}

/// How a function or a global is seen from outside its module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Linkage {
    /// Defined here, under its own name, which other modules and
    /// languages may call: a global symbol, as C's functions are.
    Export,
    /// Defined here, and seen only here: a local symbol, as C's `static`
    /// functions are.
    Internal,
    /// Defined elsewhere: by another module, another language or a
    /// library. The linker finds it by name.
    Import,
    /// Defined here, seen only here, and where the program starts: the
    /// backend writes a C `main(int argc, char **argv)` that calls it and
    /// returns its value, truncated to `int`, as the exit status (0 when
    /// it returns nothing). It takes no parameters.
    Entry,
}

/// What a function takes and gives.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Signature {
    /// The type of each parameter, in order.
    pub params: Vec<Type>,
    /// The type of its value, or `None` if it gives none (`void`).
    pub ret: Option<Type>,
}

/// A function.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Its name. With [`Linkage::Export`] and [`Linkage::Import`] this is
    /// the symbol the linker sees, a C identifier. Others may be any text;
    /// a backend makes them into local symbols as it needs.
    pub name: String,
    /// How it is seen.
    pub linkage: Linkage,
    /// What it takes and gives.
    pub sig: Signature,
    /// Whether it never returns, as C's `exit` does. A backend may treat
    /// the code after a call to it as unreachable.
    pub noreturn: bool,
    /// Its code, unless it is imported.
    pub body: Option<Body>,
    /// Where it is defined.
    pub span: Range<usize>,
}

/// A function's code.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Its parameters, then every local any of its `Let`s declare.
    pub locals: Vec<Local>,
    /// Memory on its stack frame, each from one `stack` expression. A
    /// slot is the same memory each time its expression is evaluated.
    pub slots: Vec<Slot>,
    /// The code. Its value, if any, is the function's value.
    pub block: Block,
}

/// A local variable or a parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct Local {
    /// Its name, for messages.
    pub name: String,
    /// What it holds.
    pub ty: Type,
    /// Where it is declared.
    pub span: Range<usize>,
}

/// Memory on a function's stack frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// Its size in bytes.
    pub size: u64,
    /// Its alignment, a power of two.
    pub align: u64,
}

/// Data with a symbol: a global variable, or data another module defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Global {
    /// Its name; with [`Linkage::Export`] and [`Linkage::Import`], the
    /// symbol, a C identifier.
    pub name: String,
    /// [`Linkage::Export`], [`Linkage::Internal`] or [`Linkage::Import`].
    pub linkage: Linkage,
    /// Its size in bytes (0 for imported data of unknown size).
    pub size: u64,
    /// Its alignment, a power of two.
    pub align: u64,
    /// Its first contents: at most `size` bytes, followed by zeros up to
    /// `size`; `None` for all zeros. Imported data has none.
    pub init: Option<Vec<u8>>,
    /// Whether code may write to it. Data that is never written may be put
    /// in read-only memory.
    pub mutable: bool,
    /// Where it is defined.
    pub span: Range<usize>,
}

/// Statements, then a value.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Block {
    /// Its statements, in order.
    pub stmts: Vec<Stmt>,
    /// Its value, if it has one: the last thing it evaluates.
    pub value: Option<Box<Expr>>,
}

/// A statement.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Declare a local, and set it to a value, or to zero.
    Let(LocalId, Option<Expr>),
    /// Set a local.
    Set(LocalId, Expr),
    /// Write a value of `ty` at an address.
    Store {
        /// The type written.
        ty: Type,
        /// The address, a `ptr`.
        addr: Expr,
        /// The value.
        value: Expr,
    },
    /// Run `body` while `cond`, a `bool`, is true.
    While {
        /// The condition, evaluated before each run.
        cond: Expr,
        /// The body.
        body: Block,
    },
    /// Leave the innermost loop.
    Break,
    /// Go on to the next run of the innermost loop.
    Continue,
    /// Leave the function, with a value if it gives one.
    Return(Option<Expr>),
    /// Evaluate an expression and drop its value, if it has one.
    Expr(Expr),
}

/// What an expression gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ty {
    /// A value of this type.
    Value(Type),
    /// Nothing: a call of a `void` function, an `if` without `else`.
    Void,
    /// Control never comes back: a `return`, a `break`, a call of a
    /// function that never returns.
    Never,
}

impl Ty {
    /// The type of its value, if it has one.
    #[must_use]
    pub fn value(self) -> Option<Type> {
        match self {
            Self::Value(t) => Some(t),
            _ => None,
        }
    }
}

/// An expression: what it is, its type and where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// What it gives.
    pub ty: Ty,
    /// The text it came from.
    pub span: Range<usize>,
}

/// An operator with one operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnOp {
    /// `0 - x`, wrapping, or a float's negation.
    Neg,
    /// Every bit flipped, or a `bool` negated.
    Not,
}

/// An operator with two operands of one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    /// Addition.
    Add,
    /// Subtraction.
    Sub,
    /// Multiplication.
    Mul,
    /// Division.
    Div,
    /// Remainder.
    Rem,
    /// Bitwise and; on `bool`, both.
    And,
    /// Bitwise or; on `bool`, either.
    Or,
    /// Bitwise exclusive or; on `bool`, one but not both.
    Xor,
    /// Shift left.
    Shl,
    /// Shift right: arithmetic for signed types, logical for unsigned.
    Shr,
    /// Equal: gives `bool`.
    Eq,
    /// Not equal: gives `bool`.
    Ne,
    /// Less than: gives `bool`.
    Lt,
    /// Less than or equal: gives `bool`.
    Le,
    /// Greater than: gives `bool`.
    Gt,
    /// Greater than or equal: gives `bool`.
    Ge,
}

impl BinOp {
    /// Every operator, with its name in the text form.
    pub const ALL: [(&'static str, Self); 16] = [
        ("add", Self::Add),
        ("sub", Self::Sub),
        ("mul", Self::Mul),
        ("div", Self::Div),
        ("rem", Self::Rem),
        ("and", Self::And),
        ("or", Self::Or),
        ("xor", Self::Xor),
        ("shl", Self::Shl),
        ("shr", Self::Shr),
        ("eq", Self::Eq),
        ("ne", Self::Ne),
        ("lt", Self::Lt),
        ("le", Self::Le),
        ("gt", Self::Gt),
        ("ge", Self::Ge),
    ];

    /// The operator's name in the text form.
    #[must_use]
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, op)| *op == self)
            .map_or("?", |(name, _)| name)
    }

    /// Whether the operator compares, giving `bool`.
    #[must_use]
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge
        )
    }
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// An integer of the expression's type, as its two's complement bits,
    /// sign-extended to 64 bits for signed types.
    Int(u64),
    /// A float of the expression's type (exact when it is `f32`).
    Float(f64),
    /// `true` or `false`.
    Bool(bool),
    /// The null address.
    Null,
    /// The address of a string constant.
    Str(StrId),
    /// A local's value.
    Local(LocalId),
    /// The address of a global.
    Global(GlobalId),
    /// The address of a function, which C may call.
    FuncAddr(FuncId),
    /// A call. The arguments are as many as the function takes, each of
    /// its parameter's type.
    Call {
        /// The function called.
        func: FuncId,
        /// The values passed.
        args: Vec<Expr>,
    },
    /// An operator with one operand of the expression's type.
    Unary(UnOp, Box<Expr>),
    /// An operator with two operands of one type: the expression's own,
    /// except for comparisons, which give `bool`.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// Both `bool`s: the right is evaluated only if the left is true.
    And(Box<Expr>, Box<Expr>),
    /// Either `bool`: the right is evaluated only if the left is false.
    Or(Box<Expr>, Box<Expr>),
    /// The operand's value as the expression's type.
    Cast(Box<Expr>),
    /// Run `then` if `cond` (a `bool`) is true, else `otherwise`. If the
    /// expression has a value type, both blocks give a value of it, or
    /// never come back.
    If {
        /// The condition.
        cond: Box<Expr>,
        /// Run when it is true.
        then: Block,
        /// Run when it is false; empty when the text has no `else`.
        otherwise: Block,
    },
    /// A block, in a scope of its own.
    Block(Block),
    /// Read a value of the expression's type at an address.
    Load(Box<Expr>),
    /// The address of a stack slot.
    Slot(SlotId),
    /// An address plus a number of bytes known here.
    Offset(Box<Expr>, u64),
    /// An address plus an integer times a stride: the address of element
    /// `index` of an array whose elements are `stride` bytes apart. The
    /// index is extended to 64 bits by its sign.
    Index {
        /// The address of element 0.
        base: Box<Expr>,
        /// Which element: an integer.
        index: Box<Expr>,
        /// The size of an element.
        stride: u64,
    },
}
