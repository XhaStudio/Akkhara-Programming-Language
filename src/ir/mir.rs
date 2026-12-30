//! Mid-level IR: basic blocks and explicit branches.
//!
//! One function is a list of blocks; each block ends in exactly one
//! terminator, so nothing is nested any more and a branch is a block id. Values
//! are already flattened into temporaries (`t0`, `t1`, ...): every instruction
//! writes at most one temporary, and a variable read is a `VarId` slot.
//!
//! These temporaries are slots, not SSA values: a loop counter is written in
//! several iterations. Turning them into SSA -- and the optimisations that
//! become possible then -- belongs to `opt`, which is still empty.
//!
//! Calls are not inlined or devirtualised: `call add(1, 2)` is a function,
//! a builtin or a class construction, which is what the interpreter decides at
//! run time. Nothing here changes what a program means.

use crate::scope::symbol::VarId;
use crate::types::Type;

/// A block id. Blocks are stored in creation order, so the numbers are labels
/// in the dump rather than a flow order.
pub(crate) type BlockId = u32;

/// A temporary: an instruction's destination.
pub(crate) type Temp = u32;

#[derive(Debug)]
pub(crate) struct MirProgram {
    /// Index 0 is the top-level statements. A `Const::Fn(i)` refers to this
    /// list, so a lambda at `HirProgram::functions[i]` is `functions[i + 1]`
    /// here.
    pub(crate) functions: Vec<MirFn>,
    /// Every library the program imported, with the alias its `use` gave it.
    /// A compiled library is pure computation, so nothing here runs; the list
    /// is what a library call's name is resolved through.
    pub(crate) libraries: Vec<(String, Option<String>)>,
}

#[derive(Debug)]
pub(crate) struct MirFn {
    pub(crate) name: String,
    pub(crate) params: Vec<VarId>,
    /// How many of those parameters have no default: the fewest a call may
    /// supply. Equal to `params.len()` when none has a default.
    pub(crate) required: usize,
    /// Names read from enclosing functions.
    pub(crate) captures: Vec<VarId>,
    pub(crate) blocks: Vec<BasicBlock>,
    /// How many temporaries the function uses, for the dump.
    pub(crate) temps: u32,
    /// A class's constructor (see `HirFn::constructor`).
    pub(crate) constructor: bool,
}

#[derive(Debug)]
pub(crate) struct BasicBlock {
    pub(crate) id: BlockId,
    pub(crate) insts: Vec<MirInst>,
    /// `None` only while the block is still being built.
    pub(crate) term: Option<Terminator>,
}

/// A value an instruction reads: a literal, a variable, a temporary or a name
/// that has to be looked up when the program runs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    Const(Const),
    Var(VarId),
    Temp(Temp),
    /// A dynamic name (builtin, library function, class) -- the interpreter's
    /// run-time lookup, kept as a value rather than resolved here.
    Name(String),
    /// An anonymous function value, by index into `MirProgram::functions`.
    Fn(usize),
}

impl std::fmt::Display for Operand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Operand::Const(value) => write!(f, "{}", value),
            Operand::Var(id) => write!(f, "{}", id),
            Operand::Temp(temp) => write!(f, "t{}", temp),
            Operand::Name(name) => write!(f, "{}", name),
            Operand::Fn(index) => write!(f, "fn#{}", index),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Const {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
}

impl std::fmt::Display for Const {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Const::Int(n) => write!(f, "{}", n),
            Const::Float(n) => write!(f, "{:?}", n),
            Const::Str(text) => write!(f, "{:?}", text),
            Const::Bool(value) => write!(f, "{}", value),
            Const::Null => write!(f, "null"),
        }
    }
}

