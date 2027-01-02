//! High-level IR: the syntax tree with names resolved.
//!
//! The shape follows the AST closely on purpose -- HIR is where a name becomes
//! a binding and a statement becomes a node with a line, not where the tree is
//! restructured. Control flow is still nested; `mir` is what makes the branches
//! explicit. Types are attached where the program declared one (`name :int = 5;`);
//! nothing infers types yet.

use crate::frontend::ast::LogicalOp;
use crate::scope::capture::Capture;
use crate::scope::error::Unresolved;
use crate::scope::symbol::{SymbolTable, VarId};
use crate::types::Type;
use std::collections::HashMap;

#[derive(Debug)]
pub(crate) struct HirProgram {
    /// The top-level statements (frame 0).
    pub(crate) main: HirFn,
    /// Every function and lambda, in resolution order. `HirExpr::Lambda`
    /// indexes this list.
    pub(crate) functions: Vec<HirFn>,
    /// The routine each binding holds (`f = greet;`), so a call through the
    /// value can fill the defaults that routine declares.
    pub(crate) var_fn: HashMap<VarId, usize>,
    /// Every binding the resolver created, for the dump.
    pub(crate) symbols: SymbolTable,
    /// Names that stay dynamic: builtins, library functions, classes.
    pub(crate) unresolved: Vec<Unresolved>,
    /// The script libraries compiled into this program (empty unless the
    /// native backend resolved some). An `Import` naming one is accepted.
    pub(crate) script_libraries: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct HirFn {
    /// `<main>` for the top-level statements, `<lambda>` for an anonymous one.
    pub(crate) name: String,
    pub(crate) params: Vec<HirParam>,
    pub(crate) body: Vec<HirStmt>,
    /// The header line; `0` for the top level, which has none.
    pub(crate) line: usize,
    /// The return type annotation, when the function wrote one.
    pub(crate) return_type: Option<Type>,
    /// Names from enclosing functions this body reads (captured by value when
    /// the function value is created, exactly as `interp` does).
    pub(crate) captures: Vec<Capture>,
    /// A class's constructor: the function a `P(...)` call runs. Its argument
    /// count is the class header's, so a call with a different count is a
    /// broken program the backend refuses by name.
    pub(crate) constructor: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct HirParam {
    pub(crate) var: VarId,
    pub(crate) name: String,
    /// The default expression of a parameter that has one, already resolved.
    pub(crate) default: Option<HirExpr>,
    /// The parameter's type annotation, when it wrote one.
    pub(crate) ty: Option<Type>,
}

#[derive(Debug, Clone)]
pub(crate) enum HirStmt {
    /// A declaration or an assignment. `ty` is the type an eng declaration
    /// wrote, `op` the operator of a compound assignment (`+=`, `-=`, ...);
    /// both are `None` for a plain store.
    Store {
        var: VarId,
        ty: Option<Type>,
        op: Option<char>,
        value: HirExpr,
        line: usize,
    },
    /// `xs[i] = v` / `table[r, c] = v` -- writes through the binding that holds
    /// the collection, so no name is rebound.
    SetIndex {
        target: HirExpr,
        indices: Vec<HirExpr>,
        value: HirExpr,
        line: usize,
    },
    /// `xs[i] += 1`: the element is read once, the operator is applied, and
    /// the result is written back through the same index. The target and the
    /// indices are evaluated once, so a side effect in either happens once.
    SetIndexOp {
        target: HirExpr,
        indices: Vec<HirExpr>,
        op: char,
        amount: HirExpr,
        line: usize,
    },
    /// `object.field = value`.
    SetField {
        object: HirExpr,
        field: String,
        value: HirExpr,
        line: usize,
    },
    /// A fresh object of `class`, bound to `var`: the object a class's
    /// constructor fills before answering it.
    NewObject {
        var: VarId,
        class: String,
        line: usize,
    },
    Print {
        value: HirExpr,
        line: usize,
    },
    /// An expression whose value is discarded.
    Eval {
        value: HirExpr,
        line: usize,
    },
    If {
        branches: Vec<HirBranch>,
    },
    /// `switch (value) { case c: ... default: ... }`. The subject is evaluated
    /// once, then the case expressions in written order until one equals it;
    /// the first `default` arm runs only when none did. There is no
    /// fall-through, so at most one arm's body runs.
    Switch {
        subject: HirExpr,
        arms: Vec<HirArm>,
        line: usize,
    },
    /// `match (<value>) { ... }` and the Myanmar `ရွေးရန်` pattern form.
    Match {
        subject: HirExpr,
        arms: Vec<HirMatchArm>,
        line: usize,
    },
    /// `while`, and the C-style `for`: `step` runs after each body and before
    /// the next test, so a `continue` still runs it.
    While {
        cond: HirExpr,
        negate: bool,
        body: Vec<HirStmt>,
        step: Option<Box<HirStmt>>,
        line: usize,
    },
    Loop {
        body: Vec<HirStmt>,
        line: usize,
    },
    /// `<name> :<type> = loop { ... };` -- a loop whose value is the one its
    /// `break <value>` carries. The binding is seeded with its type's default
    /// before the body runs, so the body can accumulate into it.
    LoopValue {
        var: VarId,
        body: Vec<HirStmt>,
        line: usize,
    },
    /// A counted loop. `op` is how the counter advances (`+`, `-`, `*`, `/`),
    /// and it also picks the comparison: `+`/`*` count up, `-`/`/` down.
    ForRange {
        var: VarId,
        start: HirExpr,
        end: HirExpr,
        step: HirExpr,
        op: char,
        body: Vec<HirStmt>,
        line: usize,
        value_var: Option<VarId>,
    },
    /// A loop over a collection (or a number, which auto-ranges from 0).
    ForEach {
        var: VarId,
        iter: HirExpr,
        body: Vec<HirStmt>,
        line: usize,
        value_var: Option<VarId>,
    },
    Return {
        value: Option<HirExpr>,
        line: usize,
    },
    Break {
        value: Option<HirExpr>,
        line: usize,
    },
    Continue {
        line: usize,
    },
    /// `use` names the libraries a program may call, with the alias each one
    /// answers to (`... အဖြစ် r`). The backend resolves a call's library name
    /// through this list, so an alias reads as its library. A library the
    /// native backend does not compile is refused with `E177` at this line
    /// rather than letting the import disappear from the executable.
    Import {
        libs: Vec<(String, Option<String>)>,
        line: usize,
    },
    /// `<value> ကို <name> အမည်ဖြင့် ပစ်ပါ။` / `throw <value> as <name>;`
    Raise {
        identity: String,
        value: HirExpr,
        line: usize,
    },
    /// A run-time error with a sentence the build wrote, raised like a
    /// runtime routine's failure (no `E178` wrapper).
    Panic {
        identity: String,
        message: String,
        line: usize,
    },
    /// `စမ်းရန် ... ဖမ်းပါ ... နောက်ဆုံးတွင် ... ပြီး။`: a body with one optional
    /// catch clause and an optional `finally`. `catch_var` is declared by the
    /// lowering, so the clause's body reads it as an ordinary binding (the
    /// interpreter binds the raise's message there).
    TryCatch {
        try_body: Vec<HirStmt>,
        catch_err: Option<String>,
        catch_var: Option<VarId>,
        catch_body: Option<Vec<HirStmt>>,
        finally_body: Option<Vec<HirStmt>>,
        line: usize,
    },
    /// `[a, b] = <value>;` -- one name per item, in order. The value is
    /// evaluated once, then its items are bound. The interpreter accepts a
    /// list or a tuple and reports `E154`/`E155` otherwise; MIR models the
    /// whole statement, so the check happens where the program runs.
    Destructure {
        names: Vec<VarId>,
        value: HirExpr,
        line: usize,
    },
    /// `<name> :<type> = <value>`: the run-time half of the declaration's
    /// type rule. The value is already stored; this raises the interpreter's
    /// `E103` when the value's kind is not the declared type, at the line the
    /// declaration is written on.
    DeclCheck {
        var: VarId,
        name: String,
        type_name: String,
        line: usize,
    },
    /// A `pin` declaration whose name is already a binding: the interpreter
    /// raises `E105` where the declaration is written. The sentence is in
    /// `message`, so a clause for `E105` takes it.
    PinRedeclare {
        message: String,
        line: usize,
    },
    /// A write to a name declared with `pin`: the interpreter raises `E104`
    /// there, with the sentence `message` already written. MIR emits it as a
    /// run-time panic, so a clause for `E104` catches it and an uncaught one
    /// exits 1 exactly as interpreted.
    PinWrite {
        message: String,
        line: usize,
    },
    /// A statement the IR does not model yet, kept so nothing disappears
    /// silently. MIR refuses it with `E176`.
    Opaque {
        what: String,
        line: usize,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct HirArm {
    /// The `case` value, or `None` for `default:`.
    pub(crate) case: Option<HirExpr>,
    pub(crate) body: Vec<HirStmt>,
    pub(crate) line: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum HirPattern {
    Wildcard,
    Bind(VarId),
    Literal(HirExpr),
    Variant {
        enum_name: String,
        variant: String,
        args: Vec<HirPattern>,
    },
    Seq(Vec<HirPattern>),
    Or(Vec<HirPattern>),
}

#[derive(Debug, Clone)]
pub(crate) struct HirMatchArm {
    pub(crate) pattern: HirPattern,
    pub(crate) guard: Option<HirExpr>,
    pub(crate) body: Vec<HirStmt>,
    pub(crate) line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct HirMatchExprArm {
    pub(crate) pattern: HirPattern,
    pub(crate) guard: Option<HirExpr>,
    pub(crate) value: HirExpr,
    pub(crate) line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct HirBranch {
    /// `None` for the final `မဟုတ်လျှင်` / `else` branch.
    pub(crate) cond: Option<HirExpr>,
    /// True when the branch runs on a *false* condition (`မဖြစ်လျှင်`).
    pub(crate) negate: bool,
    pub(crate) body: Vec<HirStmt>,
    pub(crate) line: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum HirExpr {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    /// A binding the resolver tied to a declaration.
    Var(VarId),
    /// A name that stays dynamic: a builtin, a library function, a class.
    Name(String),
    /// A numeric literal the parser could not turn into a number (`1.2.3`).
    /// The interpreter reports `E047`, but only if it is evaluated.
    BadNum(String),
    /// `lhs <op> rhs`; the `usize` is the line of the operator, which a
    /// division or remainder needs for the interpreter's `E036`-`E039` text.
    Binary(char, Box<HirExpr>, Box<HirExpr>, usize),
    Compare(String, Box<HirExpr>, Box<HirExpr>),
    /// `&&` / `||`: short-circuiting, both sides `bool`.
    Logical(LogicalOp, Box<HirExpr>, Box<HirExpr>),
    Not(Box<HirExpr>),
    Neg(Box<HirExpr>),
    List(Vec<HirExpr>),
    Tuple(Vec<HirExpr>),
    Set(Vec<HirExpr>),
    Dict(Vec<(HirExpr, HirExpr)>),
    Index(Box<HirExpr>, Vec<HirExpr>),
    /// `object.field`, with the line of the `.` / `၏` so a missing field
    /// reports the interpreter's `E082`/`E083` on the same line.
    Field(Box<HirExpr>, String, usize),
    /// `{အတု <field>}` inside a string literal: a field read off the object a
    /// constructor is filling. It is its own node because a field that is not
    /// set yet raises interpolation's `E059`, not `E082`; `missing` is that
    /// sentence, built from the placeholder and its line.
    SelfField {
        base: Box<HirExpr>,
        field: String,
        missing: String,
    },
    /// `name(args)`: the parser's one call-shaped node, so this is a class
    /// construction, a user function or a builtin -- decided at run time.
    Call(String, Vec<HirExpr>),
    /// `name(args)` where `name` is a binding in scope: the callee is a value
    /// (a lambda, a named function bound earlier, a parameter), so the call
    /// goes through whatever it holds instead of a name lookup.
    CallValue(VarId, Vec<HirExpr>),
    LibCall {
        lib: String,
        func: String,
        args: Vec<HirExpr>,
        /// The source line, so the file library's run-time errors can carry
        /// the same `လိုင်း N` clause the interpreter writes.
        line: usize,
    },
    /// An anonymous function, by index into `HirProgram::functions`.
    Lambda(usize),
    /// `Enum.Variant` or `Enum.Variant(args)`: a tagged enum value. The
    /// backend builds an object whose class is the enum name, whose `variant`
    /// field is the variant name, and whose `arg0`, `arg1`, ... fields hold
    /// the payload values.
    EnumCtor {
        enum_name: String,
        variant: String,
        args: Vec<HirExpr>,
    },
    /// `<cond> ? <then> : <else>` (and its Myanmar spelling).
    Ternary(Box<HirExpr>, Box<HirExpr>, Box<HirExpr>),
    /// `needle in collection` -- the operator spelling of `contains`.
    Contains(Box<HirExpr>, Box<HirExpr>),
    /// `value သည် <type>` used as a value.
    IsType {
        value: Box<HirExpr>,
        ty: Type,
    },
    /// `value သည် ကိန်း`: the broad number test -- an int or a float, or
    /// text that reads as a number (the value model's conversion rule).
    IsNumber(Box<HirExpr>),
    /// `str(value)` and one `{…}` placeholder: the value's display text as a
    /// string. This is a form of its own rather than a `Call`, so a user
    /// function named `str` cannot shadow what interpolation means.
    ToStr(Box<HirExpr>),
    /// A library function named without calling it (`Tools.add`).
    LibFnRef {
        lib: String,
        func: String,
    },
    /// `request ၏ <url>`.
    HttpGet {
        lib: String,
        url: Box<HirExpr>,
    },
    /// Match used as a value: all arm values must have one type.
    Match {
        subject: Box<HirExpr>,
        arms: Vec<HirMatchExprArm>,
    },
    /// A for loop used as a value: its value is what a `break <value>` carries.
    ForLoop {
        stmt: Box<HirStmt>,
        value: VarId,
        line: usize,
    },
    /// Loop used as a value: its value is what a `break <value>` stores.
    Loop {
        var: VarId,
        body: Vec<HirStmt>,
        line: usize,
    },
    /// A run-time panic used as an expression: it raises `message` with
    /// `identity` at run time, so a catch clause takes it, and never produces
    /// a value.
    Panic {
        identity: String,
        message: String,
    },
    /// An expression the IR does not model yet. MIR refuses it with `E176`.
    Opaque(String),
}