#[derive(Debug)]
pub(crate) enum MirInst {
    /// `dest = lhs <op> rhs`
    Binary {
        dest: Temp,
        op: char,
        lhs: Operand,
        rhs: Operand,
        /// The source line of the operator, so a type error that only the run
        /// time can see (a value read out of a mixed collection) quotes the
        /// same line the value model's sentence does.
        line: usize,
        /// Where to go when the runtime raises that error: the innermost
        /// handler, or the function's escape block, exactly as a raise does.
        target: BlockId,
    },
    /// A zero divisor is an error before the operation runs: the interpreter
    /// reports `E036`/`E037` for `/` and `E038`/`E039` for `%`, choosing an
    /// int or a float code by the operand kinds. The check is its own
    /// instruction so the error unwinds through `target` -- the innermost
    /// enclosing handler, or the function's escape -- instead of exiting.
    GuardZero {
        lhs: Operand,
        rhs: Operand,
        /// `/` or `%`
        op: char,
        /// The line of the operator, for the interpreter's message text.
        line: usize,
        target: BlockId,
    },
    /// `dest = lhs <op> rhs`, producing a `bool`.
    Compare {
        dest: Temp,
        /// `<`, `<=`, `>`, `>=`, `==`, `!=`
        op: String,
        lhs: Operand,
        rhs: Operand,
        /// The source line, so ordering a collection reports the
        /// interpreter's `E042` with the same line.
        line: usize,
        /// Where to go when ordering two tags with no order raises `E042`.
        target: BlockId,
    },
    Not {
        dest: Temp,
        value: Operand,
        /// The source line of the operator, so a non-bool operand raises
        /// the value model's `E043` with the same line.
        line: usize,
        /// Where to go when that raise leaves (the innermost handler, or
        /// the function's escape block).
        target: BlockId,
    },
    Neg {
        dest: Temp,
        value: Operand,
        /// The source line of the operator, so a non-number operand raises
        /// the value model's `E040` with the same line.
        line: usize,
        /// Where to go when that raise leaves (the innermost handler, or
        /// the function's escape block).
        target: BlockId,
    },
    /// `dest = value` -- only where a value has to move into a temporary
    /// chosen before the instructions that produce it (a `?:` arm, a
    /// short-circuit side).
    Move {
        dest: Temp,
        value: Operand,
    },
    /// `dest = name(args)`: a user function, a builtin or a class.
    Call {
        dest: Temp,
        name: String,
        args: Vec<Operand>,
        /// The source line for the runtime errors a builtin can raise.
        line: usize,
    },
    /// `dest = callee(args)`: a call through a function value. The callee is
    /// the address of a routine, or the address of a closure descriptor whose
    /// first word is that address when the routine captures.
    CallValue {
        dest: Temp,
        callee: Operand,
        args: Vec<Operand>,
        /// The source line: a call whose routine returns nothing quotes it
        /// in the interpreter's `E114`.
        line: usize,
    },
    LibCall {
        dest: Temp,
        lib: String,
        func: String,
        args: Vec<Operand>,
        /// The source line: the file library's errors quote it.
        line: usize,
    },
    Index {
        dest: Temp,
        base: Operand,
        indices: Vec<Operand>,
        /// The source line, so the native runtime's `E049`/`E053` text is
        /// byte-identical to the interpreter's (the other compiled panics
        /// still have no span).
        line: usize,
    },
    Field {
        dest: Temp,
        base: Operand,
        field: String,
        /// The source line: a missing field reports the interpreter's `E082`,
        /// and a value that is not an object its `E083`, both quoting it.
        line: usize,
        /// `{အတု <field>}`: the sentence a field that is not set yet raises
        /// instead, the value model's `E059`. `None` is a plain field read.
        missing: Option<String>,
    },
    /// A fresh object of `class`, made by the runtime's object layer.
    NewObject {
        dest: Temp,
        class: String,
    },
    /// An HTTP GET through the `request` library. A URL written as a constant
    /// has its endpoint -- the address, the port and the request line -- read
    /// out of it before the program runs (`crate::backend::request_url`); any
    /// other URL is read at run time by `rt_http_url_get`.
    HttpGet {
        dest: Temp,
        lib: String,
        url: Operand,
        /// The source line, for the `E079`/`E080` text.
        line: usize,
    },
    List {
        dest: Temp,
        items: Vec<Operand>,
    },
    Tuple {
        dest: Temp,
        items: Vec<Operand>,
    },
    Set {
        dest: Temp,
        items: Vec<Operand>,
    },
    Dict {
        dest: Temp,
        pairs: Vec<(Operand, Operand)>,
        /// The literal's source line, so a key that is not text raises the
        /// canonical `E185` with the literal's line.
        line: usize,
        /// Where to go when that raise leaves (the innermost handler, or
        /// the function's escape block).
        target: BlockId,
    },
    /// `dest = value is <type>`
    IsType {
        dest: Temp,
        value: Operand,
        ty: Type,
    },
    /// `dest = value is a number`: an int or a float, or text that reads as
    /// one (the value model's `<value> သည် ကိန်း` rule).
    IsNumber {
        dest: Temp,
        value: Operand,
    },
    /// `dest = items(value)`: the elements of a collection, or `0..value` for a
    /// number -- the same dispatch `ForSource::Auto` does at run time.
    Items {
        dest: Temp,
        value: Operand,
        line: usize,
    },
    /// `dest = len(value)`
    Len {
        dest: Temp,
        value: Operand,
    },
    /// `dest = str(value)`: an int, a float or a bool as its display text, a
    /// string unchanged. A collection would need its `repr` in a buffer, so
    /// the analyzer refuses one by name.
    ToStr {
        dest: Temp,
        value: Operand,
    },
    StoreVar {
        var: VarId,
        /// The operator of a compound assignment, `None` for a plain store.
        op: Option<char>,
        value: Operand,
        /// The statement's line, for a run-time `E040` a compound store raises
        /// when a dynamic value's tag does not match the binding.
        line: usize,
        /// Where that raise unwinds to (the innermost handler).
        target: BlockId,
    },
    StoreIndex {
        base: Operand,
        indices: Vec<Operand>,
        value: Operand,
        /// The source line, so the native runtime's `E049` text matches the
        /// interpreter's for a write out of range.
        line: usize,
    },
    StoreField {
        base: Operand,
        field: String,
        value: Operand,
        line: usize,
    },
    /// `[a, b] = value`: the value's items, in order, into the named
    /// bindings. The runtime checks the count, so a list whose length is only
    /// known when the program runs reports the interpreter's `E155` with the
    /// statement's line.
    Destructure {
        names: Vec<VarId>,
        value: Operand,
        line: usize,
    },
    Print(Operand),
    Eval(Operand),
    /// `<name> :<type> = <value>`: the declaration's type rule, checked after
    /// the value is stored. A settled kind is decided at build time; a
    /// dynamic value's tag is read at run time, and a mismatch raises the
    /// interpreter's `E103` (built at run time, because the value's kind name
    /// is only known then) and goes to `target`.
    EngDeclCheck {
        var: VarId,
        name: String,
        type_name: String,
        line: usize,
        target: BlockId,
    },
    /// A run-time panic whose sentence is written where the program is: the
    /// pending error becomes `identity` with `message`, exactly as a runtime
    /// routine's failure leaves it, so a catch clause takes it and an uncaught
    /// one reports it. `pin`'s `E104` is the first user.
    Panic {
        identity: String,
        message: String,
    },
    /// `set_error <identity> <prefix>`: remember the raise that is on its way
    /// to a handler. `prefix` is the whole `E178 လိုင်း N တွင် [name] ` text,
    /// built once here, so reporting an uncaught raise writes it unchanged.
    SetError {
        identity: String,
        prefix: String,
        value: Operand,
    },
    /// `dest = the pending error has this identity` -- the catch filter.
    ErrorMatches {
        dest: Temp,
        identity: String,
    },
    /// `var = what the catch clause binds`: a raise's message, or the code of
    /// a run-time panic such as `E036`.
    BindError {
        var: VarId,
    },
    /// Forget the pending raise, once a catch clause has taken it.
    ClearError,
    /// Leave the block for `target` when a raise is pending. Emitted after a
    /// call, so an error raised in a callee unwinds to this function's
    /// handler (or back to its own caller) with the same code a raise written
    /// here uses.
    CheckError {
        target: BlockId,
    },
}

/// How a block ends.
#[derive(Debug, Clone)]
pub(crate) enum Terminator {
    Goto(BlockId),
    /// `branch cond, bb_then, bb_else`
    Branch {
        cond: Operand,
        then_block: BlockId,
        else_block: BlockId,
        /// The line the condition is written on. A condition that is a `null`
        /// is the value model's `E043` at run time, and its sentence names the
        /// line; a compiled branch carries no other span.
        line: usize,
        /// Where the `E043` a `null` condition raises goes: the innermost
        /// handler, or the function's escape block, exactly like the check
        /// that follows a call.
        target: BlockId,
    },
    Return(Option<Operand>),
    /// The top-level block of a function that just runs out.
    Exit,
    /// Report the pending raise on stderr and exit 1: what `<main>` does
    /// with a raise no clause caught.
    ReportError,
    /// Leave the function with a raise still pending, so its caller's own
    /// check (or handler) deals with it.
    Propagate,
}

impl std::fmt::Display for Terminator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Terminator::Goto(id) => write!(f, "goto bb{}", id),
            Terminator::Branch {
                cond,
                then_block,
                else_block,
                ..
            } => write!(f, "branch {}, bb{}, bb{}", cond, then_block, else_block),
            Terminator::Return(Some(value)) => write!(f, "return {}", value),
            Terminator::Return(None) => write!(f, "return"),
            Terminator::Exit => write!(f, "exit"),
            Terminator::ReportError => write!(f, "report_error"),
            Terminator::Propagate => write!(f, "propagate"),
        }
    }
}
