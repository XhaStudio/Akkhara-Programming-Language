//! x86-64 code generation for the native slice.
//!
//! The subset is deliberate and small: functions over `int`, `float`, `bool`
//! and string literals, with `move`, `+ - * % /`, comparisons, branches,
//! `print`, calls and `return`. Every value is one 64-bit word:
//!
//! | kind | in a slot |
//! | --- | --- |
//! | `int` | the signed value |
//! | `float` | the bits of the `f64` (SSE registers carry the same bits) |
//! | `bool` | `0` or `1` |
//! | `str` | the address of `{ length: u64, bytes... }` in `.data` |
//! | unit | `0`, and never read |
//!
//! The language has no types to read, so [`analyze`] works them out: a value's
//! kind comes from what is done with it (`%` means int, printing does not say,
//! passing it to a parameter that is used as an int means int), and the
//! answer is settled for the whole program at once so a call can teach its
//! callee's parameters. A value whose kind cannot be worked out is refused
//! rather than guessed. `%` of two ints is the int remainder and a `%` with a
//! float in it is the float one. An int and a float mix in arithmetic and in ordering
//! comparisons the way the interpreter does it -- the int is converted to a
//! float and the result is a float -- while `==` stays the interpreter's
//! structural comparison, where `1` and `1.0` are not equal.
//!
//! Comparing two strings is in the slice: `==`/`!=` compare their bytes and an
//! ordering compares them lexicographically, both through the runtime's
//! `rt_cmp_str`. The numeric builtins `abs`, `min` and `max` are too, because
//! their result's kind is the kind of their arguments: `abs` of an int is an
//! int and of a float a float, and `min`/`max` over ints stays an int (over
//! floats a float). The candidates of one `min`/`max` have to share a kind --
//! the interpreter would compare across int and float, but then the result's
//! kind depends on the values, which the slice cannot settle statically, so
//! that is refused instead of guessed. `floor`, `ceil` and `round` are in too:
//! each takes one number (an int is converted the way the interpreter converts
//! it) and returns the `int` its saturating `as i64` cast gives, so a NaN is 0
//! and anything at or past the ends of `i64` is `i64::MIN`/`i64::MAX`. A
//! builtin called with the wrong kind or number of arguments is refused with
//! the interpreter's own `E110`, because that is a broken program rather than a
//! construct outside the slice. `sqrt` is in too: it answers a float whatever
//! its argument is (an int is converted to a double first, the way the
//! interpreter's `as_f64` does), and a negative value is the interpreter's
//! `E111` -- its sentence quotes the offending number, so the runtime renders
//! that number with the writer `print` uses, writes the sentence and exits 1,
//! without the line clause a compiled call cannot carry. A collection literal (`list`/`tuple`/`set`/`dict`)
//! is in the slice, with indexing, `len`, printing, writing into an element and
//! iterating, all through the native collection runtime. `push`/`append` and
//! `reverse` are in too: `push` appends one value to the list a variable names
//! (its descriptor is replaced by the runtime's copy, so a second binding keeps
//! its own contents) and answers the new length, while `reverse` answers a
//! fresh list or tuple in the opposite order -- writing it back when the
//! argument is a list variable, exactly as the interpreter's in-place reversal
//! does, and leaving a tuple binding alone. `pop`, `insert`, `remove` and
//! `sort` complete the list mutators: each works on a copy the runtime builds
//! and rebinds, `pop`/`remove` answer the element they dropped, `insert`
//! answers the new length, and `sort` is a stable insertion sort over ints,
//! floats or strings. A call carries no span, so the run-time failures these
//! can hit (`E110` for an empty pop, `E049` for a position outside the list)
//! are written without the interpreter's line clause, the same rule the
//! arithmetic panics follow. `slice(xs, start[, end])` answers a fresh list of
//! the elements between two positions: both ends clamp to the length, a start
//! past the end is an empty result, and a negative end is the interpreter's
//! `E110` panic (without the line clause a call cannot carry). `trim(text)`
//! drops the Unicode whitespace at either end: the runtime's `rt_trim_str`
//! walks the UTF-8 backwards and forwards and `rt_ws_len` recognises the
//! scalars `char::is_whitespace` names, so the interpreter's `str::trim` is
//! reproduced exactly and a Myanmar syllable is never cut. `lower(text)` is
//! that runtime's mapping table again, with Unicode's `Final_Sigma` rule: a
//! word-final capital sigma becomes `ς` and one inside a word stays `σ`, which
//! `rt_lower_str` decides from the scalars around each sigma, so `ΑΣ` is `ας`
//! exactly as `str::to_lowercase` answers. Text reverse, a
//! `push` whose value does not fit the list's element shape, a sort of any
//! other element kind, and a slice of text (its characters need the Unicode
//! tables) are refused rather than guessed. Anything else -- a closure, a class -- is refused with `E177`,
//! naming the item. Refusing is what keeps the backend
//! honest: a construct it cannot emit must never become silently different
//! code.
//!
//! A raise (`ပစ်ပါ` / `throw`) and the try/catch clause that handles it are in
//! the slice. The message has to be a string (it is what a catch clause binds
//! and what an uncaught raise prints), and a pending raise travels back through
//! the generated functions -- the runtime keeps its identity, prefix and
//! message in three data slots -- so a call that raises is handled by the same
//! clause a raise written at the call site would reach. `<main>` prints the
//! interpreter's `E178` line to stderr and exits 1 when nothing catches it.

mod dispatch;
pub(crate) mod encode;
mod gen;
mod inst;
mod regalloc;
mod sel;

pub(crate) use inst::{Code, CC_E, CC_NE, CC_NS};
pub(crate) use inst::{R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
/// The heap's first chunk: a runtime test that assembles its own program lays
/// the heap out exactly as `compile` does.
#[cfg(test)]
pub(crate) use gen::ARENA_SIZE;
pub(crate) use gen::{function_label, Data, Image, Import};
pub(crate) use sel::compile;

use std::collections::{HashMap, HashSet};

use crate::ir::mir::*;
use crate::scope::symbol::VarId;
use crate::shared::errors::{
    insert_args_needed_detail, list_needed_detail, push_value_needed_detail,
    remove_index_needed_detail, reverse_arg_needed_detail, reverse_value_needed_detail,
    LIST_ONLY_NEEDED, PUSH_NEEDS_LIST_VARIABLE,
};

/// The type of one value in the slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Int,
    Float,
    Bool,
    Str,
    List,
    Tuple,
    Set,
    Dict,
    /// An object: the value a class's constructor answers and the three
    /// library value types carry. A field read off one is `Dynamic`, because
    /// what a field holds is only known when the program runs.
    Object,
    /// An element whose kind is not the same from one position to the next.
    ///
    /// The runtime descriptor already carries a tag beside every element word,
    /// so a collection can hold a mixture of kinds; this marker is the
    /// *element* shape of such a collection, never the kind of a value. A
    /// collection whose element shape is `Dynamic` can be built, printed,
    /// compared, copied, lengthened and written into, but an element read out
    /// of it has no static kind and is refused where it is read.
    Dynamic,
    /// `null`: the one kind that is nothing but its tag. Its word is zero, so
    /// it compares equal to another `null` and to nothing else -- and a
    /// comparison against a float is answered from the kinds, because `0.0`
    /// keeps the same zero word.
    Null,
    /// A function value: the address of a routine, or of a closure descriptor
    /// whose first word is that address. Which routines a value may hold is
    /// tracked beside the kind, so a call's arity and result are known.
    Fn,
}

impl Kind {
    /// Whether this kind is a number, which is what `+ - * /`, ordering
    /// comparisons and `abs`/`min`/`max` accept (mixing the two promotes to
    /// float, except in the builtins, which need one kind).
    fn is_number(self) -> bool {
        matches!(self, Kind::Int | Kind::Float)
    }

    /// Whether this kind is one of the four collection descriptors the
    /// runtime emits.
    fn is_collection(self) -> bool {
        matches!(self, Kind::List | Kind::Tuple | Kind::Set | Kind::Dict)
    }
}

/// A builtin the backend emits itself, rather than one the interpreter's
/// `call_builtin` handles. Only the ones whose result kind follows from their
/// arguments are here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Abs,
    Min,
    Max,
    Floor,
    Ceil,
    Round,
    /// `sqrt`: a number's square root, always as a float.
    Sqrt,
    Len,
    /// `push`/`append`: append one value to a list variable's descriptor and
    /// answer the new length.
    Push,
    /// `reverse`: a fresh descriptor with the elements in the opposite order.
    Reverse,
    /// `pop`: drop the last element and answer it.
    Pop,
    /// `insert`: insert one value at a position and answer the new length.
    Insert,
    /// `remove`: drop the element at a position and answer it.
    Remove,
    /// `sort`: a fresh list in ascending order.
    Sort,
    /// `str`/`စာ`/`စာသား`: an int, float, bool or string as its display text.
    Str,
    /// `int`/`ကိန်းပြည့်`: convert to an integer.
    Int,
    /// `float`/`ဒဿမ`/`ဒဿမကိန်း`: convert to a float.
    Float,
    /// `bool`/`ဘူလ်`/`ဘူးလ်`/`ဘူ`: convert to a boolean.
    Bool,
    /// `ကိန်း`/`digits`: a numeric value as int or float.
    Num,
    /// `keys`: a dict's keys, in insertion order, as a list.
    Keys,
    /// `values`: a dict's values, in insertion order, as a list.
    Values,
    /// `entries`: a dict's `(key, value)` pairs, in insertion order, as a
    /// list of tuples.
    Entries,
    /// `sum`: the total of a list, tuple or set of numbers.
    Sum,
    /// `slice`: a fresh list of a collection's elements between two positions.
    Slice,
    /// `contains`: whether text holds a substring, or a collection holds a
    /// value (for a dict, whether it holds a key).
    Contains,
    /// `join`: a collection's elements spelled as text, with a separator
    /// between them.
    Join,
    /// `split`: the pieces of text between its separators, as a list.
    Split,
    /// `starts_with`/`ends_with`: whether text begins (or ends) with another
    /// piece of text.
    StartsWith,
    EndsWith,
    /// `replace`: the text with every occurrence of one piece replaced by
    /// another.
    Replace,
    /// `enumerate`: one `(index, value)` tuple per element, as a list.
    Enumerate,
    /// `find`/`index_of`: the cluster index of the first occurrence of one
    /// text in another, or -1.
    Find,
    /// `trim`: text without its leading and trailing Unicode whitespace.
    Trim,
    /// `upper`: text with every scalar replaced by its Unicode uppercase
    /// mapping (`str::to_uppercase`).
    Upper,
    /// `lower(text)` -- text with every scalar's lowercase mapping, with the
    /// `Final_Sigma` rule applied to a capital sigma.
    Lower,
    /// `input(prompt)`: one line of console input, as text.
    Input,
}

/// The builtin called `name`, if the slice emits it. A user function of the
/// same name wins over this, exactly as it does in the interpreter.
pub(crate) fn builtin(name: &str) -> Option<Builtin> {
    match name {
        "abs" => Some(Builtin::Abs),
        "min" => Some(Builtin::Min),
        "max" => Some(Builtin::Max),
        "floor" => Some(Builtin::Floor),
        "ceil" => Some(Builtin::Ceil),
        "round" => Some(Builtin::Round),
        "sqrt" => Some(Builtin::Sqrt),
        "len" => Some(Builtin::Len),
        "push" | "append" => Some(Builtin::Push),
        "reverse" => Some(Builtin::Reverse),
        "pop" => Some(Builtin::Pop),
        "insert" => Some(Builtin::Insert),
        "remove" => Some(Builtin::Remove),
        "sort" => Some(Builtin::Sort),
        "str" | "စာ" | "စာသား" => Some(Builtin::Str),
        "int" | "ကိန်းပြည့်" => Some(Builtin::Int),
        "float" | "ဒဿမ" | "ဒဿမကိန်း" => Some(Builtin::Float),
        "bool" | "ဘူလ်" | "ဘူးလ်" | "ဘူ" => Some(Builtin::Bool),
        "ကိန်း" | "digits" => Some(Builtin::Num),
        "keys" => Some(Builtin::Keys),
        "values" => Some(Builtin::Values),
        "entries" => Some(Builtin::Entries),
        "sum" => Some(Builtin::Sum),
        "slice" => Some(Builtin::Slice),
        "contains" => Some(Builtin::Contains),
        "join" => Some(Builtin::Join),
        "split" => Some(Builtin::Split),
        "starts_with" => Some(Builtin::StartsWith),
        "ends_with" => Some(Builtin::EndsWith),
        "replace" => Some(Builtin::Replace),
        "enumerate" => Some(Builtin::Enumerate),
        "find" | "index_of" => Some(Builtin::Find),
        "trim" => Some(Builtin::Trim),
        "upper" => Some(Builtin::Upper),
        "lower" => Some(Builtin::Lower),
        "input" => Some(Builtin::Input),
        _ => None,
    }
}

/// Refuse a construct by name. Every rejection in this module goes through
/// here, so the diagnostic always says what was not supported. The wording
/// itself lives in the shared error layer; both engines read it from there.
pub(crate) fn unsupported(what: &str) -> String {
    crate::shared::errors::native_unsupported(what)
}

/// The interpreter's `E110` for a builtin called with the wrong number or kind
/// of arguments, with the wording it uses. Compiled code carries no spans, so
/// the line number is left out, the way the `E036`/`E037`/`E038` panics are.
fn builtin_error(name: &str, detail: &str) -> String {
    crate::shared::errors::builtin_error(None, name, detail)
}

/// `E110` for a builtin that takes exactly one argument.
fn one_arg_error(name: &str, count: usize) -> String {
    builtin_error(name, &crate::shared::errors::one_arg_needed_detail(count))
}

/// `E110` for a builtin that needs a number.
fn number_error(name: &str, kind: Kind) -> String {
    builtin_error(
        name,
        &crate::shared::errors::number_needed_detail(kind.mm_name()),
    )
}

/// One function, typed: the kind of every temporary and binding, and the
/// signature its callers have to match.
#[derive(Debug, Default)]
pub(crate) struct Typed {
    pub(crate) temps: HashMap<Temp, Kind>,
    pub(crate) vars: HashMap<VarId, Kind>,
    /// The shape of what a collection holds (see [`Shape`]): a list's or a
    /// set's elements, a dict's values, or a tuple's positions. Absence means
    /// nothing is settled yet.
    pub(crate) elems: HashMap<Temp, Shape>,
    pub(crate) var_elems: HashMap<VarId, Shape>,
    /// Which routines each temporary's function value may be. A set, because
    /// one call site can pass two different lambdas to the same parameter.
    pub(crate) fns: HashMap<Temp, std::collections::BTreeSet<usize>>,
    /// The same, for a binding.
    pub(crate) var_fns: HashMap<VarId, std::collections::BTreeSet<usize>>,
    /// What callers have passed for each parameter's function value.
    learned_fns: Vec<Option<std::collections::BTreeSet<usize>>>,
    /// Which routines a returned function value may be.
    pub(crate) result_fns: std::collections::BTreeSet<usize>,
    /// Resolved once the fixpoint has settled, for the code generator.
    pub(crate) fn_shapes: HashMap<Temp, FnShape>,
    pub(crate) var_fn_shapes: HashMap<VarId, FnShape>,
    /// The text `print`/`str` writes for a function value whose routine is the
    /// only one it can hold: a named function's name, or `<fn>` for a lambda.
    /// A value that may hold two routines has no single name, so it stays
    /// refused instead of printing one of them.
    pub(crate) fn_labels: HashMap<Temp, String>,
    pub(crate) var_fn_labels: HashMap<VarId, String>,
    /// What callers have told each parameter, while the fixpoint runs.
    learned: Vec<Option<Kind>>,
    /// The element shape callers have told each parameter, while the fixpoint
    /// runs.
    learned_elems: Vec<Option<Shape>>,
    /// The binding of each declared parameter, in order.
    pub(crate) param_vars: Vec<VarId>,
    /// One settled kind per declared parameter, in order.
    pub(crate) params: Vec<Kind>,
    /// One settled element shape per declared parameter, in order. `None` when
    /// the parameter is not a collection or its elements are unknown.
    pub(crate) param_elems: Vec<Option<Shape>>,
    /// `Some` when the function returns a value, `None` for unit.
    pub(crate) result: Option<Kind>,
    /// The element shape of the returned collection, when the function returns
    /// a collection whose elements are known.
    pub(crate) result_elems: Option<Shape>,
}

/// Every function of a program, typed, plus the name of each.
#[derive(Debug, Default)]
pub(crate) struct TypedProgram {
    pub(crate) functions: Vec<Typed>,
    pub(crate) names: Vec<String>,
    /// How many parameters and captures each routine takes, by index.
    pub(crate) fn_meta: Vec<FnMeta>,
    /// The libraries the program imported, with their aliases, so a library
    /// call's name is resolved the way the interpreter resolves it.
    pub(crate) libraries: Vec<(String, Option<String>)>,
    /// Every `(function, parameter)` that receives the request object: the
    /// first parameter of each route's handler, as the route table names it.
    /// A field read on one of these has a static kind (`request_field_kind`).
    pub(crate) request_params: Vec<(usize, VarId)>,
}

/// What every call of a routine has to get right, whatever value it arrives
/// through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FnMeta {
    pub(crate) arity: usize,
    /// The parameters without a default: the fewest a call may supply. Equal
    /// to `arity` when the function has no default parameters.
    pub(crate) required: usize,
    pub(crate) captures: usize,
    /// A class's constructor: a call with a different argument count is a
    /// broken program, refused by name.
    pub(crate) constructor: bool,
}

/// A function value's calling convention, resolved once the results have
/// settled: what a `CallValue` has to check and what it produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FnShape {
    pub(crate) arity: usize,
    /// The parameters without a default: the fewest a call may supply.
    pub(crate) required: usize,
    pub(crate) captures: usize,
    /// `Some` when the routine returns a value.
    pub(crate) result: Option<Kind>,
}

impl TypedProgram {
    /// The index of the function called `name`, if this program defines it.
    pub(crate) fn index_of(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|candidate| candidate == name)
    }
}

/// A name for an instruction, used when it is outside the slice.
fn name_instruction(instruction: &MirInst) -> &'static str {
    match instruction {
        MirInst::LibCall { .. } => "a library call",
        MirInst::Index { .. } => "an index",
        MirInst::Field { .. } => "a field access",
        MirInst::NewObject { .. } => "a new object",
        MirInst::HttpGet { .. } => "an HTTP get",
        MirInst::List { .. } => "a list",
        MirInst::Tuple { .. } => "a tuple",
        MirInst::Set { .. } => "a set",
        MirInst::Dict { .. } => "a dict",
        MirInst::IsType { .. } | MirInst::IsNumber { .. } => "a type test",
        MirInst::Items { .. } => "iteration",
        MirInst::Len { .. } => "len()",
        MirInst::ToStr { .. } => "str()",
        MirInst::StoreIndex { .. } => "a store into an element",
        MirInst::StoreField { .. } => "a store into a field",
        MirInst::Destructure { .. } => "a destructuring assignment",
        MirInst::CallValue { .. } => "a call through a value",
        MirInst::Call { .. }
        | MirInst::Binary { .. }
        | MirInst::Compare { .. }
        | MirInst::Move { .. }
        | MirInst::Not { .. }
        | MirInst::Neg { .. }
        | MirInst::StoreVar { .. }
        | MirInst::Eval(_)
        | MirInst::Print(_)
        | MirInst::Panic { .. }
        | MirInst::EngDeclCheck { .. }
        | MirInst::SetError { .. }
        | MirInst::ErrorMatches { .. }
        | MirInst::BindError { .. }
        | MirInst::ClearError
        | MirInst::GuardZero { .. }
        | MirInst::CheckError { .. } => "an expression",
    }
}

/// How many arguments travel in registers. Additional arguments travel on the
/// stack, one word each, in order.
pub(crate) const MAX_ARGS: usize = 6;

/// Work out the kind of every value in every function, or refuse the program.
///
/// The pass runs to a fixpoint: each round reads what it already knows and
/// learns more, so a call site can tell a callee's parameter what it holds.
/// Nothing is assumed from the order functions are written in, which is why
/// forward references work.
pub(crate) fn analyze(program: &MirProgram) -> Result<TypedProgram, String> {
    if program.functions.is_empty() {
        return Err(unsupported("a program with no main"));
    }
    let names: Vec<String> = program
        .functions
        .iter()
        .map(|function| function.name.clone())
        .collect();
    let functions = program
        .functions
        .iter()
        .map(|function| Typed {
            learned: vec![None; function.params.len()],
            learned_elems: vec![None; function.params.len()],
            learned_fns: vec![None; function.params.len()],
            param_vars: function.params.clone(),
            ..Typed::default()
        })
        .collect();
    let fn_meta: Vec<FnMeta> = program
        .functions
        .iter()
        .map(|function| FnMeta {
            arity: function.params.len(),
            required: function.required,
            captures: function.captures.len(),
            constructor: function.constructor,
        })
        .collect();
    let mut typed = TypedProgram {
        functions,
        names,
        fn_meta,
        libraries: program.libraries.clone(),
        request_params: Vec::new(),
    };
    // A route names its handler, so that function's first parameter is the one
    // `serve` hands the request to. The object it is given has seven known
    // fields, so a handler can read `req ၏ လမ်း` and its params instead of
    // treating every field as a dynamic pair. The routes are read out of the
    // MIR here through the same scanner `compile` uses: every registration
    // names its handler, whether its path is written out or computed while the
    // program runs.
    for handler in crate::backend::routes::handlers(program) {
        let Some(index) = typed.names.iter().position(|name| *name == handler) else {
            continue;
        };
        let Some(param) = program.functions[index].params.first().copied() else {
            continue;
        };
        if !typed.request_params.contains(&(index, param)) {
            typed.request_params.push((index, param));
        }
        learn_var(&mut typed.functions[index].vars, param, Kind::Object)?;
    }
    for (index, function) in program.functions.iter().enumerate() {
        if index == 0 && !function.params.is_empty() {
            return Err(unsupported("a `<main>` with parameters"));
        }
        for block in &function.blocks {
            if index == 0 {
                // The interpreter reports `E108` when the top-level program
                // returns; compiled code would just exit. Refuse the shape
                // instead of building a program that exits differently.
                if let Some(Terminator::Return(_)) = &block.term {
                    return Err(unsupported("a return from the top-level program"));
                }
            }
        }
    }

    loop {
        // `true` once the last round learned something new.
        let mut changed = true;
        let mut rounds = 0;
        while changed {
            changed = false;
            rounds += 1;
            if rounds > 64 {
                // The rules either settle or contradict each other; a loop here
                // would mean a bug, not a program that needs more rounds.
                return Err(unsupported("this program's value kinds do not settle"));
            }

            // A captured binding's kind is the kind the binding has in the
            // frame that declares it: `VarId` is program-wide, so the enclosing
            // function's entry is the one to read. This runs every round, so a
            // kind learned after the capturing body was first walked reaches it.
            for (index, function) in program.functions.iter().enumerate() {
                for var in &function.captures {
                    let from_outer = typed
                        .functions
                        .iter()
                        .enumerate()
                        .filter(|(other, _)| *other != index)
                        .find_map(|(_, typed_fn)| typed_fn.vars.get(var).copied());
                    if let Some(kind) = from_outer {
                        changed |= learn_var(&mut typed.functions[index].vars, *var, kind)?;
                    }
                }
            }
            for (index, function) in program.functions.iter().enumerate() {
                for block in &function.blocks {
                    for instruction in &block.insts {
                        let mut typed_fn = std::mem::take(&mut typed.functions[index]);
                        let learned =
                            learn_instruction(instruction, &mut typed_fn, &mut typed, index);
                        typed.functions[index] = typed_fn;
                        changed |= learned?;
                    }
                    if let Some(Terminator::Return(Some(value))) = &block.term {
                        if let Some(kind) = kind_of(value, &typed.functions[index]) {
                            let result = &mut typed.functions[index];
                            if result.result != Some(kind) {
                                // A dynamic return covers a settled one: a
                                // callee whose parameter receives several
                                // element shapes returns what the tag says.
                                if let Some(merged) = result
                                    .result
                                    .and_then(|existing| widen_kind(existing, kind))
                                {
                                    if result.result != Some(merged) {
                                        result.result = Some(merged);
                                        changed = true;
                                    }
                                } else if result.result.is_some() {
                                    // A function that returns both a value and,
                                    // on another path, nothing cannot keep one
                                    // contract.
                                    return Err(unsupported(&format!(
                                        "the function `{}` returning values of two kinds",
                                        program.functions[index].name
                                    )));
                                } else {
                                    result.result = Some(kind);
                                    changed = true;
                                }
                            }
                        }
                        // A returned function value carries its routines to
                        // the caller, so `add5 = adder(5)` can be called.
                        if kind_of(value, &typed.functions[index]) == Some(Kind::Fn) {
                            if let Some(set) = fn_set(value, &typed.functions[index]) {
                                let before = typed.functions[index].result_fns.len();
                                typed.functions[index].result_fns.extend(set);
                                if typed.functions[index].result_fns.len() != before {
                                    changed = true;
                                }
                            }
                        }
                        // A returned collection's element shape is what a
                        // caller reads through the result, so it settles here
                        // the same way a parameter's shape does.
                        if let Some(shape) = elems_of(value, &typed.functions[index]) {
                            let result = &mut typed.functions[index];
                            match result.result_elems.clone() {
                                Some(existing) => match merge_shapes(&existing, &shape) {
                                    Some(merged) if merged != existing => {
                                        result.result_elems = Some(merged);
                                        changed = true;
                                    }
                                    Some(_) => {}
                                    None => {
                                        return Err(unsupported(&format!(
                                            "the function `{}` returning a {} on one path and a {} on another",
                                            program.functions[index].name,
                                            shape_name(&existing),
                                            shape_name(&shape)
                                        )))
                                    }
                                },
                                None => {
                                    result.result_elems = Some(shape);
                                    changed = true;
                                }
                            }
                        }
                    }
                    // A branch condition is the interpreter's `bool` rule:
                    // a collection pointer or a number is E043, not truthy.
                    if let Some(Terminator::Branch { cond, .. }) = &block.term {
                        match kind_of(cond, &typed.functions[index]) {
                            // Every settled kind compiles. Only a bool is
                            // accepted when the program runs; any other kind
                            // raises the value model's `E043` with its name.
                            Some(_) => {}
                            None => {
                                let mut typed_fn = std::mem::take(&mut typed.functions[index]);
                                changed |= learn_operand(cond, Kind::Bool, &mut typed_fn)?;
                                typed.functions[index] = typed_fn;
                            }
                        }
                    }
                }
            }
        }
        // Nothing else contradicts anything, so whatever is still unlabelled
        // is the default numeric kind: `a + b` with two bare names is the
        // interpreter's int arithmetic unless a float says otherwise. That
        // can unlock more learning, so go round again.
        if !default_numbers(program, &mut typed) {
            break;
        }
    }

    // A call through a value whose routine returns nothing has no value to
    // give: the interpreter reports `E114`, so a compiled program refuses the
    // shape instead of handing back whatever the routine left in a register.
    for (index, function) in program.functions.iter().enumerate() {
        for block in &function.blocks {
            for instruction in &block.insts {
                if let MirInst::CallValue { callee, .. } = instruction {
                    if let Some(set) =
                        fn_set(callee, &typed.functions[index]).filter(|set| set.len() == 1)
                    {
                        // `E114` and `E033` name the routine. A lambda
                        // answers the interpreter's `fn()`; a named
                        // function answers its own name.
                        let callee_index = *set.iter().next().expect("one routine");
                        let name = match typed.names.get(callee_index) {
                            Some(name) if name != "<lambda>" => name.clone(),
                            _ => "fn()".to_string(),
                        };
                        match callee {
                            Operand::Temp(temp) => {
                                typed.functions[index].fn_labels.insert(*temp, name);
                            }
                            Operand::Var(var) => {
                                typed.functions[index].var_fn_labels.insert(*var, name);
                            }
                            _ => {}
                        }
                    }
                }
                // `print`/`str` of a function value: its text is the routine's
                // label, which is only known when the value can hold exactly
                // one routine. A value that may hold two has no single name.
                if let MirInst::Print(value) | MirInst::ToStr { value, .. } = instruction {
                    if kind_of(value, &typed.functions[index]) == Some(Kind::Fn) {
                        // The label is known from this function's own fixed
                        // point; take the function out so the program's names
                        // can be read beside it.
                        let mut typed_fn = std::mem::take(&mut typed.functions[index]);
                        let label = remember_fn_label(value, &mut typed_fn, &typed);
                        typed.functions[index] = typed_fn;
                        label?;
                    }
                }
                // A file write spells its value with the display rules, so a
                // function value's label is needed there too.
                if let MirInst::LibCall {
                    lib,
                    func,
                    args,
                    ..
                } = instruction
                {
                    if matches!(func.as_str(), "write" | "append" | "ရေး" | "ထပ်")
                        && crate::stdlib::resolve_library(lib, &program.libraries)
                            .is_some_and(|canonical| canonical == "file")
                    {
                        if let Some(value) = args.get(1) {
                            if kind_of(value, &typed.functions[index]) == Some(Kind::Fn) {
                                let mut typed_fn =
                                    std::mem::take(&mut typed.functions[index]);
                                let label = remember_fn_label(value, &mut typed_fn, &typed);
                                typed.functions[index] = typed_fn;
                                label?;
                            }
                        }
                    }
                }
            }
        }
    }

    // Each function value's set of routines becomes the calling convention the
    // code generator emits, now that every result has settled.
    for index in 0..typed.functions.len() {
        let sets: Vec<(Temp, std::collections::BTreeSet<usize>)> = typed.functions[index]
            .fns
            .iter()
            .map(|(temp, set)| (*temp, set.clone()))
            .collect();
        let mut shapes = Vec::with_capacity(sets.len());
        for (temp, set) in sets {
            shapes.push((temp, fn_shape(&typed, &set)?));
        }
        let var_sets: Vec<(VarId, std::collections::BTreeSet<usize>)> = typed.functions[index]
            .var_fns
            .iter()
            .map(|(var, set)| (*var, set.clone()))
            .collect();
        let mut var_shapes = Vec::with_capacity(var_sets.len());
        for (var, set) in var_sets {
            var_shapes.push((var, fn_shape(&typed, &set)?));
        }
        typed.functions[index].fn_shapes = shapes.into_iter().collect();
        typed.functions[index].var_fn_shapes = var_shapes.into_iter().collect();
    }

    // Every parameter and every value the generated code will read has to have
    // a kind now, and every function has to return on every path the same way.
    for (index, function) in program.functions.iter().enumerate() {
        let typed_fn = &mut typed.functions[index];
        let mut params = Vec::with_capacity(function.params.len());
        for (position, param) in function.params.iter().enumerate() {
            let from_body = typed_fn.vars.get(param).copied();
            let from_callers = typed_fn.learned.get(position).copied().flatten();
            let kind = match (from_body, from_callers) {
                (Some(body), Some(callers)) if body != callers => {
                    widen_kind(body, callers).unwrap_or(Kind::Dynamic)
                }
                (Some(kind), _) | (_, Some(kind)) => kind,
                (None, None) if is_read(function, *param) => {
                    return Err(unsupported(&format!(
                        "parameter #{} of `{}` (nothing shows whether it is int, float, bool or string)",
                        position + 1,
                        function.name
                    )))
                }
                // A parameter nothing reads carries no value anyone can see,
                // so one word of any kind will do.
                (None, None) => Kind::Int,
            };
            params.push(kind);
            // Record it as the binding's kind too, so the slot allocator and
            // the reads below see a settled parameter.
            typed_fn.vars.insert(*param, kind);
        }
        typed_fn.params = params;
        typed_fn.learned.clear();
        // The element shape of a collection parameter comes from both sides:
        // what the body reads or writes through it, and what its call sites
        // pass. They have to agree, and the settled shape is recorded on the
        // binding so the reads below and the slot allocator see it.
        typed_fn.param_elems.clear();
        for (position, param) in function.params.iter().enumerate() {
            let from_body = typed_fn.var_elems.get(param).cloned();
            let from_callers = typed_fn.learned_elems.get(position).cloned().flatten();
            // A body that reads one element kind and call sites that pass
            // another do not disagree: every element carries its own tag, so
            // the two widen to `Mixed` and the read has no static kind. This
            // is how one parameter serves a list of text and a list of int.
            let shape = match (from_body, from_callers) {
                (Some(body), Some(callers)) => Some(widen_shape(&body, &callers)),
                (body, callers) => body.or(callers),
            };
            if let Some(shape) = &shape {
                typed_fn.var_elems.insert(*param, shape.clone());
            }
            typed_fn.param_elems.push(shape);
        }
        let mut returns_value = false;
        let mut returns_nothing = false;
        for block in &function.blocks {
            match &block.term {
                Some(Terminator::Return(Some(_))) => returns_value = true,
                Some(Terminator::Return(None)) => returns_nothing = true,
                _ => {}
            }
        }
        if returns_value && returns_nothing {
            return Err(unsupported(&format!(
                "the function `{}` returning a value on one path and nothing on another",
                function.name
            )));
        }
        // A caller that uses the result of a function that never returns one
        // would be reading a value that does not exist.
        if typed_fn.result.is_some() && !returns_value {
            return Err(unsupported(&format!(
                "the result of the function `{}` (it returns nothing)",
                function.name
            )));
        }
        for block in &function.blocks {
            for instruction in &block.insts {
                // A constructor or method called with the wrong argument count
                // compiles and raises E033 at run time; its arguments are never
                // passed, so a value only named there needs no kind here.
                let wrong_class_call = match instruction {
                    MirInst::Call { name, args, .. } => program
                        .functions
                        .iter()
                        .find(|candidate| candidate.name == *name)
                        .is_some_and(|callee| {
                            args.len() != callee.params.len()
                                && (callee.constructor || name.contains('.'))
                        }),
                    _ => false,
                };
                // A mutating builtin whose first argument is not a variable
                // compiles and raises `E110` at run time; its arguments are
                // never evaluated, so their kinds need not be known here.
                let wrong_receiver_builtin = match instruction {
                    MirInst::Call { name, args, .. } => {
                        matches!(
                            builtin(name),
                            Some(
                                Builtin::Push
                                    | Builtin::Pop
                                    | Builtin::Insert
                                    | Builtin::Remove
                                    | Builtin::Sort
                            )
                        ) && args
                            .first()
                            .is_some_and(|base| !matches!(base, Operand::Var(_)))
                    }
                    _ => false,
                };
                if wrong_class_call || wrong_receiver_builtin {
                    continue;
                }
                for operand in read_operands(instruction) {
                    // A discarded value may be the unit of a call; nothing
                    // reads it, so its kind does not matter.
                    if matches!(instruction, MirInst::Eval(_)) {
                        continue;
                    }
                    match operand {
                        Operand::Const(_) => {}
                        Operand::Temp(temp) => {
                            if !typed_fn.temps.contains_key(temp) {
                                return Err(unsupported(&format!(
                                    "the value in t{} (its kind could not be worked out)",
                                    temp
                                )));
                            }
                        }
                        Operand::Var(var) => {
                            if !typed_fn.vars.contains_key(var) {
                                return Err(unsupported(&format!(
                                    "the binding {} (nothing shows whether it is int, float, bool or string)",
                                    var
                                )));
                            }
                        }
                        Operand::Name(name) => {
                            return Err(unsupported(&format!("the run-time name \"{}\"", name)))
                        }
                        // A function literal is typed by its own index.
                        Operand::Fn(_) => {}
                    }
                }
            }
        }
    }
    Ok(typed)
}

fn callee_params(program: &TypedProgram, typed: &Typed, callee: usize, index: usize) -> usize {
    if callee == index {
        typed.learned.len()
    } else {
        program.functions[callee].learned.len()
    }
}

fn callee_param(
    program: &TypedProgram,
    typed: &Typed,
    callee: usize,
    index: usize,
    position: usize,
) -> Option<Kind> {
    if callee == index {
        typed.learned.get(position).copied().flatten()
    } else {
        program.functions[callee]
            .learned
            .get(position)
            .copied()
            .flatten()
    }
}

fn set_callee_param(
    program: &mut TypedProgram,
    typed: &mut Typed,
    callee: usize,
    index: usize,
    position: usize,
    kind: Kind,
    name: &str,
) -> Result<bool, String> {
    let slot = if callee == index {
        &mut typed.learned[position]
    } else {
        &mut program.functions[callee].learned[position]
    };
    match *slot {
        Some(existing) if existing != kind => {
            // One parameter used at two kinds is a dynamic parameter: every
            // caller's value is boxed with its own tag, and the body reads
            // that tag where the kind matters.
            let merged = widen_kind(existing, kind).unwrap_or(Kind::Dynamic);
            if merged != existing {
                *slot = Some(merged);
                Ok(true)
            } else {
                Ok(false)
            }
        }
        Some(_) => Ok(false),
        None => {
            *slot = Some(kind);
            Ok(true)
        }
    }
}

fn set_callee_param_fns(
    program: &mut TypedProgram,
    typed: &mut Typed,
    callee: usize,
    index: usize,
    position: usize,
    set: &std::collections::BTreeSet<usize>,
) -> Result<bool, String> {
    let slot = if callee == index {
        &mut typed.learned_fns[position]
    } else {
        &mut program.functions[callee].learned_fns[position]
    };
    match slot {
        Some(existing) => {
            let before = existing.len();
            existing.extend(set.iter().copied());
            Ok(existing.len() != before)
        }
        None => {
            *slot = Some(set.clone());
            Ok(true)
        }
    }
}

fn callee_result(
    program: &TypedProgram,
    typed: &Typed,
    callee: usize,
    index: usize,
) -> Option<Kind> {
    if callee == index {
        typed.result
    } else {
        program.functions[callee].result
    }
}

fn set_callee_result(
    program: &mut TypedProgram,
    typed: &mut Typed,
    callee: usize,
    index: usize,
    kind: Kind,
    name: &str,
) -> Result<bool, String> {
    let slot = if callee == index {
        &mut typed.result
    } else {
        &mut program.functions[callee].result
    };
    match *slot {
        Some(existing) if existing != kind => Err(unsupported(&format!(
            "`{}` returning a {} but used as a {}",
            name,
            existing.name(),
            kind.name()
        ))),
        Some(_) => Ok(false),
        None => {
            *slot = Some(kind);
            Ok(true)
        }
    }
}

/// The element shape a callee's parameter already has, from its body or from
/// an earlier call site.
fn callee_param_elems(
    program: &TypedProgram,
    typed: &Typed,
    callee: usize,
    index: usize,
    position: usize,
) -> Option<Shape> {
    let function = if callee == index {
        Some(typed)
    } else {
        program.functions.get(callee)
    }?;
    let param = function.param_vars.get(position)?;
    function
        .var_elems
        .get(param)
        .cloned()
        .or_else(|| function.learned_elems.get(position).cloned().flatten())
}

fn set_callee_param_elems(
    program: &mut TypedProgram,
    typed: &mut Typed,
    callee: usize,
    index: usize,
    position: usize,
    shape: Shape,
    _name: &str,
) -> Result<bool, String> {
    let slot = if callee == index {
        &mut typed.learned_elems[position]
    } else {
        &mut program.functions[callee].learned_elems[position]
    };
    // Two call sites with different element shapes settle the parameter's
    // elements as `Mixed`: the runtime answers each element's kind from its
    // tag, so both calls can describe the same parameter.
    if let Some(existing) = slot.clone() {
        let merged = widen_shape(&existing, &shape);
        if merged != existing {
            *slot = Some(merged);
            Ok(true)
        } else {
            Ok(false)
        }
    } else {
        *slot = Some(shape);
        Ok(true)
    }
}


/// The element shape a callee's result already has.
fn callee_result_elems(
    program: &TypedProgram,
    typed: &Typed,
    callee: usize,
    index: usize,
) -> Option<Shape> {
    if callee == index {
        typed.result_elems.clone()
    } else {
        program.functions[callee].result_elems.clone()
    }
}

fn set_callee_result_elems(
    program: &mut TypedProgram,
    typed: &mut Typed,
    callee: usize,
    index: usize,
    shape: Shape,
    name: &str,
) -> Result<bool, String> {
    let slot = if callee == index {
        &mut typed.result_elems
    } else {
        &mut program.functions[callee].result_elems
    };
    if let Some(existing) = slot.clone() {
        match merge_shapes(&existing, &shape) {
            Some(merged) if merged != existing => {
                *slot = Some(merged);
                Ok(true)
            }
            Some(_) => Ok(false),
            None => Err(unsupported(&format!(
                "`{}` returning a {} on one path and a {} on another",
                name,
                shape_name(&existing),
                shape_name(&shape)
            ))),
        }
    } else {
        *slot = Some(shape);
        Ok(true)
    }
}

/// Label what is still unconstrained with `Kind::Int`.
///
/// Only reached once the fixpoint has settled, and it never contradicts a kind
/// that is already known, so it cannot make two sources disagree. Returns
/// `true` when it filled something in, which means another round may learn
/// more.
fn default_numbers(program: &MirProgram, typed: &mut TypedProgram) -> bool {
    let mut changed = false;
    // A parameter only its callers describe is still known: move the callers'
    // kind into the body before anything is defaulted, so `x * k` with two
    // such parameters is not mistaken for int arithmetic.
    for (index, function) in program.functions.iter().enumerate() {
        for (position, param) in function.params.iter().enumerate() {
            let from_callers = typed.functions[index]
                .learned
                .get(position)
                .copied()
                .flatten();
            if let Some(kind) = from_callers {
                match typed.functions[index].vars.get(param).copied() {
                    Some(existing) if existing != kind => {
                        let merged = widen_kind(existing, kind).unwrap_or(Kind::Dynamic);
                        typed.functions[index].vars.insert(*param, merged);
                        changed = true;
                    }
                    Some(_) => {}
                    None => {
                        typed.functions[index].vars.insert(*param, kind);
                        changed = true;
                    }
                }
            }
            if let Some(set) = typed.functions[index]
                .learned_fns
                .get(position)
                .cloned()
                .flatten()
            {
                let entry = typed.functions[index].var_fns.entry(*param).or_default();
                let before = entry.len();
                entry.extend(set);
                if entry.len() != before {
                    changed = true;
                }
            }
            // A collection's element shape travels the same way as its kind:
            // what a caller passes describes the parameter's elements, so the
            // body's reads through them are typed on the next round.
            if let Some(shape) = typed.functions[index]
                .learned_elems
                .get(position)
                .cloned()
                .flatten()
            {
                match typed.functions[index].var_elems.get(param).cloned() {
                    Some(existing) => {
                        let merged = widen_shape(&existing, &shape);
                        if merged != existing {
                            typed.functions[index].var_elems.insert(*param, merged);
                            changed = true;
                        }
                    }
                    None => {
                        typed.functions[index].var_elems.insert(*param, shape);
                        changed = true;
                    }
                }
            }
        }
    }
    for (index, function) in program.functions.iter().enumerate() {
        for block in &function.blocks {
            for instruction in &block.insts {
                match instruction {
                    // `/` and `%` settle themselves even from nothing.
                    MirInst::Binary {
                        dest, op, lhs, rhs, ..
                    } if !matches!(op, '/' | '%')
                            && !typed.functions[index].temps.contains_key(dest) =>
                    {
                        // A string (or any other non-number) operand settles
                        // the operator itself: `s + t` is concatenation, not
                        // the int default. Skipping here lets the next round
                        // learn the other side instead of contradicting it.
                        let known = [
                            kind_of(lhs, &typed.functions[index]),
                            kind_of(rhs, &typed.functions[index]),
                        ];
                        if known.into_iter().flatten().any(|kind| !kind.is_number()) {
                            continue;
                        }
                        let typed_fn = &mut typed.functions[index];
                        let float = [kind_of(lhs, typed_fn), kind_of(rhs, typed_fn)]
                            .into_iter()
                            .any(|kind| kind == Some(Kind::Float));
                        if float {
                            continue;
                        }
                        // The destination is missing here, so recording it is
                        // always news; the operands may or may not be.
                        fill_unknown(lhs, Kind::Int, typed_fn);
                        fill_unknown(rhs, Kind::Int, typed_fn);
                        typed_fn.temps.insert(*dest, Kind::Int);
                        changed = true;
                    }
                    // A builtin's result is never defaulted: its kind is the
                    // kind of its arguments, and defaulting it to int before
                    // a caller has told a parameter it is a float would
                    // contradict that. `learn_builtin` settles it as soon as
                    // the arguments are known.
                    MirInst::Call { dest, name, .. }
                        if !typed.functions[index].temps.contains_key(dest) =>
                    {
                        let result = typed
                            .names
                            .iter()
                            .position(|candidate| candidate == name)
                            .and_then(|callee| typed.functions[callee].result);
                        if let Some(kind) = result {
                            typed.functions[index].temps.insert(*dest, kind);
                            changed = true;
                        }
                    }
                    _ => {}
                }
            }
            // A returned value is never defaulted: a function's result is
            // what its callers read, so guessing int here would contradict a
            // float body that the next round is about to work out.
        }
    }
    changed
}

/// Give `operand` `kind` if nothing has labelled it yet.
fn fill_unknown(operand: &Operand, kind: Kind, typed: &mut Typed) -> bool {
    match operand {
        Operand::Temp(temp) => {
            if typed.temps.contains_key(temp) {
                false
            } else {
                typed.temps.insert(*temp, kind);
                true
            }
        }
        Operand::Var(var) => {
            if typed.vars.contains_key(var) {
                false
            } else {
                typed.vars.insert(*var, kind);
                true
            }
        }
        _ => false,
    }
}

/// Is this binding read anywhere in `function`?
fn is_read(function: &MirFn, var: VarId) -> bool {
    let mut read = false;
    for block in &function.blocks {
        for instruction in &block.insts {
            read |= read_operands(instruction)
                .iter()
                .any(|operand| matches!(operand, Operand::Var(candidate) if *candidate == var));
        }
        if let Some(Terminator::Branch { cond, .. }) = &block.term {
            read |= matches!(cond, Operand::Var(candidate) if *candidate == var);
        }
    }
    read
}

/// The kind of one field of the request object `serve` hands a handler, or
/// `None` for a name the object does not carry. The seven names are the ones
/// `rt_server_request` fills in, in both spellings.
fn request_field_kind(name: &str) -> Option<Kind> {
    Some(match name {
        "method" | "နည်းလမ်း" | "path" | "လမ်း" | "query" | "မေးခွန်း" | "body" | "ကိုယ်ထည်" => {
            Kind::Str
        }
        "headers" | "ခေါင်းစီး" | "path_params" | "လမ်းအပိုင်း" | "query_params" | "မေးခွန်းအပိုင်း" => {
            Kind::Dict
        }
        _ => return None,
    })
}

/// One round of learning from one instruction.
fn learn_instruction(
    instruction: &MirInst,
    typed: &mut Typed,
    program: &mut TypedProgram,
    index: usize,
) -> Result<bool, String> {
    let mut changed = false;
    match instruction {
        MirInst::Move { dest, value } => {
            if let Some(kind) = kind_of(value, typed) {
                changed |= learn_temp(&mut typed.temps, *dest, kind)?;
            }
            // A moved collection keeps its element shape, so a tuple or list
            // held in a subject temporary still types its indexed elements.
            if let Some(shape) = elems_of(value, typed) {
                changed |= learn_shape(&Operand::Temp(*dest), shape, typed)?;
            }
            if let Some(set) = fn_set(value, typed) {
                changed |= learn_fn(&Operand::Temp(*dest), &set, typed)?;
            }
            // The other direction: a destination that is already used as an
            // int says the value moved into it is an int.
            if let Some(kind) = typed.temps.get(dest).copied() {
                changed |= learn_operand(value, kind, typed)?;
            }
        }
        // An object a class's constructor makes: its fields are set one by
        // one, and a field read answers a dynamic pair because what the field
        // holds is only known when the program runs.
        MirInst::NewObject { dest, .. } => {
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
        }
        // A compiled request answers the library's `request-response` object.
        // A constant URL is checked here with the interpreter's `E079`
        // sentence and the build's `E177` refusal; any other URL is checked
        // where the request is sent, and only its kind is read here.
        MirInst::HttpGet { dest, lib, url, .. } => {
            if crate::stdlib::resolve_library(lib, &program.libraries) != Some("request") {
                return Err(unsupported(&format!(
                    "an HTTP get through \"{}\" (only the \"request\" library answers one)",
                    lib
                )));
            }
            match url {
                Operand::Const(Const::Str(text)) => {
                    // The target-aware refusal (https is Windows-only) happens
                    // in `gen`, which knows the image being written.
                    crate::backend::request_url::parse(text, "get")?;
                }
                // Any other URL is checked where it is sent: a non-text one
                // raises the value model's `E079` at run time.
                _ => {}
            }
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
        }
        MirInst::Field {
            dest, base, field, ..
        } => {
            // A field read is a dynamic pair whatever the object holds, and a
            // read off a value that is not an object is the interpreter's
            // run-time `E083`, so no kind is refused here -- except on the
            // request object `serve` hands a handler, whose seven fields have
            // the kinds `rt_server_request` gives them.
            let request_field = match base {
                Operand::Var(var) if program.request_params.contains(&(index, *var)) => {
                    request_field_kind(field)
                }
                _ => None,
            };
            match request_field {
                Some(kind) => {
                    changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                    // The two parameter dicts and the headers hold text: a
                    // lookup in one of them answers a string, not a pair.
                    if kind == Kind::Dict {
                        changed |= learn_shape(
                            &Operand::Temp(*dest),
                            Shape::Dict(Box::new(Shape::Scalar(Kind::Str))),
                            typed,
                        )?;
                    }
                }
                None => changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?,
            }
        }
        MirInst::StoreField { .. } => {
            // A non-object receiver is the value model's run-time `E083`: the
            // generated code checks a dynamic tag, or passes a settled non-object
            // tag to `rt_obj_not_object` with the statement line.
        }
        MirInst::Binary {
            dest, op, lhs, rhs, ..
        } => {
            if !matches!(op, '+' | '-' | '*' | '%' | '/') {
                return Err(unsupported("that arithmetic operator"));
            }
            let left = kind_of(lhs, typed);
            let right = kind_of(rhs, typed);
            // Arithmetic on a value read out of a mixed collection is settled
            // by the run time, one tag at a time: the answer is a dynamic
            // value, and a pair that cannot be used together raises the value
            // model's `E040` there.
            if left == Some(Kind::Dynamic) || right == Some(Kind::Dynamic) {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                return Ok(changed);
            }
            // `+` of two strings is the interpreter's one string arithmetic:
            // it concatenates. An unknown side beside a string takes the
            // string kind as before; a string beside a settled non-string is
            // the interpreter's `E040`, written at run time, so the result
            // kind is never read.
            if *op == '+' && (left == Some(Kind::Str) || right == Some(Kind::Str)) {
                let both = left == Some(Kind::Str) && right == Some(Kind::Str);
                let unknown = left.is_none() || right.is_none();
                if both || unknown {
                    changed |= learn_operand(lhs, Kind::Str, typed)?;
                    changed |= learn_operand(rhs, Kind::Str, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                } else {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                return Ok(changed);
            }
            // Arithmetic has no meaning for a settled non-number (a bool, a
            // collection, `null`, an object or a function): the interpreter's
            // `E040` is written at run time, with the line, and the emitted
            // code jumps to the handler, so the result kind is never read.
            if let Some(kind) = left.or(right) {
                if !kind.is_number() {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                    return Ok(changed);
                }
            }
            if *op == '%' {
                // The interpreter's remainder follows the promoted kind: two
                // ints stay the Euclidean int one, and anything with a float
                // in it is the float one (its own runtime routine).
                if left == Some(Kind::Float) || right == Some(Kind::Float) {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Float)?;
                    return Ok(changed);
                }
                changed |= learn_operand(lhs, Kind::Int, typed)?;
                changed |= learn_operand(rhs, Kind::Int, typed)?;
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                return Ok(changed);
            }
            // `+ - *` of two ints stays an int, anything with a float in it
            // is a float, and `/` is a float even for two ints (the
            // interpreter divides them as doubles). Mixed operands are left
            // alone: `Int + Float` promotes at run time, so neither side has
            // to be relabelled.
            let known_float = left == Some(Kind::Float) || right == Some(Kind::Float);
            let both_int = left == Some(Kind::Int) && right == Some(Kind::Int);
            if *op == '/' || known_float {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Float)?;
            } else if both_int {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
            }
        }
        MirInst::Compare {
            dest, op, lhs, rhs, ..
        } => {
            if !matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=") {
                return Err(unsupported(&format!("the comparison \"{}\"", op)));
            }
            let ordered = !matches!(op.as_str(), "==" | "!=");
            let left = kind_of(lhs, typed);
            let right = kind_of(rhs, typed);
            if left == Some(Kind::Fn) || right == Some(Kind::Fn) {
                // Two routines are the same only if they are the same code,
                // which the interpreter never says; refuse instead of comparing
                // addresses that no program can see.
                return Err(unsupported("comparing a function value"));
            }
            // Ordering a `null` has no answer, not even for two of them: the
            // interpreter's `E042` is written at run time and the code jumps
            // to the handler.
            if ordered && (left == Some(Kind::Null) || right == Some(Kind::Null)) {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                return Ok(changed);
            }
            // A value read out of a mixed collection carries its tag at run
            // time, so equality and ordering alike are settled by the run time:
            // the tags decide (including a `null` tag against a static `null`),
            // and a pair with no order raises `E042` there (N1-2).
            if left == Some(Kind::Dynamic) || right == Some(Kind::Dynamic) {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                return Ok(changed);
            }
            if left.into_iter().chain(right).any(Kind::is_collection) {
                // `==`/`!=` compare the printed forms, which the runtime does
                // structurally over the descriptors. Ordering a collection is
                // the interpreter's `E042`; both operands are evaluated first
                // and the runtime prints that line, so it compiles here.
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                return Ok(changed);
            }
            // An object equals another object with the same printed form and
            // equals no other kind; ordering it is the interpreter's `E042`
            // at run time, with both operands evaluated first.
            if left == Some(Kind::Object) || right == Some(Kind::Object) {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                return Ok(changed);
            }
            // Ordering a bool, or ordering a bool against any other kind, is
            // the value model's `E042` at run time with both operands
            // evaluated first.
            if ordered && (left == Some(Kind::Bool) || right == Some(Kind::Bool)) {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                return Ok(changed);
            }
            let string = left == Some(Kind::Str) || right == Some(Kind::Str);
            if string {
                // Strings compare with strings: byte-wise for equality and
                // lexicographically for an ordering. Mixing a string with any
                // other kind is not a comparison the interpreter has, so both
                // sides are learned as strings and a contradiction is refused.
                changed |= learn_operand(lhs, Kind::Str, typed)?;
                changed |= learn_operand(rhs, Kind::Str, typed)?;
            } else if ordered {
                // Ordering needs two numbers (mixing promotes).
                for kind in [left, right].into_iter().flatten() {
                    if !kind.is_number() {
                        return Err(unsupported(&format!("ordering a {} value", kind.name())));
                    }
                }
                // The side whose kind is not known yet takes the other side's
                // kind, so `x > 2` tells `x` it is a number -- a lambda passed
                // to `filter` learns its parameter from its own comparison.
                match (left, right) {
                    (Some(kind), None) => changed |= learn_operand(rhs, kind, typed)?,
                    (None, Some(kind)) => changed |= learn_operand(lhs, kind, typed)?,
                    _ => {}
                }
            } else if let (Some(left), Some(right)) = (left, right) {
                // `null` is equal to a `null` and to nothing else, whatever
                // the other side holds, so it is the one kind that need not
                // agree with its partner.
                let null_pair = (left == Kind::Null) != (right == Kind::Null);
                if left != right && !(left.is_number() && right.is_number()) && !null_pair {
                    return Err(unsupported(&format!(
                        "comparing a {} with a {}",
                        left.name(),
                        right.name()
                    )));
                }
            } else if let Some(kind) = left.or(right) {
                // A `null` beside an unknown operand says nothing about it:
                // leaving it unknown refuses the program where it is read,
                // instead of typing it `null` and refusing an int use later.
                if kind != Kind::Null {
                    changed |= learn_operand(lhs, kind, typed)?;
                    changed |= learn_operand(rhs, kind, typed)?;
                }
            }
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
        }
        MirInst::Not { dest, value, .. } => {
            // Only a bool can be negated. A settled bool negates as before; a
            // settled non-bool (or a value whose kind is only known at run
            // time) compiles and raises the value model's `E043` at run time,
            // naming the kind. A value with no kind yet takes the bool a
            // parameter would have here.
            match kind_of(value, typed) {
                Some(kind) if kind != Kind::Bool => {
                    changed |= learn_operand(value, kind, typed)?;
                }
                _ => changed |= learn_operand(value, Kind::Bool, typed)?,
            }
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
        }
        MirInst::Neg { dest, value, .. } => {
            // Only a number can be negated. A number negates as before; a
            // settled non-number raises the value model's `E040` at run time,
            // naming the kind; a value whose kind is only known at run time is
            // checked by its tag and answers a dynamic value. A value with no
            // kind yet takes the int a parameter would have here.
            match kind_of(value, typed) {
                Some(Kind::Dynamic) => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                }
                Some(kind) if !kind.is_number() => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                Some(kind) => {
                    changed |= learn_operand(value, kind, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                }
                None => {
                    changed |= learn_operand(value, Kind::Int, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
            }
        }
        MirInst::StoreVar { var, op, value, .. } => {
            if matches!(op, Some(op) if !matches!(op, '+' | '-' | '*' | '%')) {
                return Err(unsupported("that compound assignment operator"));
            }
            if op.is_some() {
                let held = typed
                    .vars
                    .get(var)
                    .copied()
                    .or_else(|| kind_of(value, typed));
                match held {
                    Some(kind) if !kind.is_number() => {
                        return Err(unsupported(&format!(
                            "that compound assignment on a {}",
                            kind.name()
                        )))
                    }
                    Some(kind) => {
                        // `x += 1` on a float keeps the binding a float. A
                        // dynamic right-hand side is checked where the program
                        // runs: the matching tag does the arithmetic, any other
                        // is the value model's `E040`.
                        if kind_of(value, typed) == Some(Kind::Dynamic) {
                            changed |= learn_var(&mut typed.vars, *var, kind)?;
                        } else {
                            changed |= learn_operand(value, kind, typed)?;
                            changed |= learn_var(&mut typed.vars, *var, kind)?;
                        }
                    }
                    None => {}
                }
                return Ok(changed);
            }
            if let Some(kind) = kind_of(value, typed) {
                changed |= learn_var(&mut typed.vars, *var, kind)?;
            }
            if let Some(kind) = typed.vars.get(var).copied() {
                changed |= learn_operand(value, kind, typed)?;
            }
            // A collection's element shape travels with the binding, so
            // `ys = xs` followed by `ys[0]` is typed like `xs[0]`.
            if let Some(shape) = elems_of(value, typed) {
                // A binding that takes a collection of another element shape
                // widens to `Dynamic` rather than refusing: the runtime tags
                // each element, so the collection stays sound, and a read of
                // one of its elements is refused where it happens.
                match typed.var_elems.get(var) {
                    Some(existing) => {
                        let merged = widen_shape(existing, &shape);
                        if merged != *existing {
                            typed.var_elems.insert(*var, merged);
                            changed = true;
                        }
                    }
                    None => {
                        typed.var_elems.insert(*var, shape);
                        changed = true;
                    }
                }
            }
            if let Some(set) = fn_set(value, typed) {
                changed |= learn_fn(&Operand::Var(*var), &set, typed)?;
            }
        }
        MirInst::Call { dest, name, args, .. } => {
            let Some(callee) = program.index_of(name) else {
                // No user function of that name, so the interpreter would fall
                // back to a builtin.
                if let Some(builtin) = builtin(name) {
                    return learn_builtin(builtin, name, args, *dest, typed);
                }
                return Err(unsupported(&format!(
                    "a function call to \"{}\" (no function with that name in this file; libraries are outside the slice)",
                    name
                )));
            };
            // A routine takes exactly its parameter list: a constructor's
            // header, or a function's parameters. A call with another count
            // would read arguments the caller never passed, so it is a broken
            // program and is refused here rather than run. A constructor is
            // named as such; a function keeps its plain call spelling.
            {
                let meta = program.fn_meta.get(callee).copied().unwrap_or_default();
                if args.len() != meta.arity {
                    // A class constructor or method called with the wrong
                    // number of arguments compiles and raises the value model's
                    // E033 at run time, with the call line and both counts.
                    // The arguments are not passed, so nothing is learned from
                    // them; the result's kind is a placeholder, since the call
                    // never gives one back.
                    if meta.constructor || name.contains('.') {
                        changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                        return Ok(changed);
                    }
                    let what = format!("a call to `{}`", name);
                    // A function with default parameters names the range a
                    // call may use; the copies that fill a default keep the
                    // call inside it, so a call outside it is a broken one.
                    let takes = if meta.required == meta.arity {
                        format!("{}", meta.arity)
                    } else {
                        format!("at least {}, at most {}", meta.required, meta.arity)
                    };
                    return Err(unsupported(&format!(
                        "{} with {} argument(s) (it takes {})",
                        what,
                        args.len(),
                        takes
                    )));
                }
            }
            let arity = callee_params(program, typed, callee, index);
            for (position, arg) in args.iter().enumerate() {
                if position >= arity {
                    continue;
                }
                if let Some(kind) = kind_of(arg, typed) {
                    changed |=
                        set_callee_param(program, typed, callee, index, position, kind, name)?;
                }
                if let Some(set) = fn_set(arg, typed) {
                    changed |= set_callee_param_fns(program, typed, callee, index, position, &set)?;
                }
                // The other direction: a parameter that is already used as an
                // int types the argument passed to it.
                if let Some(kind) = callee_param(program, typed, callee, index, position) {
                    changed |= learn_operand(arg, kind, typed)?;
                }
            }
            if let Some(result) = callee_result(program, typed, callee, index) {
                changed |= learn_temp(&mut typed.temps, *dest, result)?;
            } else if let Some(kind) = typed.temps.get(dest).copied() {
                // What the caller does with the result tells the callee what
                // it returns.
                changed |= set_callee_result(program, typed, callee, index, kind, name)?;
            }
            // A function value the callee returns carries the routines it may
            // hold to the caller, so `step = make(10); step(1)` is a typed
            // call through the binding.
            if program.functions[callee].result == Some(Kind::Fn) {
                let fns = program.functions[callee].result_fns.clone();
                if !fns.is_empty() {
                    changed |= learn_fn(&Operand::Temp(*dest), &fns, typed)?;
                }
            }
            // A collection's element shape travels across the call in both
            // directions: a caller that passes a list of ints tells the
            // callee's parameter what its elements are, and a callee that
            // returns one tells the caller what it can read through it.
            for (position, arg) in args.iter().enumerate() {
                if position >= arity {
                    continue;
                }
                if let Some(shape) = elems_of(arg, typed) {
                    changed |= set_callee_param_elems(
                        program, typed, callee, index, position, shape, name,
                    )?;
                }
                if let Some(shape) = callee_param_elems(program, typed, callee, index, position) {
                    changed |= refine_element(arg, shape, typed);
                }
            }
            if let Some(shape) = callee_result_elems(program, typed, callee, index) {
                changed |= refine_element(&Operand::Temp(*dest), shape, typed);
            } else if let Some(shape) = elems_of(&Operand::Temp(*dest), typed) {
                changed |= set_callee_result_elems(program, typed, callee, index, shape, name)?;
            }
        }
        // A raise's message is what a catch clause binds and what an uncaught
        // raise prints: the value model displays any value there, so the
        // code generator formats it the way `str` does.
        MirInst::SetError { .. } => {}
        MirInst::ErrorMatches { dest, .. } => {
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
        }
        MirInst::BindError { var } => {
            changed |= learn_var(&mut typed.vars, *var, Kind::Str)?;
        }
        MirInst::Panic { .. } => {}
        MirInst::ClearError | MirInst::GuardZero { .. } | MirInst::CheckError { .. } => {}
        // A discarded value is computed and thrown away; nothing to learn.
        MirInst::Eval(_) => {}
        MirInst::Print(_) => {}
        MirInst::List { dest, items } => {
            let shape = items_shape(items, typed).unwrap_or(Shape::Unsettled);
            changed |= learn_collection(*dest, Shape::list(shape), typed)?;
        }
        // A tuple keeps one shape per position, which is what lets a pair of
        // an int and a string be read at both of its positions.
        MirInst::Tuple { dest, items } => {
            let positions = items
                .iter()
                .map(|item| shape_of(item, typed).unwrap_or(Shape::Unsettled))
                .collect();
            changed |= learn_collection(*dest, Shape::Tuple(positions), typed)?;
        }
        MirInst::Set { dest, items } => {
            // A set drops duplicates. Literal members are deduplicated here,
            // exactly as the interpreter's insertion-ordered set does; a
            // run-time member is deduplicated by `rt_store_set`, which the
            // code generator appends it through.
            let shape = items_shape(items, typed).unwrap_or(Shape::Unsettled);
            changed |= learn_collection(*dest, Shape::Seq(Kind::Set, Box::new(shape)), typed)?;
        }
        MirInst::Dict { dest, pairs, .. } => {
            let mut value_shape: Option<Shape> = None;
            for (key, value) in pairs {
                // A key that is settled as text builds the dict. Any other
                // key kind (a number, a bool, a collection or a run-time
                // value) compiles and raises the canonical `E185` at run
                // time with the literal's line; the dict is not built. An
                // unsettled key still learns text, as before.
                if kind_of(key, typed).is_none() {
                    changed |= learn_operand(key, Kind::Str, typed)?;
                }
                if let Some(shape) = shape_of(value, typed) {
                    value_shape = Some(match &value_shape {
                        Some(existing) => widen_shape(existing, &shape),
                        None => shape,
                    });
                }
            }
            let values = value_shape.unwrap_or(Shape::Unsettled);
            changed |= learn_collection(*dest, Shape::Dict(Box::new(values)), typed)?;
        }
        // `<lib> ၏ <fn>(args)`: a call into a compiled library. The library
        // name is resolved through the program's imports, so the alias a `use`
        // named works too, and the result's kind comes from the function:
        // `ကျပ်ကျန်း ၏ ကိန်း` is an int, `တန်ဖိုး` whatever the collection holds.
        MirInst::LibCall {
            dest,
            lib,
            func,
            args,
            ..
        } => {
            let Some(canonical) = crate::stdlib::resolve_library(lib, &program.libraries) else {
                return Err(unsupported(&format!(
                    "a library call to \"{lib}\" (that library is not imported in this file)"
                )));
            };
            let Some((name, arity)) = crate::stdlib::native_library_function(canonical, func)
            else {
                return Err(unsupported(&format!(
                    "a library call to \"{canonical}\" ၏ \"{func}\""
                )));
            };
            // `server.reply` and `server.redirect` take one optional trailing
            // argument, the way they do when interpreted.
            let optional = crate::stdlib::native_library_optional_last(canonical, func);
            if args.len() != arity && !(optional && args.len() == arity + 1) {
                return Err(unsupported(&format!(
                    "a library call to \"{func}\" with {} argument(s)",
                    args.len()
                )));
            }
            match name {
                "int" => {
                    changed |= learn_operand(&args[0], Kind::Int, typed)?;
                    changed |= learn_operand(&args[1], Kind::Int, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                // `ဒဿမ` reads both ends through the interpreter's `as_f64`,
                // so an int and a float are both accepted and the answer is
                // always a float.
                "float" => {
                    for arg in args.iter() {
                        if let Some(kind) = kind_of(arg, typed) {
                            if !kind.is_number() {
                                return Err(unsupported(&format!(
                                    "a library call to \"ဒဿမ\" with a {} (it wants a number)",
                                    kind.name()
                                )));
                            }
                        }
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Float)?;
                }
                "value" => {
                    let kind = match kind_of(&args[0], typed) {
                        Some(Kind::Str) => Some(Kind::Str),
                        Some(kind) if kind.is_collection() => {
                            let element = elems_of(&args[0], typed).map(|shape| shape.step(None));
                            match element {
                                // A collection whose elements differ keeps a tag
                                // per element, which this call answers as a word:
                                // a read that needs the tag is refused, as it is
                                // for `str` and arithmetic.
                                Some(element) if element.is_mixed() => {
                                    return Err(unsupported(
                                        "a library call to \"တန်ဖိုး\" with a collection whose element kind varies",
                                    ))
                                }
                                Some(element) if !element.is_unknown() => Some(element.kind()),
                                // Nothing describes the elements, so the
                                // picked value would have no kind to compile:
                                // an empty or never-written collection.
                                Some(_) | None => {
                                    return Err(unsupported(
                                        "a library call to \"တန်ဖိုး\" with a collection whose element kind is not settled",
                                    ))
                                }
                            }
                        }
                        Some(other) => {
                            return Err(unsupported(&format!(
                                "a library call to \"တန်ဖိုး\" with a {} (it wants a list, tuple, set or text)",
                                other.name()
                            )))
                        }
                        None => None,
                    };
                    if let Some(kind) = kind {
                        changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                    }
                }
                // `server.reply(status, body[, content_type])`: the status is
                // a whole number, the content type text when it is there, and
                // the answer is the response object a handler returns.
                "reply" => {
                    changed |= learn_operand(&args[0], Kind::Int, typed)?;
                    if let Some(content_type) = args.get(2) {
                        changed |= learn_operand(content_type, Kind::Str, typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // `server.redirect(url[, status])`: text, and a status that is
                // a whole number when it is there.
                "redirect" => {
                    changed |= learn_operand(&args[0], Kind::Str, typed)?;
                    if let Some(status) = args.get(1) {
                        changed |= learn_operand(status, Kind::Int, typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // `server.header(response, name, value)`: the response is a
                // response object, the name is text, and the value is anything
                // (it becomes its display text).
                "header" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // `အချိန် ၏ ယခု`: whole seconds since the Unix epoch.
                "now" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                // `စောင့်` answers nothing; a use of its value is refused where
                // it is read, as the interpreter's `E117` does.
                "wait" => {}
                // `request.get(url)`: the answer is the response object. A
                // constant URL is checked here; any other URL has to be text
                // (or a value read at run time, checked where it is sent).
                "get" if canonical == "request" => {
                    match &args[0] {
                        Operand::Const(Const::Str(url)) => {
                            crate::backend::request_url::parse(url, "get")?;
                        }
                        // Any other URL is checked where it is sent: a
                        // non-text one raises `E079` at run time.
                        _ => {}
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // `request.post(url, body)`: the answer is the same response
                // object a `get` answers. The URL follows the `get` rules.
                // The body is any value the language can display: it is sent
                // as the text `str(body)` writes, so only a collection (which
                // has no such text) is refused.
                "post" => {
                    match &args[0] {
                        Operand::Const(Const::Str(url)) => {
                            crate::backend::request_url::parse(url, "post")?;
                        }
                        // Any other URL is checked where it is sent: a
                        // non-text one raises `E079` at run time.
                        _ => {}
                    }
                    if let Some(kind) = kind_of(&args[1], typed) {
                        if matches!(kind, Kind::List | Kind::Tuple | Kind::Set | Kind::Dict) {
                            return Err(unsupported(&format!(
                                "a library call to \"request.post\" with a {} body (it has to be text, a number, true/false, null or a value read at run time)",
                                kind.name()
                            )));
                        }
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "stringify" | "pretty" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                }
                // `json.get`: the member's kind, which has to agree with the
                // default's so the answer has one static kind; a container that
                // is not a dict answers the default. A key that is settled and
                // not text can never match a text-keyed dict, so the answer is
                // the default; a run-time key is looked up when its tag is text.
                "get" if canonical == "json" => {
                    let default_kind = kind_of(&args[2], typed);
                    let key_may_match = !matches!(
                        kind_of(&args[1], typed),
                        Some(kind) if !matches!(kind, Kind::Str | Kind::Dynamic)
                    );
                    match kind_of(&args[0], typed) {
                        Some(Kind::Dict) if key_may_match => {
                            let element = elems_of(&args[0], typed).map(|shape| shape.step(None));
                            match element {
                                // The member kinds differ, so the answer has no
                                // static kind: it is a dynamic value, the pair
                                // the dict stores. Printing or writing it as
                                // JSON works; a read that needs a kind is
                                // refused where it happens.
                                Some(element) if element.is_mixed() => {
                                    match default_kind {
                                        Some(Kind::Dynamic) | None => {
                                            return Err(unsupported(
                                                "a library call to \"json.get\" whose default kind is not settled",
                                            ))
                                        }
                                        Some(_) => {
                                            changed |= learn_temp(
                                                &mut typed.temps,
                                                *dest,
                                                Kind::Dynamic,
                                            )?;
                                        }
                                    }
                                }
                                Some(element) if !element.is_unknown() => {
                                    let kind = element.kind();
                                    match default_kind {
                                        Some(Kind::Dynamic) | None => {
                                            return Err(unsupported(
                                                "a library call to \"json.get\" whose default kind is not settled",
                                            ))
                                        }
                                        // The default is only the answer when the
                                        // key is missing, so a different kind is
                                        // fine: the answer is then the pair the
                                        // dict holds (or a pair around the
                                        // default), and printing or writing it
                                        // as JSON works.
                                        Some(default) if default != kind => {
                                            changed |=
                                                learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                                        }
                                        Some(_) => {
                                            changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                                        }
                                    }
                                }
                                // No member shape is settled: the dict holds
                                // nothing the compiler can see, so the lookup
                                // answers the default and its kind can be the
                                // answer's kind.
                                Some(_) => match default_kind {
                                    Some(Kind::Dynamic) | None => {
                                        return Err(unsupported(
                                            "a library call to \"json.get\" whose default kind is not settled",
                                        ))
                                    }
                                    Some(kind) => {
                                        changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                                    }
                                },
                                None => {
                                    return Err(unsupported(
                                        "a library call to \"json.get\" whose container kind is not settled",
                                    ))
                                }
                            }
                        }
                        // A value whose tag is only known at run time is
                        // looked up when it is a dict; any other kind answers
                        // the default, so the member's tag is the pair itself.
                        Some(Kind::Dynamic) if key_may_match => {
                            changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                        }
                        Some(_) => {
                            let _ = default_kind;
                            if let Some(kind) = default_kind {
                                changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                            }
                        }
                        None => return Err(unsupported(
                            "a library call to \"json.get\" whose container kind is not settled",
                        )),
                    }
                }
                // `json.parse` of a known text: the compiler reads it with the
                // interpreter's own parser, so the tree and its kinds are the
                // ones an interpreting run would build.
                // `json.parse` of a known text: the compiler reads it with the
                // interpreter's own parser, so the tree and its kinds are the
                // ones an interpreting run would build. Any other text is read
                // by the image's own reader, and the tree it builds carries its
                // tags at run time, so the value is dynamic.
                "parse" => {
                    if let Operand::Const(Const::Str(text)) = &args[0] {
                        let tree = crate::stdlib::json::parse(text).map_err(json_parse_error)?;
                        changed |= learn_collection(*dest, json_shape(&tree), typed)?;
                    } else {
                        // A non-text argument raises the value model's `E129`
                        // at run time, with the call line and the function name.
                        changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                    }
                }
                // `file`: the path and the written value are checked here,
                // so the runtime only ever sees the kinds it can spell.
                "read" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                }
                "lines" | "list" => {
                    changed |=
                        learn_collection(*dest, Shape::list(Shape::Scalar(Kind::Str)), typed)?;
                }
                "write" | "append" => {
                    // The path is checked at run time: a non-text path raises
                    // the value model's `E144`. Any value can be written: the
                    // runtime spells it with the display rules.
                }
                "exists" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                }
                "size" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                "delete" => {}
                // A route registration answers nothing, like `စောင့်`: a
                // literal path was checked at build time (`routes::collect`),
                // a run-time path is checked and added where the registration
                // runs (`rt_route_add`), and a use of the call's value is
                // refused where it is read.
                "route_get" | "route_post" | "route_put" | "route_delete" | "route_patch"
                | "route" => {
                    // The path is checked at run time: a non-text path raises
                    // the value model's `E130`.
                }
                // `serve` listens on a port until the process ends; its one
                // argument is a port number.
                "serve" => {
                    changed |= learn_operand(&args[0], Kind::Int, typed)?;
                }
                // `App`'s window and widgets: a handle is an object, text
                // is text, coordinates and sizes are numbers, and `run`
                // answers nothing (like `စောင့်`, a use of its value is
                // refused where it is read).
                "screen" => {
                    changed |= learn_app_number(&args[0], typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "title" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                }
                "label" | "button" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_app_number(&args[3], typed)?;
                    // A button's optional callback is the name of a function
                    // of this program, called by its id when the click
                    // arrives; a name nothing defines is refused here,
                    // rather than at the click (`backend::app`).
                    if name == "button" && args.len() == 5 {
                        let Operand::Const(Const::Str(callback)) = &args[4] else {
                            return Err(unsupported(
                                "a button whose callback is not a function name written as text",
                            ));
                        };
                        if program.index_of(callback).is_none() {
                            return Err(unsupported(&format!(
                                "a button whose callback \"{callback}\" is not a function of this program"
                            )));
                        }
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // The text widgets: a box is a number of its own, and a
                // checkbox carries its caption as text.
                "input" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_app_number(&args[3], typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "textarea" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    for position in 1..5 {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "checkbox" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_app_number(&args[3], typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // The list widgets (step 8K-2): a choice and a listbox take a
                // list of items as text, and `items` answers a list of text.
                "choice" | "listbox" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    if let Some(kind) = kind_of(&args[1], typed) {
                        if kind != Kind::List {
                            return Err(unsupported(&format!(
                                "a {name} whose items are a {} (it wants a list)",
                                kind.name()
                            )));
                        }
                    }
                    let count = if name == "choice" { 4 } else { 6 };
                    for position in 2..count {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                // `items` answers a list of text (choice/listbox) or a list of
                // rows (table), so its elements have no one static shape.
                "items" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_collection(*dest, Shape::list(Shape::Unsettled), typed)?;
                }
                "set_items" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    if let Some(kind) = kind_of(&args[1], typed) {
                        if kind != Kind::List {
                            return Err(unsupported(&format!(
                                "a set_items whose items are a {} (it wants a list)",
                                kind.name()
                            )));
                        }
                    }
                }
                // The table widgets (step 8K-3): headers and rows are lists,
                // `cell` answers a cell's text, `set_cell` writes any value.
                "table" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    if let Some(kind) = kind_of(&args[1], typed) {
                        if kind != Kind::List {
                            return Err(unsupported(&format!(
                                "a table whose headers are a {} (it wants a list)",
                                kind.name()
                            )));
                        }
                    }
                    if let Some(kind) = kind_of(&args[2], typed) {
                        if kind != Kind::List {
                            return Err(unsupported(&format!(
                                "a table whose rows are a {} (it wants a list)",
                                kind.name()
                            )));
                        }
                    }
                    for position in 3..7 {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "cell" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                }
                "set_cell" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                }
                // The image and canvas widgets (step 8K-4): an image takes a
                // path, a canvas takes x/y/w/h, and each drawing call takes
                // numbers and a colour text.
                "image" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_app_number(&args[3], typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "canvas" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    for position in 1..5 {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Object)?;
                }
                "rect" | "line" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    for position in 1..5 {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_operand(&args[5], Kind::Str, typed)?;
                }
                "circle" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    for position in 1..4 {
                        changed |= learn_app_number(&args[position], typed)?;
                    }
                    changed |= learn_operand(&args[4], Kind::Str, typed)?;
                }
                "text" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                    changed |= learn_operand(&args[3], Kind::Str, typed)?;
                    changed |= learn_operand(&args[4], Kind::Str, typed)?;
                }
                "clear" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                }
                // `get` answers text or a checkbox's `True`/`False`, so its
                // kind is settled only at run time; `set` takes any value and
                // converts it the way the library does.
                "get" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                }
                "set" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                }
                // The style calls (step 8K-5): `number` reads a widget or
                // text as int/float (`Dynamic` at build time), `color` takes
                // colour texts (null leaves one out) and `font` a name and a
                // size.
                "number" => {
                    match kind_of(&args[0], typed) {
                        Some(Kind::Object | Kind::Str | Kind::Dynamic) => {}
                        Some(other) => {
                            return Err(unsupported(&format!(
                                "an `App.number` argument of a {} (it wants a widget or text)",
                                other.name()
                            )))
                        }
                        None => {
                            return Err(unsupported(
                                "an `App.number` argument whose kind is not settled",
                            ))
                        }
                    }
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                }
                "color" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    for position in 1..args.len() {
                        if let Some(kind) = kind_of(&args[position], typed) {
                            if !matches!(kind, Kind::Str | Kind::Null | Kind::Dynamic) {
                                return Err(unsupported(&format!(
                                    "an `App.color` colour of a {} (it wants text or null)",
                                    kind.name()
                                )));
                            }
                        }
                    }
                }
                "font" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                }
                "move" | "resize" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    changed |= learn_app_number(&args[1], typed)?;
                    changed |= learn_app_number(&args[2], typed)?;
                }
                "show" | "hide" | "enable" | "disable" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                }
                // The events (step 8K-6): `on_key` takes a key name, `every`
                // a number of milliseconds, and both a callback name that
                // has to be a function of this program (bound at build time,
                // like a button's).
                "on_key" | "every" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                    if name == "on_key" {
                        changed |= learn_operand(&args[1], Kind::Str, typed)?;
                    } else {
                        changed |= learn_app_number(&args[1], typed)?;
                    }
                    let Operand::Const(Const::Str(callback)) = &args[2] else {
                        return Err(unsupported(&format!(
                            "an {name} whose callback is not a function name written as text"
                        )));
                    };
                    if program.index_of(callback).is_none() {
                        return Err(unsupported(&format!(
                            "an {name} whose callback \"{callback}\" is not a function of this program"
                        )));
                    }
                }
                "run" | "close" => {
                    changed |= learn_operand(&args[0], Kind::Object, typed)?;
                }
                // The dialogs: `message` prints its text in a popup and
                // answers nothing; `ask` answers its Yes/No as a bool;
                // `pick_file` answers the chosen path, or empty text.
                "message" | "ask" => {
                    changed |= learn_operand(&args[0], Kind::Str, typed)?;
                    if name == "ask" {
                        changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
                    }
                }
                "pick_file" => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                }
                other => return Err(unsupported(&format!("a library call to \"{other}\""))),
            }
        }
        MirInst::Index {
            dest,
            base,
            indices,
            ..
        } => {
            if indices.len() != 1 {
                return Err(unsupported(
                    "an index with more than one part (a `[row, column]` lookup)",
                ));
            }
            let index = &indices[0];
            match kind_of(base, typed) {
                Some(Kind::List | Kind::Tuple | Kind::Set) => {
                    changed |= learn_index_operand(index, typed)?;
                    changed |= learn_indexed(*dest, base, index, typed)?;
                }
                Some(Kind::Dict) => {
                    changed |= learn_index_operand(index, typed)?;
                    changed |= learn_indexed(*dest, base, index, typed)?;
                }
                // A text indexes by cluster: `s[i]` is the i-th character, so
                // `မြန်မာ` is `မြ`, `န်` and `မာ` rather than six scalars. The
                // runtime builds the cluster list and reads it like any list.
                Some(Kind::Str) => {
                    changed |= learn_index_operand(index, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
                }
                // A value whose tag is only known at run time (a parsed JSON
                // text, a mixed read) is a list or a dict when the program
                // runs, so the read dispatches on that tag and keeps the
                // element's own tag beside it: the answer is dynamic too.
                Some(Kind::Dynamic) => {
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Dynamic)?;
                }
                // A settled value that cannot be indexed (an object, a
                // number, a bool, null) is the value model's E051 at run time,
                // with the statement's line; the index is still typed.
                Some(_) => {
                    changed |= learn_index_operand(index, typed)?;
                    changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
                }
                None => {}
            }
        }
        // `str(x)`: the display text of an int, float, bool or string. A
        // collection's display form is its `repr`, which would have to be
        // rendered into a buffer, so that is refused by name.
        MirInst::ToStr { dest, value } => {
            match kind_of(value, typed) {
                // `str(null)` is the text `null`, the interpreter's
                // `display` of it.
                // An object's display text is its `repr`, which the object
                // layer renders into a builder, so it is `str`-able too.
                Some(
                    Kind::Int
                    | Kind::Float
                    | Kind::Bool
                    | Kind::Str
                    | Kind::Null
                    | Kind::Object
                    | Kind::List
                    | Kind::Tuple
                    | Kind::Set
                    | Kind::Dict,
                ) => {}
                // A dynamic value carries its tag: the runtime spells whatever
                // kind it names, as `display` does. `{အတု <field>}` relies on
                // this, because a field's kind is not known at build time.
                Some(Kind::Dynamic) | None => {}
                // A function value's text is the label the instruction walk
                // settles once its routine is known.
                Some(Kind::Fn) => {}
                Some(other) => return Err(unsupported(&format!("a `str` of a {}", other.name()))),
            }
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Str)?;
        }
        MirInst::Len { dest, value } => match kind_of(value, typed) {
            Some(kind) if kind.is_collection() => {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
            }
            // A text's length is its cluster count, which the runtime builds
            // from the syllable rules.
            Some(Kind::Str) => {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
            }
            // A dynamic value carries its tag at run time: the runtime reads
            // the length of whatever kind the tag names.
            Some(Kind::Dynamic) => {
                changed |= learn_temp(&mut typed.temps, *dest, Kind::Int)?;
            }
            Some(other) => return Err(unsupported(&format!("len() of a {}", other.name()))),
            None => {}
        },
        // `[a, b] = value`: one binding per item. The value has to be a list
        // or a tuple, so its items are the shape's elements -- a tuple keeps
        // one shape per position, which is what lets `[n, s] = (1, "x")`
        // type both names. Anything else is the interpreter's `E154`, and a
        // tuple whose length is already known to disagree is its `E155`.
        MirInst::Destructure { names, value, line } => {
            let Some(shape) = shape_of(value, typed) else {
                // Nothing describes the value yet -- a parameter's shape
                // arrives from its call sites on a later round.
                return Ok(changed);
            };
            let positions: Vec<Shape> = match &shape {
                Shape::Seq(Kind::List, inner) => vec![(**inner).clone(); names.len()],
                Shape::Tuple(items) => {
                    if items.len() != names.len() {
                        return Err(crate::shared::errors::destructure_count_err(
                            *line,
                            names.len(),
                            items.len(),
                        ));
                    }
                    items.clone()
                }
                // An empty literal says nothing yet, so its names wait too.
                Shape::Unsettled => return Ok(changed),
                // A value that only carries its tag at run time: the code
                // checks the tag and the count at run time, and every name
                // holds a tagged pair.
                Shape::Mixed => {
                    for var in names {
                        changed |= learn_var(&mut typed.vars, *var, Kind::Dynamic)?;
                    }
                    return Ok(changed);
                }
                other => {
                    let kind = other.kind();
                    if kind == Kind::Dynamic {
                        for var in names {
                            changed |= learn_var(&mut typed.vars, *var, Kind::Dynamic)?;
                        }
                        return Ok(changed);
                    }
                    return Err(crate::shared::errors::destructure_not_collection_err(
                        *line,
                        kind.mm_name(),
                    ));
                }
            };
            for (var, position) in names.iter().zip(positions) {
                // An element of more than one kind has no static kind, so a
                // read of that name is refused where it happens -- the same
                // rule every other heterogeneous read follows.
                let kind = position.kind();
                changed |= learn_var(&mut typed.vars, *var, kind)?;
            }
        }
        MirInst::StoreIndex {
            base,
            indices,
            value,
            ..
        } => {
            if indices.len() != 1 {
                return Err(unsupported(
                    "a store into an element with more than one index (a `[row, column]` write)",
                ));
            }
            // The runtime copies the descriptor with the one element changed
            // and the copy replaces the binding -- the interpreter's value
            // semantics. A temporary base is the inner collection of a nested
            // write (`g[0][1] = v`): the copy lands in the temporary, and the
            // enclosing store lifts it back into its parent.
            let index = &indices[0];
            match kind_of(base, typed) {
                Some(Kind::List | Kind::Tuple | Kind::Set) => {
                    changed |= learn_index_operand(index, typed)?;
                    changed |= learn_stored(base, value, const_position(index), typed)?;
                }
                Some(Kind::Dict) => {
                    changed |= learn_index_operand(index, typed)?;
                    let key_may_be_text = !matches!(
                        kind_of(index, typed),
                        Some(kind) if kind != Kind::Str && kind != Kind::Dynamic
                    );
                    if key_may_be_text {
                        changed |=
                            learn_stored(base, value, const_position(index), typed)?;
                    }
                }
                // Text is immutable in the language itself: the value model's
                // `set_index` answers `E139`. The store is in the slice, and
                // the runtime raises that sentence with the statement's line
                // (catchable, like any other panic); the index is still typed.
                Some(Kind::Str) => {
                    changed |= learn_index_operand(index, typed)?;
                }
                // A value whose tag is only known at run time: the runtime
                // dispatch chooses the sequence, set or dict write.
                Some(Kind::Dynamic) => {}
                // A settled value that cannot be written through an index (an
                // object, a number, a bool, null) raises the value model's E051
                // at run time, with the statement's line.
                Some(_) => {
                    changed |= learn_index_operand(index, typed)?;
                }
                None => {}
            }
        }
        MirInst::Items { dest, value, .. } => match kind_of(value, typed) {
            // A list, tuple or set is already the sequence the loop's
            // `Len`/`Index` read, so the loop walks the collection itself and
            // its element kind travels with it.
            Some(kind @ (Kind::List | Kind::Tuple | Kind::Set)) => {
                let elements = elems_of(value, typed)
                    .map(|shape| shape.element())
                    .unwrap_or(Shape::Unsettled);
                // Elements of more than one kind keep the tag each one was
                // stored with, so the loop walks the descriptor and every read
                // of the bound name is `Dynamic` -- exactly a direct read.
                if elements.is_mixed() {
                    changed |= learn_collection(
                        *dest,
                        Shape::Seq(kind, Box::new(Shape::Mixed)),
                        typed,
                    )?;
                    return Ok(changed);
                }
                changed |= learn_collection(*dest, Shape::Seq(kind, Box::new(elements)), typed)?;
            }
            // A dict yields its keys, in the order they were first inserted;
            // the native runtime copies them into a fresh list of strings.
            Some(Kind::Dict) => {
                changed |= learn_collection(*dest, Shape::list(Shape::Scalar(Kind::Str)), typed)?;
            }
            // A text iterates its clusters: the runtime turns them into a
            // list of strings, which is exactly what the loop then walks.
            Some(Kind::Str) => {
                changed |= learn_collection(*dest, Shape::list(Shape::Scalar(Kind::Str)), typed)?;
            }
            // The interpreter's auto-range: a numeric source walks the ints
            // `0, 1, ...` below it, so the loop variable is always an int.
            Some(Kind::Int | Kind::Float) => {
                changed |= learn_collection(*dest, Shape::list(Shape::Scalar(Kind::Int)), typed)?;
            }
            // A value whose tag is only known at run time: the code dispatches
            // on that tag and every loop binding carries a tagged pair.
            Some(Kind::Dynamic) => {
                changed |= learn_collection(
                    *dest,
                    Shape::Seq(Kind::List, Box::new(Shape::Mixed)),
                    typed,
                )?;
            }
            // A settled non-iterable value (object, bool, null, function)
            // cannot be iterated: the runtime raises E045. The loop body is
            // never reached, but the collection slot still needs a shape so
            // the rest of the analysis can finish.
            Some(Kind::Object | Kind::Bool | Kind::Null | Kind::Fn) => {
                changed |= learn_collection(
                    *dest,
                    Shape::Seq(Kind::List, Box::new(Shape::Mixed)),
                    typed,
                )?;
            }
            None => {}
        },
        // `callee(args)` where the callee is a value. Its set of possible
        // routines settles the arity the call must match and the kind it
        // produces; every candidate has to agree, because one site has one
        // calling convention.
        MirInst::CallValue { dest, callee, args, .. } => {
            if kind_of(callee, typed).is_none() {
                changed |= learn_operand(callee, Kind::Fn, typed)?;
            }
            let Some(set) = fn_set(callee, typed) else {
                // Nothing says which function it holds yet; a later round may.
                return Ok(changed);
            };
            let shape = fn_shape(program, &set)?;
            if args.len() < shape.required || args.len() > shape.arity {
                // A count outside the function's range raises the value
                // model's `E033` at run time. The body never runs, but the
                // result still needs a kind so the rest of the analysis works.
                if let Some(kind) = shape.result {
                    changed |= learn_temp(&mut typed.temps, *dest, kind)?;
                }
                return Ok(changed);
            }
            if args.len() != shape.arity {
                // A count inside the default range that lower could not fill
                // (a function value reached through a parameter): still a
                // shape this build cannot pass.
                return Err(unsupported(&format!(
                    "a call through a value with {} argument(s) where the function takes {}",
                    args.len(),
                    shape.arity
                )));
            }
            if let Some(kind) = shape.result {
                changed |= learn_temp(&mut typed.temps, *dest, kind)?;
            }
            if shape.result == Some(Kind::Fn) {
                let mut fns = std::collections::BTreeSet::new();
                for index in &set {
                    fns.extend(program.functions[*index].result_fns.iter().copied());
                }
                if !fns.is_empty() {
                    changed |= learn_fn(&Operand::Temp(*dest), &fns, typed)?;
                }
            }
            return Ok(changed);
        }
        // `<value> သည် <type>`: the answer is a bool. The operand's own kind
        // is not learned -- a test works on any value, and one whose kind is
        // known only at run time carries its tag in the pair.
        MirInst::IsType { dest, .. } | MirInst::IsNumber { dest, .. } => {
            changed |= learn_temp(&mut typed.temps, *dest, Kind::Bool)?;
        }
        other => {
            let _ = other;
        }
    }
    Ok(changed)
}

/// One round of learning from a call to a builtin the slice emits.
fn learn_builtin(
    builtin: Builtin,
    name: &str,
    args: &[Operand],
    dest: Temp,
    typed: &mut Typed,
) -> Result<bool, String> {
    match builtin {
        Builtin::Abs => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            let Some(kind) = kind_of(&args[0], typed) else {
                // Nothing says yet. The kind settles once whatever produces
                // the argument is typed (a caller tells a parameter, say);
                // it is never defaulted here, because a float argument would
                // then contradict that default.
                return Ok(false);
            };
            // A `null` argument raises the value model's no-line `E110` at
            // run time (step 8H); every other non-number keeps its refusal.
            if kind == Kind::Null {
                return learn_temp(&mut typed.temps, dest, Kind::Int);
            }
            if kind == Kind::Object {
                return learn_temp(&mut typed.temps, dest, Kind::Int);
            }
            // A value whose kind is only known at run time: the code checks
            // the tag (int or float) and answers a tagged pair.
            if kind == Kind::Dynamic {
                return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
            }
            if !kind.is_number() {
                return Err(number_error(name, kind));
            }
            learn_temp(&mut typed.temps, dest, kind)
        }
        // The rounding builtins take one number and give an int, whatever the
        // argument is: the interpreter converts it to a double, rounds it and
        // casts the result with `as i64`.
        Builtin::Floor | Builtin::Ceil | Builtin::Round => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            if let Some(kind) = kind_of(&args[0], typed) {
                // `null` raises the value model's `E110` at run time (8H), and
                // a dynamic value checks its tag where the program runs.
                if !kind.is_number() && kind != Kind::Null && kind != Kind::Dynamic && kind != Kind::Object {
                    return Err(number_error(name, kind));
                }
            }
            learn_temp(&mut typed.temps, dest, Kind::Int)
        }
        // `trim` takes one text and answers text with its leading and trailing
        // Unicode whitespace removed. The runtime compares the bytes of the
        // scalars `char::is_whitespace` names, so the rule is the
        // interpreter's `str::trim` exactly, whatever the script.
        Builtin::Trim => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Str | Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Str)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `input(prompt)` writes the prompt and answers one line of text, so
        // its argument is text and the result is always text. A value whose
        // kind is only known at run time checks its tag where the program runs.
        Builtin::Input => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                // A settled object raises the value model's `E110` with the
                // call line at run time, catchable by a clause.
                Some(Kind::Str | Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Str)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `upper` takes one text and answers a fresh text in which every
        // scalar is replaced by its Unicode uppercase mapping -- the
        // interpreter's `str::to_uppercase`. The runtime's table is generated
        // from `char::to_uppercase` at build time, so a mapping that is longer
        // than its input (`ß` to `SS`) is the interpreter's answer too.
        // `lower` is the same table with the `Final_Sigma` rule: a word-final
        // capital sigma becomes `ς`, which the runtime decides from the text
        // around it, so `ΑΣ` is `ας` exactly as the interpreter answers.
        Builtin::Upper | Builtin::Lower => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Str | Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Str)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `sqrt` takes one number and answers a float whatever the argument
        // is: the interpreter converts an int to a double and takes its root,
        // so `sqrt(16)` is `4.0` rather than `4`.
        Builtin::Sqrt => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            if let Some(kind) = kind_of(&args[0], typed) {
                if !kind.is_number() && kind != Kind::Null && kind != Kind::Dynamic && kind != Kind::Object {
                    return Err(number_error(name, kind));
                }
            }
            learn_temp(&mut typed.temps, dest, Kind::Float)
        }
        // `str(x)` (and its Myanmar spellings) is the display text of an int,
        // float, bool or string. The result is always a string, whatever the
        // argument turns out to be, so the destination can settle at once.
        Builtin::Str => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                // `str(null)` is the text `null`, and `str(obj)` an object's
                // `repr`; both are the interpreter's `display` form.
                Some(
                    Kind::Int
                    | Kind::Float
                    | Kind::Bool
                    | Kind::Str
                    | Kind::Null
                    | Kind::Object
                    | Kind::List
                    | Kind::Tuple
                    | Kind::Set
                    | Kind::Dict,
                ) => {}
                // A value read out of a mixed collection carries its tag at
                // run time, and `to_str` spells whatever kind it names.
                Some(Kind::Dynamic) => {}
                // A function value's text is its label, which the instruction
                // walk settles once the routine is known.
                Some(Kind::Fn) => {}
                Some(other) => {
                    return Err(unsupported(&format!("a `{}` of a {}", name, other.name())))
                }
                None => {}
            }
            learn_temp(&mut typed.temps, dest, Kind::Str)
        }
        // The conversion builtins take one value. `int`, `float` and `bool`
        // have a single result kind; `ကိန်း` answers either int or float, so
        // its destination is dynamic and carries the tag the runtime chose.
        Builtin::Int | Builtin::Float | Builtin::Bool | Builtin::Num => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            let kind = match builtin {
                Builtin::Int => Kind::Int,
                Builtin::Float => Kind::Float,
                Builtin::Bool => Kind::Bool,
                _ => Kind::Dynamic,
            };
            learn_temp(&mut typed.temps, dest, kind)
        }
        // `len` over a collection is the descriptor's length word. A string's
        // length is counted in grapheme clusters, which needs the text helper
        // the native runtime does not carry yet, so it is refused.
        Builtin::Len => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(kind) if kind.is_collection() => learn_temp(&mut typed.temps, dest, Kind::Int),
                Some(Kind::Str) => learn_temp(&mut typed.temps, dest, Kind::Int),
                Some(Kind::Dynamic) => learn_temp(&mut typed.temps, dest, Kind::Int),
                // The interpreter's no-line `E110` is written at run time.
                Some(Kind::Null) => learn_temp(&mut typed.temps, dest, Kind::Int),
                // Any other settled kind is the value model's `E110` at run
                // time with the call's line (a `null` keeps its no-line form).
                Some(_) => learn_temp(&mut typed.temps, dest, Kind::Int),
                None => Ok(false),
            }
        }
        // `keys(d)` is the dict's keys in insertion order -- the same list a
        // `for` loop over the dict walks, which the runtime already builds.
        Builtin::Keys => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Dict) => {
                    learn_collection(dest, Shape::list(Shape::Scalar(Kind::Str)), typed)
                }
                // A collection whose kind is only known at run time: dispatch
                // on its tag (dict); other tags raise `E110`. A settled object
                // raises the value model's `E110` with the call line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                }
                // The interpreter reports `E110` for anything else; the build
                // refuses with the same code and wording (no line).
                Some(other) => Err(builtin_error(
                    name,
                    &format!("အဘိဓာန် လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `values(d)` is the dict's values in insertion order, as a list: the
        // runtime copies each pair's value word with its own tag. The dict's
        // value shape settles the list's element shape, so a dict of lists
        // stays readable at the second level.
        Builtin::Values => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Dict) => {
                    let values = elems_of(&args[0], typed)
                        .map(|shape| shape.element())
                        .unwrap_or(Shape::Unsettled);
                    learn_collection(dest, Shape::list(values), typed)
                }
                // A settled object raises the value model's `E110` with the
                // call line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("အဘိဓာန် လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `entries(d)` is one `(key, value)` tuple per pair, in insertion
        // order. A tuple keeps one shape per position, so `entry[0]` is the
        // string key and `entry[1]` whatever the dict's values are.
        Builtin::Entries => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Dict) => {
                    let values = elems_of(&args[0], typed)
                        .map(|shape| shape.element())
                        .unwrap_or(Shape::Unsettled);
                    let pair = Shape::Tuple(vec![Shape::Scalar(Kind::Str), values]);
                    learn_collection(dest, Shape::list(pair), typed)
                }
                // A settled object raises the value model's `E110` with the
                // call line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("အဘိဓာန် လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `sum(xs)` totals a list, tuple or set of numbers. The interpreter
        // accumulates in a double and answers an int -- its `as i64` cast --
        // unless a float appeared, so the element shape settles the result
        // kind; an unknown shape is refused rather than guessed.
        Builtin::Sum => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(kind) if kind.is_collection() => {
                    let element = elems_of(&args[0], typed).map(|shape| shape.element());
                    match element {
                        // A heterogeneous collection totals at run time: each
                        // tag decides whether it is a number, so the answer is
                        // a dynamic value and a non-number raises `E110`.
                        Some(element) if element.is_mixed() => {
                            learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                        }
                        Some(element) if !element.is_unknown() => match element.kind() {
                            Kind::Int => learn_temp(&mut typed.temps, dest, Kind::Int),
                            Kind::Float => learn_temp(&mut typed.temps, dest, Kind::Float),
                            // The interpreter's per-item `E110`, word for word.
                            other => Err(builtin_error(
                                name,
                                &format!("ကိန်းများ လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                            )),
                        },
                        // Nothing to add: the interpreter answers the int 0.
                        _ => learn_temp(&mut typed.temps, dest, Kind::Int),
                    }
                }
                // A value whose collection kind is only known at run time:
                // the code dispatches on its tag (list, tuple or set), and
                // the answer keeps its own int/float tag in a pair. A settled
                // object raises the value model's `E110` with the call line at
                // run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                }
                // A `null` is the value model's no-line `E110` at run time
                // (step 8H); the sentence is the one below.
                Some(Kind::Null) => learn_temp(&mut typed.temps, dest, Kind::Int),
                Some(other) => Err(builtin_error(
                    name,
                    &format!("ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `slice(xs, start[, end])` answers a fresh list of the elements
        // between two positions. Text slices by grapheme cluster, which needs
        // the Unicode tables, so it is refused by name; a dict is not a
        // sequence and gets the interpreter's `E110`, as does a wrong arity.
        // The result is a list whatever the source was, so it keeps the
        // element shape (a slice of a set is a list of that set's members).
        Builtin::Slice => {
            if args.len() < 2 || args.len() > 3 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::slice_args_needed_detail(args.len()),
                ));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::List | Kind::Tuple | Kind::Set) => {
                    let mut changed = false;
                    for arg in &args[1..] {
                        changed |= learn_index_operand(arg, typed)?;
                    }
                    let elements = elems_of(&args[0], typed)
                        .map(|shape| shape.element())
                        .unwrap_or(Shape::Unsettled);
                    changed |= learn_collection(dest, Shape::list(elements), typed)?;
                    Ok(changed)
                }
                // A text slices by cluster, and the pieces are joined back
                // into one string of exactly those characters.
                Some(Kind::Str) => {
                    let mut changed = false;
                    for arg in &args[1..] {
                        changed |= learn_index_operand(arg, typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Str)?;
                    Ok(changed)
                }
                // A value whose collection kind is only known at run time:
                // the code dispatches on its tag (text, list, tuple, set,
                // dict); the answer keeps its own tag in a pair.
                Some(Kind::Dynamic) => {
                    let mut changed = false;
                    for arg in &args[1..] {
                        changed |= learn_index_operand(arg, typed)?;
                    }
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Dynamic)?;
                    Ok(changed)
                }
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                Some(Kind::Object) => learn_temp(&mut typed.temps, dest, Kind::Dynamic),
                Some(other) => Err(builtin_error(
                    name,
                    &format!("စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `contains(hay, needle)`: text asks whether the needle is a
        // substring of it; a list, tuple or set asks whether the needle equals
        // one of its elements, and a dict whether it is a key. The comparison
        // is the runtime's own equality, so any needle kind fits a collection
        // and a heterogeneous collection answers by each element's own tag.
        Builtin::Contains => {
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::contains_args_needed_detail(args.len()),
                ));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::Str) => {
                    match kind_of(&args[1], typed) {
                        Some(Kind::Str) => {}
                        // A run-time read's tag is not known here, so the
                        // code generator checks it at run time: an `E110`
                        // when it is not text, the text routine otherwise.
                        Some(Kind::Dynamic) => {}
                        Some(other) => {
                            return Err(builtin_error(
                                name,
                                &crate::shared::errors::contains_needle_needed_detail(
                                    other.mm_name(),
                                ),
                            ))
                        }
                        None => return Ok(false),
                    }
                    learn_temp(&mut typed.temps, dest, Kind::Bool)
                }
                Some(Kind::List | Kind::Tuple | Kind::Set | Kind::Dict) => {
                    learn_temp(&mut typed.temps, dest, Kind::Bool)
                }
                // The runtime tag decides between text and a collection: the
                // code generator branches on it where the program runs.
                Some(Kind::Dynamic) => {
                    learn_temp(&mut typed.temps, dest, Kind::Bool)
                }
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                Some(Kind::Object) => learn_temp(&mut typed.temps, dest, Kind::Bool),
                Some(other) => Err(builtin_error(
                    name,
                    &crate::shared::errors::contains_haystack_needed_detail(other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `join(xs, sep)` spells every element the way `print` does and puts
        // the separator between them, for a list, tuple or set. The
        // interpreter checks the separator first, so this does too, and its
        // `E110` for a first argument that is not a collection is kept word
        // for word. An element that is itself a collection joins too: the
        // runtime's string builder appends the interpreter's `repr` form, so a
        // list of lists, tuples or dicts needs no special case here.
        Builtin::Join => {
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::two_args_needed_detail(args.len()),
                ));
            }
            match kind_of(&args[1], typed) {
                Some(Kind::Str) => {}
                // A run-time read's tag is checked where the program runs, and
                // a settled object raises the value model's `E110` with the
                // call line there.
                Some(Kind::Dynamic | Kind::Object) => {}
                Some(other) => {
                    return Err(builtin_error(
                        name,
                        &crate::shared::errors::join_separator_needed_detail(other.mm_name()),
                    ))
                }
                None => return Ok(false),
            }
            match kind_of(&args[0], typed) {
                Some(Kind::List | Kind::Tuple | Kind::Set) => {
                    learn_temp(&mut typed.temps, dest, Kind::Str)
                }
                // The runtime tag decides what the value is, checked where
                // the program runs, and a settled object is the value model's
                // run-time `E110` with the call line.
                Some(Kind::Dynamic | Kind::Object) => {
                    learn_temp(&mut typed.temps, dest, Kind::Str)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &crate::shared::errors::join_collection_needed_detail(other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `split(text, sep)` answers the pieces between the separator's
        // occurrences, as a list of text. Both arguments have to be text and
        // the interpreter matches the pair together, so its single `E110`
        // sentence is the one used here. An empty separator asks for grapheme
        // clusters -- a Myanmar syllable must not be cut in half -- and that
        // needs the syllable table the native runtime does not carry, so it is
        // refused rather than split by scalar value.
        Builtin::Split => {
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::two_args_needed_detail(args.len()),
                ));
            }
            match (kind_of(&args[0], typed), kind_of(&args[1], typed)) {
                // A settled object raises the value model's `E110` with the
                // call line at run time, catchable by a clause.
                (Some(Kind::Str | Kind::Object), Some(Kind::Str | Kind::Object)) => {
                    learn_collection(dest, Shape::list(Shape::Scalar(Kind::Str)), typed)
                }
                // A run-time tag is checked where the program runs; a
                // non-text argument is the interpreter's `E110`.
                (Some(Kind::Dynamic), _) | (_, Some(Kind::Dynamic)) => {
                    learn_collection(dest, Shape::list(Shape::Scalar(Kind::Str)), typed)
                }
                (Some(_), Some(_)) => Err(builtin_error(
                    name,
                    crate::shared::errors::SPLIT_PAIR_NEEDED,
                )),
                _ => Ok(false),
            }
        }
        // `starts_with(text, part)` and `ends_with(text, part)` ask whether a
        // text begins or ends with another one, by bytes -- which is exactly
        // the interpreter's `str::starts_with`/`str::ends_with`, and needs no
        // grapheme table because a prefix of a UTF-8 text is still text.
        // Both arguments have to be text and the interpreter matches the pair
        // together, so its single `E110` sentence is the one used here.
        Builtin::StartsWith | Builtin::EndsWith => {
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::two_args_needed_detail(args.len()),
                ));
            }
            match (kind_of(&args[0], typed), kind_of(&args[1], typed)) {
                // A settled object raises the value model's `E110` with the
                // call line at run time, catchable by a clause.
                (Some(Kind::Str | Kind::Object), Some(Kind::Str | Kind::Object)) => {
                    learn_temp(&mut typed.temps, dest, Kind::Bool)
                }
                // A run-time tag is checked where the program runs; any other
                // settled kind is the interpreter's `E110`.
                (Some(Kind::Dynamic), _) | (_, Some(Kind::Dynamic)) => {
                    learn_temp(&mut typed.temps, dest, Kind::Bool)
                }
                (Some(_), Some(_)) => {
                    Err(builtin_error(name, crate::shared::errors::TEXT_PAIR_NEEDED))
                }
                _ => Ok(false),
            }
        }
        // `replace(text, from, to)` answers the text with every non-overlapping
        // occurrence of `from` replaced by `to`, which is the interpreter's
        // `str::replace` over bytes -- no grapheme table, because a replacement
        // never has to find a cluster boundary. An empty `from` answers the
        // text unchanged, exactly as the interpreter does. All three arguments
        // have to be text and the interpreter matches the triple together, so
        // its single `E110` sentence is the one used here.
        Builtin::Replace => {
            if args.len() != 3 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::three_args_needed_detail(args.len()),
                ));
            }
            let kinds: Vec<Option<Kind>> = args.iter().map(|arg| kind_of(arg, typed)).collect();
            let dynamic = kinds
                .iter()
                .any(|kind| matches!(kind, Some(Kind::Dynamic) | Some(Kind::Object)));
            let settled_text = kinds.iter().all(|kind| {
                matches!(
                    kind,
                    None | Some(Kind::Str) | Some(Kind::Dynamic) | Some(Kind::Object)
                )
            });
            if dynamic && settled_text {
                // A run-time tag is checked where the program runs.
                learn_temp(&mut typed.temps, dest, Kind::Str)
            } else if kinds.iter().all(|kind| *kind == Some(Kind::Str)) {
                learn_temp(&mut typed.temps, dest, Kind::Str)
            } else if kinds.iter().any(Option::is_none) {
                Ok(false)
            } else {
                Err(builtin_error(
                    name,
                    crate::shared::errors::REPLACE_TEXT_NEEDED,
                ))
            }
        }
        // `enumerate(xs)` is one `(index, value)` tuple per element, in order,
        // for a list, tuple or set. The runtime copies each element's stored
        // tag into its tuple, so a heterogeneous collection enumerates too.
        // The interpreter also counts a string's grapheme clusters, which needs
        // the syllable table, so that is refused by name; a dict is not a
        // sequence and keeps the interpreter's `E110`.
        Builtin::Enumerate => {
            if args.len() != 1 {
                return Err(one_arg_error(name, args.len()));
            }
            match kind_of(&args[0], typed) {
                Some(Kind::List | Kind::Tuple | Kind::Set) => {
                    // A pair keeps one shape per position -- the index is
                    // always an int and the value whatever the source holds --
                    // so `pair[0]` and `pair[1]` are both readable, even when
                    // the source mixes kinds.
                    let elements = elems_of(&args[0], typed)
                        .map(|shape| shape.element())
                        .unwrap_or(Shape::Unsettled);
                    let pair = Shape::Tuple(vec![Shape::Scalar(Kind::Int), elements]);
                    learn_collection(dest, Shape::list(pair), typed)
                }
                // A text enumerates its clusters, one `(index, cluster)`
                // tuple each, like any other sequence.
                Some(Kind::Str) => {
                    let pair =
                        Shape::Tuple(vec![Shape::Scalar(Kind::Int), Shape::Scalar(Kind::Str)]);
                    learn_collection(dest, Shape::list(pair), typed)
                }
                // A run-time tag decides between a collection and text; the
                // pair's value keeps no settled shape, since it may be either.
                // A settled object raises the value model's `E110` with the
                // call line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    let pair = Shape::Tuple(vec![Shape::Scalar(Kind::Int), Shape::Unsettled]);
                    learn_collection(dest, Shape::list(pair), typed)
                }
                Some(other) => Err(builtin_error(
                    name,
                    &format!("စုစည်းမှု သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `push`/`append` appends one value to the list the first argument
        // names and answers the new length, exactly as the interpreter does.
        // The argument has to be that variable (a value is a copy, so writing
        // back to it would be invisible), and the appended value has to fit
        // the element shape the list already has.
        Builtin::Push => {
            if args.is_empty() {
                return Err(builtin_error(name, &push_value_needed_detail(0)));
            }
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &push_value_needed_detail(args.len() - 1),
                ));
            }
            if !matches!(args[0], Operand::Var(_)) {
                // The first argument is not a variable: the call compiles and
                // raises the value model's `E110` with the call's line at run
                // time; the result (the new length) still gets a kind.
                return learn_temp(&mut typed.temps, dest, Kind::Int);
            }
            match kind_of(&args[0], typed) {
                Some(Kind::List) => {
                    // The value joins the element shape, and a value of
                    // another kind is refused by `learn_stored` with the same
                    // wording a store of it would use.
                    let mut changed = learn_stored(&args[0], &args[1], None, typed)?;
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Int)?;
                    Ok(changed)
                }
                // A collection whose kind is only known at run time: the code
                // dispatches on its tag (a list is pushed to; other tags raise
                // `E110`).
                Some(Kind::Dynamic) => {
                    let changed = learn_temp(&mut typed.temps, dest, Kind::Int)?;
                    Ok(changed)
                }
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                Some(Kind::Object) => {
                    let changed = learn_temp(&mut typed.temps, dest, Kind::Int)?;
                    Ok(changed)
                }
                Some(other) => Err(builtin_error(name, &list_needed_detail(other.mm_name()))),
                None => Ok(false),
            }
        }
        // `pop` drops the last element of the list the first argument names
        // and answers that element. The list has to be a variable (the
        // interpreter's rule for every mutating builtin) and its elements have
        // to be known to type the result; a list whose element kind is still
        // unknown leaves the result untyped, which a *use* of it refuses the
        // way any unknowable kind is refused.
        Builtin::Pop => {
            let Some(base) = args.first() else {
                return Err(builtin_error(name, PUSH_NEEDS_LIST_VARIABLE));
            };
            if !matches!(base, Operand::Var(_)) {
                // The first argument is not a variable: the call compiles and
                // raises the value model's `E110` with the call's line at run
                // time; the dropped element's kind is the dynamic pair.
                if args.len() != 1 {
                    return Err(builtin_error(name, LIST_ONLY_NEEDED));
                }
                return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
            }
            match kind_of(base, typed) {
                Some(Kind::List) => {}
                // A collection whose kind is only known at run time: the code
                // dispatches on its tag (a list is popped; other tags raise
                // `E110`) and the dropped element keeps its own tag.
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                Some(Kind::Dynamic | Kind::Object) => {
                    if args.len() != 1 {
                        return Err(builtin_error(name, LIST_ONLY_NEEDED));
                    }
                    return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
                }
                Some(other) => {
                    return Err(builtin_error(name, &list_needed_detail(other.mm_name())))
                }
                None => return Ok(false),
            }
            if args.len() != 1 {
                return Err(builtin_error(name, LIST_ONLY_NEEDED));
            }
            match elems_of(base, typed).map(|shape| shape.element()) {
                // A heterogeneous list answers the element's own pair: its tag
                // travels with it, so the answer is a dynamic value.
                Some(element) if element.is_mixed() => {
                    learn_temp(&mut typed.temps, dest, Kind::Dynamic)
                }
                Some(element) if !element.is_unknown() => {
                    let mut changed = learn_temp(&mut typed.temps, dest, element.kind())?;
                    if element.holds_elements() {
                        changed |= learn_shape(&Operand::Temp(dest), element, typed)?;
                    }
                    Ok(changed)
                }
                _ => Ok(false),
            }
        }
        // `insert(xs, at, v)` puts one value at `at` (which may equal the
        // length, appending) and answers the new length. The index is an int
        // and the value joins the element shape, like a `push`.
        Builtin::Insert => {
            let Some(base) = args.first() else {
                return Err(builtin_error(name, PUSH_NEEDS_LIST_VARIABLE));
            };
            if !matches!(base, Operand::Var(_)) {
                // The first argument is not a variable: the call compiles and
                // raises the value model's `E110` with the call's line at run
                // time; the result (the new length) still gets a kind.
                if args.len() != 3 {
                    return Err(builtin_error(
                        name,
                        &insert_args_needed_detail(args.len() - 1),
                    ));
                }
                return learn_temp(&mut typed.temps, dest, Kind::Int);
            }
            match kind_of(base, typed) {
                Some(Kind::List) => {}
                // A collection whose kind is only known at run time: the code
                // dispatches on its tag (a list is inserted into; other tags
                // raise `E110`) and answers the new length. A settled object
                // raises the value model's `E110` with the call line at run
                // time.
                Some(Kind::Dynamic | Kind::Object) => {
                    if args.len() != 3 {
                        return Err(builtin_error(
                            name,
                            &insert_args_needed_detail(args.len() - 1),
                        ));
                    }
                    let mut changed = learn_index_operand(&args[1], typed)?;
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Int)?;
                    return Ok(changed);
                }
                Some(other) => {
                    return Err(builtin_error(name, &list_needed_detail(other.mm_name())))
                }
                None => return Ok(false),
            }
            if args.len() != 3 {
                return Err(builtin_error(
                    name,
                    &insert_args_needed_detail(args.len() - 1),
                ));
            }
            let mut changed = learn_index_operand(&args[1], typed)?;
            changed |= learn_stored(base, &args[2], None, typed)?;
            changed |= learn_temp(&mut typed.temps, dest, Kind::Int)?;
            Ok(changed)
        }
        // `remove(xs, at)` drops the element at `at` and answers it.
        Builtin::Remove => {
            let Some(base) = args.first() else {
                return Err(builtin_error(name, PUSH_NEEDS_LIST_VARIABLE));
            };
            if !matches!(base, Operand::Var(_)) {
                // The first argument is not a variable: the call compiles and
                // raises the value model's `E110` with the call's line at run
                // time; the removed element's kind is the dynamic pair.
                if args.len() != 2 {
                    return Err(builtin_error(
                        name,
                        &remove_index_needed_detail(args.len() - 1),
                    ));
                }
                return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
            }
            match kind_of(base, typed) {
                Some(Kind::List) => {}
                // A collection whose kind is only known at run time: the code
                // dispatches on its tag (a list is removed from; other tags
                // raise `E110`) and the removed element keeps its own tag. A
                // settled object raises the value model's `E110` with the call
                // line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    if args.len() != 2 {
                        return Err(builtin_error(
                            name,
                            &remove_index_needed_detail(args.len() - 1),
                        ));
                    }
                    let mut changed = learn_index_operand(&args[1], typed)?;
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Dynamic)?;
                    return Ok(changed);
                }
                Some(other) => {
                    return Err(builtin_error(name, &list_needed_detail(other.mm_name())))
                }
                None => return Ok(false),
            }
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &remove_index_needed_detail(args.len() - 1),
                ));
            }
            let mut changed = learn_index_operand(&args[1], typed)?;
            if let Some(element) = elems_of(base, typed).map(|shape| shape.element()) {
                if element.is_mixed() {
                    changed |= learn_temp(&mut typed.temps, dest, Kind::Dynamic)?;
                } else if !element.is_unknown() {
                    changed |= learn_temp(&mut typed.temps, dest, element.kind())?;
                }
            }
            Ok(changed)
        }
        // `sort` answers an ascending copy and reverses the binding to it. The
        // runtime has a fast path for ints, floats and strings; every other
        // element shape is sorted by the tag-aware runtime sort, which raises
        // `E110` with the call's line for a pair with no order.
        Builtin::Sort => {
            let Some(base) = args.first() else {
                return Err(builtin_error(name, PUSH_NEEDS_LIST_VARIABLE));
            };
            if !matches!(base, Operand::Var(_)) {
                // The first argument is not a variable: the call compiles and
                // raises the value model's `E110` with the call's line at run
                // time; the sorted list's kind is the dynamic pair.
                if args.len() != 1 {
                    return Err(builtin_error(name, LIST_ONLY_NEEDED));
                }
                return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
            }
            match kind_of(base, typed) {
                Some(Kind::List) => {}
                // A collection whose kind is only known at run time: the code
                // dispatches on its tag (a list is sorted; other tags raise
                // `E110`) and answers a tagged value. A settled object raises
                // the value model's `E110` with the call line at run time.
                Some(Kind::Dynamic | Kind::Object) => {
                    if args.len() != 1 {
                        return Err(builtin_error(name, LIST_ONLY_NEEDED));
                    }
                    return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
                }
                Some(other) => {
                    return Err(builtin_error(name, &list_needed_detail(other.mm_name())))
                }
                None => return Ok(false),
            }
            if args.len() != 1 {
                return Err(builtin_error(name, LIST_ONLY_NEEDED));
            }
            // An empty list has no settled element shape: the runtime sort
            // copies it and finds no pair to compare, as the interpreter does.
            let element = elems_of(base, typed)
                .map(|shape| shape.element())
                .unwrap_or(Shape::Unsettled);
            learn_collection(dest, Shape::list(element), typed)
        }
        // `reverse` answers a list or tuple with its elements in the opposite
        // order. The interpreter reverses a list *variable* in place and any
        // other value as a copy; the code generator writes the fresh
        // descriptor back for the first case and leaves the binding alone for
        // the second, so both match. Text is reversed by character, which
        // needs the Unicode tables the native runtime does not carry.
        Builtin::Reverse => {
            if args.len() != 1 {
                return Err(builtin_error(name, &reverse_arg_needed_detail(args.len())));
            }
            match kind_of(&args[0], typed) {
                Some(kind @ (Kind::List | Kind::Tuple)) => {
                    let shape = elems_of(&args[0], typed)
                        .unwrap_or(Shape::Seq(kind, Box::new(Shape::Unsettled)));
                    // A tuple's positions travel with its elements, so
                    // `reverse(pair)[0]` is the pair's last position.
                    let shape = match (kind, shape) {
                        (Kind::Tuple, Shape::Tuple(mut positions)) => {
                            positions.reverse();
                            Shape::Tuple(positions)
                        }
                        (_, other) => other,
                    };
                    learn_collection(dest, shape, typed)
                }
                // A text reverses by cluster: `မာ` becomes `မာ` itself, not
                // `ာမ` with the vowel sign in front.
                Some(Kind::Str) => learn_temp(&mut typed.temps, dest, Kind::Str),
                // A value whose tag is only known at run time: the code
                // dispatches on that tag (list, tuple or text) and keeps the
                // answer's tag in a pair.
                Some(Kind::Dynamic) => learn_temp(&mut typed.temps, dest, Kind::Dynamic),
                // A settled object raises the value model's `E110` with the
                // call's line at run time, catchable by a clause.
                Some(Kind::Object) => learn_temp(&mut typed.temps, dest, Kind::Dynamic),
                Some(other) => Err(builtin_error(
                    name,
                    &reverse_value_needed_detail(other.mm_name()),
                )),
                None => Ok(false),
            }
        }
        // `find(text, needle)` answers in clusters, not bytes: the runtime
        // finds the bytes and counts the clusters of the text before the hit,
        // which is the number `s[i]` and `len` use. Both arguments have to be
        // text, and the interpreter reports one `E110` sentence otherwise.
        Builtin::Find => {
            if args.len() != 2 {
                return Err(builtin_error(
                    name,
                    &crate::shared::errors::two_args_needed_detail(args.len()),
                ));
            }
            for arg in args {
                match kind_of(arg, typed) {
                    // A settled object raises the value model's `E110` with the
                    // call line at run time, catchable by a clause.
                    Some(Kind::Str | Kind::Dynamic | Kind::Object) => {}
                    Some(_) => {
                        return Err(builtin_error(
                            name,
                            "ရှာဖွေမည့် စာသား နှင့် ရှာရမည့် စာသား နှစ်ခု လိုအပ်ပါသည်",
                        ))
                    }
                    None => return Ok(false),
                }
            }
            learn_temp(&mut typed.temps, dest, Kind::Int)
        }
        Builtin::Min | Builtin::Max => {
            if args.is_empty() {
                // The interpreter's wording, which it uses for both names.
                return Err(builtin_error(
                    name,
                    crate::shared::errors::MIN_MAX_NEEDS_VALUE,
                ));
            }
            // The candidates are numbers. An int and a float may be mixed:
            // the interpreter compares them as doubles and answers whichever
            // argument won, so the result keeps that argument's own kind. The
            // slice answers a `{tag, word}` pair then, and the code generator
            // builds it at run time; otherwise the single kind stands.
            // A `null` candidate raises the value model's no-line `E110` at
            // run time (N1-1), so it is accepted next to the numbers; the
            // result is dynamic because its path always raises.
            let mut kind: Option<Kind> = None;
            let mut mixed = false;
            let mut saw_null = false;
            let mut dynamic_arg = false;
            for arg in args {
                let Some(known) = kind_of(arg, typed) else {
                    continue;
                };
                if known == Kind::Null {
                    saw_null = true;
                    continue;
                }
                if known == Kind::Dynamic {
                    dynamic_arg = true;
                    continue;
                }
                match kind {
                    Some(existing) if existing != known => {
                        if existing.is_number() && known.is_number() {
                            mixed = true;
                        } else {
                            return Err(unsupported(&format!(
                                "`{}` over a {} and a {} (the slice needs one kind)",
                                name,
                                existing.name(),
                                known.name()
                            )));
                        }
                    }
                    _ => kind = Some(known),
                }
            }
            if kind.is_none() && !saw_null && !dynamic_arg {
                return Ok(false);
            }
            if let Some(kind) = kind {
                if !kind.is_number() {
                    return Err(unsupported(&format!(
                        "`{}` over {} values (only numbers are in the slice)",
                        name,
                        kind.name()
                    )));
                }
            }
            let mut changed = false;
            for arg in args {
                let settled = if mixed || saw_null || dynamic_arg {
                    match kind_of(arg, typed) {
                        Some(known) => known,
                        None => continue,
                    }
                } else {
                    kind.expect("a numeric candidate was seen")
                };
                changed |= learn_operand(arg, settled, typed)?;
            }
            let dest_kind = if mixed || saw_null || dynamic_arg {
                Kind::Dynamic
            } else {
                kind.expect("a numeric candidate was seen")
            };
            changed |= learn_temp(&mut typed.temps, dest, dest_kind)?;
            Ok(changed)
        }
    }
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Int => "int",
            Kind::Float => "float",
            Kind::Bool => "bool",
            Kind::Str => "string",
            Kind::List => "list",
            Kind::Tuple => "tuple",
            Kind::Set => "set",
            Kind::Dict => "dict",
            Kind::Object => "object",
            Kind::Dynamic => "dynamic",
            Kind::Null => "null",
            Kind::Fn => "function",
        }
    }

    /// The runtime `Value` tag number the code generator writes for this kind
    /// as a collection element. Floats and bools use the descriptor-only tags
    /// because their word decides how to print them.
    pub(crate) fn tag(self) -> u64 {
        use crate::runtime::value::{
            TAG_BOOL, TAG_DICT, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET,
            TAG_STR, TAG_TUPLE,
        };
        match self {
            Kind::Int => TAG_INT,
            // `null` is the tag with no payload; the printer already writes
            // `null` for it.
            Kind::Null => TAG_NULL,
            // A function value only reaches a collection if the analyzer let
            // one through, which it does not: the tag is here for the dump and
            // for a future object runtime.
            Kind::Fn => crate::runtime::value::TAG_FUNCTION,
            Kind::Float => TAG_FLOAT,
            Kind::Bool => TAG_BOOL,
            Kind::Str => TAG_STR,
            Kind::List => TAG_LIST,
            Kind::Tuple => TAG_TUPLE,
            Kind::Set => TAG_SET,
            Kind::Dict => TAG_DICT,
            Kind::Object => TAG_OBJECT,
            // A dynamic element is never written with one tag: every element
            // keeps its own kind's tag, and the analyzer refuses a value whose
            // kind varies before this can be asked.
            Kind::Dynamic => 0,
        }
    }

    /// The kind's name as the interpreter's `E110` spells it. The text comes
    /// from the shared error layer, so both engines use the same words.
    pub(crate) fn mm_name(self) -> &'static str {
        match self {
            Kind::Int => crate::shared::errors::KIND_INT_MM,
            Kind::Float => crate::shared::errors::KIND_FLOAT_MM,
            Kind::Bool => crate::shared::errors::KIND_BOOL_MM,
            Kind::Str => crate::shared::errors::KIND_STR_MM,
            Kind::List => "စာရင်း",
            Kind::Tuple => "အစု",
            Kind::Set => "အုပ်စု",
            Kind::Dict => "အဘိဓာန်",
            Kind::Object => "class object",
            Kind::Dynamic => "အမျိုးမျိုးသော တန်ဖိုး",
            Kind::Null => "null",
            Kind::Fn => "လုပ်ဆောင်ချက်",
        }
    }
}

/// The shape of a value's contents: what it holds and, when that is itself a
/// collection, what *it* holds.
///
/// A list and a set hold one shape for every element and a dict one shape for
/// its values, so those are a `Seq`/`Dict` around a single inner shape. A
/// tuple keeps one shape per position, which is what lets `pair[0]` be an int
/// while `pair[1]` is a string -- a single element shape cannot say that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Nothing is settled yet: an empty literal, or a value no one reads. A
    /// read out of it has no static kind.
    Unsettled,
    /// Elements of more than one kind, decided at run time. A read out of it
    /// has no static kind either, so it is refused where it happens.
    Mixed,
    /// A value of one kind that holds nothing.
    Scalar(Kind),
    /// A sequence -- a list, a set, or a loop's view of a tuple -- whose
    /// elements all have `inner`.
    Seq(Kind, Box<Shape>),
    /// A dict, whose values all have `inner` (its keys are strings).
    Dict(Box<Shape>),
    /// A tuple: one shape per position.
    Tuple(Vec<Shape>),
}

impl Shape {
    /// A list whose elements have `inner`.
    fn list(inner: Shape) -> Shape {
        Shape::Seq(Kind::List, Box::new(inner))
    }

    /// The kind of a value with this shape. `Unsettled` and `Mixed` are both
    /// "no static kind", which is what `Dynamic` means elsewhere.
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Shape::Unsettled | Shape::Mixed => Kind::Dynamic,
            Shape::Scalar(kind) | Shape::Seq(kind, _) => *kind,
            Shape::Dict(_) => Kind::Dict,
            Shape::Tuple(_) => Kind::Tuple,
        }
    }

    /// A shape that is not one settled kind.
    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self, Shape::Unsettled | Shape::Mixed)
    }

    /// A shape the run time decides, element by element.
    fn is_mixed(&self) -> bool {
        matches!(self, Shape::Mixed)
    }

    /// Whether a read out of this shape can be indexed again.
    fn holds_elements(&self) -> bool {
        matches!(self, Shape::Seq(..) | Shape::Dict(_) | Shape::Tuple(_))
    }

    /// What one element of this collection looks like when the position is not
    /// known at build time: a list's elements, a dict's values, or what every
    /// position of a tuple agrees on.
    pub(crate) fn element(&self) -> Shape {
        match self {
            Shape::Seq(_, inner) | Shape::Dict(inner) => (**inner).clone(),
            Shape::Tuple(positions) => positions
                .iter()
                .cloned()
                .reduce(|left, right| widen_shape(&left, &right))
                .unwrap_or(Shape::Unsettled),
            Shape::Mixed => Shape::Mixed,
            Shape::Unsettled | Shape::Scalar(_) => Shape::Unsettled,
        }
    }

    /// The shape one step of indexing answers. A tuple resolves the position
    /// when it is a constant; any other collection, and a tuple indexed by a
    /// running value, answers what all its positions agree on.
    fn step(&self, position: Option<i64>) -> Shape {
        match self {
            Shape::Seq(_, inner) | Shape::Dict(inner) => (**inner).clone(),
            Shape::Tuple(positions) => match position {
                Some(index) if index >= 0 && (index as usize) < positions.len() => {
                    positions[index as usize].clone()
                }
                _ => self.element(),
            },
            Shape::Mixed => Shape::Mixed,
            Shape::Unsettled | Shape::Scalar(_) => Shape::Unsettled,
        }
    }

    /// The shape after `value` is written into one element (or, with no
    /// constant position, into one no one can name). A value of another kind
    /// makes that place mixed rather than a different settled kind.
    fn stored(&self, position: Option<i64>, value: Shape) -> Shape {
        match self {
            Shape::Seq(kind, inner) => Shape::Seq(*kind, Box::new(widen_shape(inner, &value))),
            Shape::Dict(inner) => Shape::Dict(Box::new(widen_shape(inner, &value))),
            Shape::Tuple(positions) => {
                let mut next = positions.clone();
                match position {
                    Some(index) if index >= 0 && (index as usize) < next.len() => {
                        let slot = index as usize;
                        next[slot] = widen_shape(&next[slot], &value);
                    }
                    // No constant position: any of them could have been the
                    // one written, so every one of them widens.
                    _ => {
                        for slot in &mut next {
                            *slot = widen_shape(slot, &value);
                        }
                    }
                }
                Shape::Tuple(next)
            }
            other => other.clone(),
        }
    }

    /// Whether `self` says everything `existing` said and perhaps more: an
    /// inner shape where `existing` had none, a position where it had none.
    fn refines(&self, existing: &Shape) -> bool {
        match (existing, self) {
            (Shape::Unsettled, _) => true,
            (Shape::Mixed, Shape::Mixed) => true,
            (Shape::Scalar(left), Shape::Scalar(right)) => left == right,
            (Shape::Seq(left, inner), Shape::Seq(right, mine)) => {
                left == right && mine.refines(inner)
            }
            (Shape::Dict(inner), Shape::Dict(mine)) => mine.refines(inner),
            (Shape::Tuple(theirs), Shape::Tuple(mine)) => {
                theirs.len() == mine.len()
                    && mine
                        .iter()
                        .zip(theirs)
                        .all(|(mine, theirs)| mine.refines(theirs))
            }
            _ => false,
        }
    }
}

/// How a shape reads in a refusal: `int`, `list of int`,
/// `tuple of (int, string)`.
fn shape_name(shape: &Shape) -> String {
    match shape {
        Shape::Unsettled => "an unsettled collection".to_string(),
        Shape::Mixed => Kind::Dynamic.name().to_string(),
        Shape::Scalar(kind) => kind.name().to_string(),
        Shape::Seq(kind, inner) => format!("{} of {}", kind.name(), shape_name(inner)),
        Shape::Dict(inner) => format!("dict of {}", shape_name(inner)),
        Shape::Tuple(positions) => format!(
            "tuple of ({})",
            positions
                .iter()
                .map(shape_name)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The shape of a value: its kind, plus what a collection holds.
fn shape_of(operand: &Operand, typed: &Typed) -> Option<Shape> {
    let kind = kind_of(operand, typed)?;
    if !kind.is_collection() {
        return Some(Shape::Scalar(kind));
    }
    Some(match elems_of(operand, typed) {
        Some(shape) => shape,
        // A collection whose contents nobody has settled yet.
        None => match kind {
            Kind::Dict => Shape::Dict(Box::new(Shape::Unsettled)),
            Kind::Tuple => Shape::Tuple(Vec::new()),
            other => Shape::Seq(other, Box::new(Shape::Unsettled)),
        },
    })
}

/// Merge two shapes, allowing one to say less than the other: an empty
/// literal's elements are not known yet, so `Unsettled` beside anything is the
/// other shape. A genuine disagreement (`int` and `string`) returns `None`.
fn merge_shapes(a: &Shape, b: &Shape) -> Option<Shape> {
    match (a, b) {
        (Shape::Unsettled, other) | (other, Shape::Unsettled) => Some(other.clone()),
        (Shape::Scalar(left), Shape::Scalar(right)) if left == right => Some(a.clone()),
        (Shape::Seq(left, inner), Shape::Seq(right, mine)) if left == right => {
            Some(Shape::Seq(*left, Box::new(merge_shapes(inner, mine)?)))
        }
        (Shape::Dict(inner), Shape::Dict(mine)) => {
            Some(Shape::Dict(Box::new(merge_shapes(inner, mine)?)))
        }
        (Shape::Tuple(theirs), Shape::Tuple(mine)) if theirs.len() == mine.len() => {
            Some(Shape::Tuple(
                theirs
                    .iter()
                    .zip(mine)
                    .map(|(theirs, mine)| merge_shapes(theirs, mine))
                    .collect::<Option<Vec<_>>>()?,
            ))
        }
        _ if a == b => Some(a.clone()),
        _ => None,
    }
}

/// The common element shape of a sequence literal, or `None` while every
/// element's shape is still unknown. Two different element kinds make the
/// shape `Mixed`: the runtime stores a tag beside every element, so a
/// heterogeneous literal is one ordinary descriptor.
fn items_shape(items: &[Operand], typed: &Typed) -> Option<Shape> {
    let mut shape: Option<Shape> = None;
    for item in items {
        let Some(item_shape) = shape_of(item, typed) else {
            continue;
        };
        shape = Some(match &shape {
            Some(existing) => widen_shape(existing, &item_shape),
            None => item_shape,
        });
    }
    shape
}

/// Merge two shapes into one that describes both, marking a disagreement
/// `Mixed`. `Unsettled` beside anything is the other shape, because a
/// collection that started empty simply has not settled its contents yet.
fn widen_shape(a: &Shape, b: &Shape) -> Shape {
    match (a, b) {
        (Shape::Unsettled, other) | (other, Shape::Unsettled) => other.clone(),
        (Shape::Scalar(left), Shape::Scalar(right)) if left == right => a.clone(),
        (Shape::Seq(left, inner), Shape::Seq(right, mine)) if left == right => {
            Shape::Seq(*left, Box::new(widen_shape(inner, mine)))
        }
        (Shape::Dict(inner), Shape::Dict(mine)) => Shape::Dict(Box::new(widen_shape(inner, mine))),
        (Shape::Tuple(theirs), Shape::Tuple(mine)) if theirs.len() == mine.len() => Shape::Tuple(
            theirs
                .iter()
                .zip(mine)
                .map(|(theirs, mine)| widen_shape(theirs, mine))
                .collect(),
        ),
        _ if a == b => a.clone(),
        _ => Shape::Mixed,
    }
}

/// The interpreter's `E132` sentence without its line clause: a JSON text the
/// compiler reads still names what went wrong and where.
pub(crate) fn json_parse_error(e: crate::stdlib::json::ParseError) -> String {
    format!("E132 JSON စာသားကို ဖတ်၍မရပါ - {} (အက္ခရာအမှတ် {})", e.what, e.at)
}

/// The shape of a parsed JSON constant, so the value's kind (and its elements')
/// is known exactly where an interpreting run would know it from the values.
fn json_shape(value: &crate::stdlib::json::Json) -> Shape {
    use crate::stdlib::json::Json;
    match value {
        Json::Null => Shape::Scalar(Kind::Null),
        Json::Bool(_) => Shape::Scalar(Kind::Bool),
        Json::Int(_) => Shape::Scalar(Kind::Int),
        Json::Float(_) => Shape::Scalar(Kind::Float),
        Json::Str(_) => Shape::Scalar(Kind::Str),
        Json::Arr(items) => {
            let inner = items
                .iter()
                .map(json_shape)
                .reduce(|a, b| widen_shape(&a, &b))
                .unwrap_or(Shape::Unsettled);
            Shape::list(inner)
        }
        Json::Obj(members) => {
            let inner = members
                .iter()
                .map(|(_, member)| json_shape(member))
                .reduce(|a, b| widen_shape(&a, &b))
                .unwrap_or(Shape::Unsettled);
            Shape::Dict(Box::new(inner))
        }
    }
}

/// Record that a collection operand holds `shape`, without contradicting a
/// shape some other instruction already settled.
fn learn_element(operand: &Operand, shape: Shape, typed: &mut Typed) {
    match operand {
        Operand::Temp(temp) => {
            typed.elems.entry(*temp).or_insert(shape);
        }
        Operand::Var(var) => {
            typed.var_elems.entry(*var).or_insert(shape);
        }
        _ => {}
    }
}

/// The shape recorded for a collection operand, if it is known.
fn elems_of(operand: &Operand, typed: &Typed) -> Option<Shape> {
    match operand {
        Operand::Temp(temp) => typed.elems.get(temp).cloned(),
        Operand::Var(var) => typed.var_elems.get(var).cloned(),
        _ => None,
    }
}

/// Learn the shape of an operand that is read from: `Option` says whether
/// anything new was settled, and a contradiction is refused by name.
fn learn_shape(operand: &Operand, shape: Shape, typed: &mut Typed) -> Result<bool, String> {
    let (existing, label) = match operand {
        Operand::Temp(temp) => (typed.elems.get(temp).cloned(), format!("t{}", temp)),
        Operand::Var(var) => (typed.var_elems.get(var).cloned(), var.to_string()),
        _ => return Ok(false),
    };
    match existing {
        Some(existing) if existing == shape => Ok(false),
        Some(existing) if shape.refines(&existing) => {
            match operand {
                Operand::Temp(temp) => typed.elems.insert(*temp, shape),
                Operand::Var(var) => typed.var_elems.insert(*var, shape),
                _ => None,
            };
            Ok(true)
        }
        Some(existing) if existing.refines(&shape) => Ok(false),
        Some(existing) => Err(unsupported(&format!(
            "the collection in {} holding {} and {} elements",
            label,
            shape_name(&existing),
            shape_name(&shape)
        ))),
        None => {
            match operand {
                Operand::Temp(temp) => typed.elems.insert(*temp, shape),
                Operand::Var(var) => typed.var_elems.insert(*var, shape),
                _ => None,
            };
            Ok(true)
        }
    }
}

/// The position an index names, when it is a constant.
fn const_position(operand: &Operand) -> Option<i64> {
    match operand {
        Operand::Const(Const::Int(position)) => Some(*position),
        _ => None,
    }
}

/// One indexing step: the destination gets the shape of one element of the
/// base, resolved to a position for a tuple, so `grid[0][1]` reads an int out
/// of a list of lists and `pair[1]` a string out of a tuple.
fn learn_indexed(
    dest: Temp,
    base: &Operand,
    index: &Operand,
    typed: &mut Typed,
) -> Result<bool, String> {
    let Some(shape) = elems_of(base, typed) else {
        return Ok(false);
    };
    let element = shape.step(const_position(index));
    // A dynamic element is read as `Dynamic`: the code generator leaves the
    // address of the element's own `{ tag, word }` pair in the temporary, so
    // its tag travels with the value instead of being guessed here. A shape
    // nothing has settled yet (an empty or never-written collection) says
    // nothing, so nothing is learned from it either.
    if element.is_mixed() {
        return learn_temp(&mut typed.temps, dest, Kind::Dynamic);
    }
    if element.is_unknown() {
        return Ok(false);
    }
    let mut changed = learn_temp(&mut typed.temps, dest, element.kind())?;
    if element.holds_elements() {
        changed |= learn_shape(&Operand::Temp(dest), element, typed)?;
    }
    Ok(changed)
}

/// Type a value written into an element. When the target's element shape is
/// known the value must match the whole shape (a list of ints cannot take a
/// list of strings at the second level); an empty collection adopts the shape
/// of the value being written, so later reads are typed from it. `position` is
/// the element's position when the store names one, which is how a tuple keeps
/// its positions apart.
fn learn_stored(
    base: &Operand,
    value: &Operand,
    position: Option<i64>,
    typed: &mut Typed,
) -> Result<bool, String> {
    let dynamic_value = kind_of(value, typed) == Some(Kind::Dynamic);
    let Some(target) = elems_of(base, typed) else {
        if dynamic_value {
            if let Some(kind) = kind_of(base, typed) {
                let shape = match kind {
                    Kind::Dict => Shape::Dict(Box::new(Shape::Mixed)),
                    Kind::Tuple => Shape::Tuple(vec![Shape::Mixed]),
                    other => Shape::Seq(other, Box::new(Shape::Mixed)),
                };
                learn_element(base, shape, typed);
                return Ok(true);
            }
            return Err(unsupported(
                "a store of an element whose kind varies (the collection holds more than one kind)",
            ));
        }
        if let (Some(value_shape), Some(kind)) = (shape_of(value, typed), kind_of(base, typed)) {
            let shape = match kind {
                Kind::Dict => Shape::Dict(Box::new(value_shape)),
                Kind::Tuple => Shape::Tuple(vec![value_shape]),
                other => Shape::Seq(other, Box::new(value_shape)),
            };
            learn_element(base, shape, typed);
            return Ok(true);
        }
        return Ok(false);
    };
    let element = target.element();
    // A collection that already holds more than one kind takes any value: the
    // runtime writes the value's own tag beside its word, and a read of it is
    // refused as `Dynamic`.
    if element.is_mixed() {
        return Ok(false);
    }
    // A value whose kind is only known at run time carries its own tag, so the
    // stored element becomes mixed and a later read keeps that tag.
    if dynamic_value {
        set_element(base, target.stored(position, Shape::Mixed), typed);
        return Ok(true);
    }
    if let Some(value_shape) = shape_of(value, typed) {
        if element.is_unknown() || widen_shape(&element, &value_shape) != element {
            // An empty collection adopts the shape of what is written into it;
            // a value of another kind makes that place mixed. Either way the
            // value's own kind is not the element kind, so it is not learned
            // as one.
            set_element(base, target.stored(position, value_shape), typed);
            return Ok(true);
        }
    }
    if element.is_unknown() {
        return Ok(false);
    }
    let mut changed = learn_operand(value, element.kind(), typed)?;
    changed |= refine_element(base, target, typed);
    Ok(changed)
}

/// Replace a collection operand's shape with a wider one.
fn set_element(operand: &Operand, shape: Shape, typed: &mut Typed) -> bool {
    match operand {
        Operand::Temp(temp) => {
            if typed.elems.get(temp) == Some(&shape) {
                return false;
            }
            typed.elems.insert(*temp, shape);
            true
        }
        Operand::Var(var) => {
            if typed.var_elems.get(var) == Some(&shape) {
                return false;
            }
            typed.var_elems.insert(*var, shape);
            true
        }
        _ => false,
    }
}

/// Tighten a recorded shape to a more specific, compatible one (`list of
/// unsettled` becomes `list of int` once a non-empty inner list is seen).
fn refine_element(operand: &Operand, shape: Shape, typed: &mut Typed) -> bool {
    match operand {
        Operand::Temp(temp) => match typed.elems.get(temp) {
            Some(existing) if existing != &shape && shape.refines(existing) => {
                typed.elems.insert(*temp, shape);
                true
            }
            Some(_) => false,
            None => {
                typed.elems.insert(*temp, shape);
                true
            }
        },
        Operand::Var(var) => match typed.var_elems.get(var) {
            Some(existing) if existing != &shape && shape.refines(existing) => {
                typed.var_elems.insert(*var, shape);
                true
            }
            Some(_) => false,
            None => {
                typed.var_elems.insert(*var, shape);
                true
            }
        },
        _ => false,
    }
}

/// Record that `dest` is a collection shaped `shape`, tightening a shape that
/// is already recorded when the new one only says more.
fn learn_collection(dest: Temp, shape: Shape, typed: &mut Typed) -> Result<bool, String> {
    let kind = shape.kind();
    if let Some(existing) = typed.temps.get(&dest) {
        if *existing != kind {
            return Err(unsupported(&format!(
                "the value in t{} being used as a {} and as a {}",
                dest,
                existing.name(),
                kind.name()
            )));
        }
    }
    let mut changed = learn_temp(&mut typed.temps, dest, kind)?;
    match typed.elems.get(&dest) {
        Some(existing) if existing == &shape => {}
        Some(existing) if shape.refines(existing) => {
            typed.elems.insert(dest, shape);
            changed = true;
        }
        Some(existing) if existing.refines(&shape) => {}
        Some(existing) => {
            // Elements that settle to different kinds only say the collection
            // is heterogeneous: widen the element shape to `Mixed` instead of
            // refusing a literal whose items became known on a later round.
            let widened = widen_shape(existing, &shape);
            if widened != *existing {
                typed.elems.insert(dest, widened);
                changed = true;
            }
        }
        None => {
            typed.elems.insert(dest, shape);
            changed = true;
        }
    }
    Ok(changed)
}

fn kind_of(operand: &Operand, typed: &Typed) -> Option<Kind> {
    match operand {
        Operand::Const(Const::Int(_)) => Some(Kind::Int),
        Operand::Const(Const::Float(_)) => Some(Kind::Float),
        Operand::Const(Const::Bool(_)) => Some(Kind::Bool),
        Operand::Const(Const::Str(_)) => Some(Kind::Str),
        Operand::Const(Const::Null) => Some(Kind::Null),
        Operand::Fn(_) => Some(Kind::Fn),
        Operand::Temp(temp) => typed.temps.get(temp).copied(),
        Operand::Var(var) => typed.vars.get(var).copied(),
        _ => None,
    }
}

/// Record that `operand` holds `kind`, refusing a contradiction.
/// Learn an index operand: its kind comes from its own definition, never from
/// the index position. Forcing int here would widen an object (or another
/// settled kind) to dynamic; leaving it lets the code generator raise the
/// value model's `E048` at run time instead.
fn learn_index_operand(_operand: &Operand, _typed: &mut Typed) -> Result<bool, String> {
    Ok(false)
}

fn learn_operand(operand: &Operand, kind: Kind, typed: &mut Typed) -> Result<bool, String> {
    match operand {
        // A dynamic destination accepts a value of any kind: the store boxes
        // the value with its own tag instead of narrowing it here.
        _ if kind == Kind::Dynamic => Ok(false),
        Operand::Const(constant) => {
            let actual = match constant {
                Const::Int(_) => Kind::Int,
                Const::Bool(_) => Kind::Bool,
                Const::Str(_) => Kind::Str,
                Const::Float(_) => Kind::Float,
                Const::Null => Kind::Null,
            };
            if actual == kind {
                Ok(false)
            } else {
                Err(unsupported(&format!(
                    "using a {} where a {} is needed",
                    actual.name(),
                    kind.name()
                )))
            }
        }
        Operand::Temp(temp) => learn_temp(&mut typed.temps, *temp, kind),
        Operand::Var(var) => learn_var(&mut typed.vars, *var, kind),
        Operand::Name(name) => Err(unsupported(&format!("the run-time name \"{}\"", name))),
        Operand::Fn(_) if kind == Kind::Fn => Ok(false),
        Operand::Fn(_) => Err(unsupported(&format!(
            "using a function where a {} is needed",
            kind.name()
        ))),
    }
}

/// A coordinate or a size: any number. The interpreter takes a
/// `ကိန်းပြည့်` or a `ဒဿမ` through its own `as_f64`, so a compiled
/// program takes both too (an int is widened where it is passed).
fn learn_app_number(operand: &Operand, typed: &mut Typed) -> Result<bool, String> {
    match operand {
        Operand::Const(Const::Int(_)) | Operand::Const(Const::Float(_)) => Ok(false),
        _ => match kind_of(operand, typed) {
            Some(Kind::Int | Kind::Float) => Ok(false),
            Some(other) => Err(unsupported(&format!(
                "an `App` coordinate of a {} (it wants a number)",
                other.name()
            ))),
            None => Err(unsupported("an `App` coordinate whose kind is not settled")),
        },
    }
}

fn learn_temp(map: &mut HashMap<Temp, Kind>, temp: Temp, kind: Kind) -> Result<bool, String> {
    learn_kind(map, temp, kind)
}

fn learn_var(map: &mut HashMap<VarId, Kind>, var: VarId, kind: Kind) -> Result<bool, String> {
    learn_kind(map, var, kind)
}

/// Two kinds that disagree widen to `Dynamic`: the value carries its own tag,
/// so a binding or parameter that holds more than one kind stays usable and
/// every read is checked by that tag where it matters.
fn widen_kind(existing: Kind, kind: Kind) -> Option<Kind> {
    if existing == kind {
        Some(existing)
    } else {
        Some(Kind::Dynamic)
    }
}

/// Shared "learn or confirm" step: a second, different kind widens the entry.
fn learn_kind<K: std::hash::Hash + Eq + Copy>(
    map: &mut HashMap<K, Kind>,
    key: K,
    kind: Kind,
) -> Result<bool, String> {
    match map.get(&key).copied() {
        Some(existing) => {
            let merged = widen_kind(existing, kind).unwrap_or(Kind::Dynamic);
            if merged != existing {
                map.insert(key, merged);
                Ok(true)
            } else {
                Ok(false)
            }
        }
        None => {
            map.insert(key, kind);
            Ok(true)
        }
    }
}

/// Which routines a value may be, when it is a function value at all.
/// Record the text `print`/`str` writes for a function value: the routine's
/// name, or `<fn>` for a lambda. A value that may hold two routines has no
/// single name, so it is refused instead of printing one of them.
fn remember_fn_label(
    operand: &Operand,
    typed_fn: &mut Typed,
    program: &TypedProgram,
) -> Result<(), String> {
    let label = match fn_set(operand, typed_fn) {
        Some(set) if set.len() == 1 => {
            let index = *set.iter().next().expect("one routine");
            match program.names.get(index) {
                Some(name) if name != "<lambda>" => name.clone(),
                _ => "<fn>".to_string(),
            }
        }
        _ => {
            return Err(unsupported(
                "printing a function value whose routine is not known at build time",
            ))
        }
    };
    match operand {
        Operand::Temp(temp) => {
            typed_fn.fn_labels.insert(*temp, label);
        }
        Operand::Var(var) => {
            typed_fn.var_fn_labels.insert(*var, label);
        }
        // `Operand::Fn(index)` carries its routine in the operand, so the code
        // generator reads the name from the program's own list.
        _ => {}
    }
    Ok(())
}

fn fn_set(operand: &Operand, typed: &Typed) -> Option<std::collections::BTreeSet<usize>> {
    match operand {
        Operand::Fn(index) => Some(std::iter::once(*index).collect()),
        Operand::Temp(temp) => typed.fns.get(temp).cloned(),
        Operand::Var(var) => typed.var_fns.get(var).cloned(),
        _ => None,
    }
}

/// Record that `operand` may hold any of `set`; `true` when the set grew.
fn learn_fn(
    operand: &Operand,
    set: &std::collections::BTreeSet<usize>,
    typed: &mut Typed,
) -> Result<bool, String> {
    match operand {
        Operand::Temp(temp) => {
            let entry = typed.fns.entry(*temp).or_default();
            let before = entry.len();
            entry.extend(set.iter().copied());
            Ok(entry.len() != before)
        }
        Operand::Var(var) => {
            let entry = typed.var_fns.entry(*var).or_default();
            let before = entry.len();
            entry.extend(set.iter().copied());
            Ok(entry.len() != before)
        }
        // A function literal is already exactly one routine.
        _ => Ok(false),
    }
}

/// What every candidate in `set` agrees on, or a refusal when they differ.
fn fn_shape(
    typed: &TypedProgram,
    set: &std::collections::BTreeSet<usize>,
) -> Result<FnShape, String> {
    let mut shape: Option<FnShape> = None;
    for index in set {
        let meta = typed
            .fn_meta
            .get(*index)
            .ok_or_else(|| format!("internal: fn#{} is not a function", index))?;
        let candidate = FnShape {
            arity: meta.arity,
            required: meta.required,
            captures: meta.captures,
            result: typed.functions[*index].result,
        };
        shape = Some(match shape {
            None => candidate,
            Some(existing) => {
                if existing.arity != candidate.arity {
                    return Err(unsupported(&format!(
                        "one call site reaching functions with {} and {} parameters",
                        existing.arity, candidate.arity
                    )));
                }
                if existing.required != candidate.required {
                    return Err(unsupported(
                        "one call site reaching functions with different default counts",
                    ));
                }
                if existing.captures != candidate.captures {
                    return Err(unsupported(
                        "one call site reaching a function that captures and one that does not",
                    ));
                }
                match (existing.result, candidate.result) {
                    (Some(left), Some(right)) if left != right => {
                        return Err(unsupported(&format!(
                            "one call site reaching functions returning a {} and a {}",
                            left.name(),
                            right.name()
                        )))
                    }
                    (Some(kind), _) => FnShape {
                        result: Some(kind),
                        ..candidate
                    },
                    (None, _) => FnShape {
                        result: candidate.result,
                        ..existing
                    },
                }
            }
        });
    }
    shape.ok_or_else(|| "internal: a function value with no routine".to_string())
}

fn read_operands(instruction: &MirInst) -> Vec<&Operand> {
    match instruction {
        MirInst::Binary { lhs, rhs, .. }
        | MirInst::Compare { lhs, rhs, .. }
        | MirInst::GuardZero { lhs, rhs, .. } => vec![lhs, rhs],
        MirInst::Call { args, .. } => args.iter().collect(),
        MirInst::Not { value, .. }
        | MirInst::Neg { value, .. }
        | MirInst::Move { value, .. }
        | MirInst::StoreVar { value, .. }
        | MirInst::SetError { value, .. } => vec![value],
        MirInst::Print(value) | MirInst::Eval(value) => vec![value],
        MirInst::List { items, .. } | MirInst::Tuple { items, .. } | MirInst::Set { items, .. } => {
            items.iter().collect()
        }
        MirInst::Dict { pairs, .. } => pairs.iter().flat_map(|(key, value)| [key, value]).collect(),
        MirInst::Index { base, indices, .. } => {
            std::iter::once(base).chain(indices.iter()).collect()
        }
        MirInst::Len { value, .. }
        | MirInst::Items { value, .. }
        | MirInst::IsNumber { value, .. } => vec![value],
        MirInst::Destructure { value, .. } => vec![value],
        MirInst::StoreIndex {
            base,
            indices,
            value,
            ..
        } => std::iter::once(base)
            .chain(indices.iter())
            .chain(std::iter::once(value))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::builder::Builder;

    fn function(body: impl FnOnce(&mut Builder)) -> MirFn {
        let mut builder = Builder::new();
        body(&mut builder);
        builder.finish("<main>".to_string(), Vec::new(), Vec::new())
    }

    fn program_of(functions: Vec<MirFn>) -> MirProgram {
        MirProgram {
            functions,
            libraries: Vec::new(),
        }
    }

    #[test]
    fn an_int_and_a_bool_have_their_own_kinds() {
        let function = function(|builder| {
            let int = builder.temp();
            let flag = builder.temp();
            builder.emit(MirInst::Move {
                dest: int,
                value: Operand::Const(Const::Int(3)),
            });
            builder.emit(MirInst::Move {
                dest: flag,
                value: Operand::Const(Const::Bool(true)),
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("kinds");
        let main = &typed.functions[0];
        assert_eq!(main.temps.values().filter(|k| **k == Kind::Int).count(), 1);
        assert_eq!(main.temps.values().filter(|k| **k == Kind::Bool).count(), 1);
    }

    #[test]
    fn a_call_to_a_missing_function_is_refused_by_name() {
        let function = function(|builder| {
            let dest = builder.temp();
            builder.emit(MirInst::Call {
                dest,
                name: "f".to_string(),
                args: Vec::new(),
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let error = analyze(&program_of(vec![function])).expect_err("no such function");
        assert!(error.contains("E177"), "{}", error);
        assert!(error.contains("function call"), "{}", error);
    }

    #[test]
    fn dividing_two_ints_learns_a_float() {
        let function = function(|builder| {
            let dest = builder.temp();
            builder.emit(MirInst::Binary {
                dest,
                op: '/',
                lhs: Operand::Const(Const::Int(7)),
                rhs: Operand::Const(Const::Int(2)),
            line: 1,
            target: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("division is in the slice");
        assert!(
            typed.functions[0]
                .temps
                .values()
                .any(|kind| *kind == Kind::Float),
            "the quotient of two ints is a float"
        );
    }

    #[test]
    fn a_remainder_follows_the_promoted_kind() {
        let mut mixed = None;
        let mut ints = None;
        let function = function(|builder| {
            let dest = builder.temp();
            mixed = Some(dest);
            builder.emit(MirInst::Binary {
                dest,
                op: '%',
                lhs: Operand::Const(Const::Float(5.5)),
                rhs: Operand::Const(Const::Int(2)),
            line: 1,
            target: 0,
            });
            let dest = builder.temp();
            ints = Some(dest);
            builder.emit(MirInst::Binary {
                dest,
                op: '%',
                lhs: Operand::Const(Const::Int(7)),
                rhs: Operand::Const(Const::Int(2)),
            line: 1,
            target: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("remainders are in the slice");
        let temps = &typed.functions[0].temps;
        assert_eq!(
            temps.get(&mixed.expect("a temporary")),
            Some(&Kind::Float),
            "a remainder with a float operand is a float"
        );
        assert_eq!(
            temps.get(&ints.expect("a temporary")),
            Some(&Kind::Int),
            "two ints keep the int remainder"
        );
    }

    #[test]
    fn comparing_two_strings_is_in_the_slice() {
        let mut dest_id = None;
        let function = function(|builder| {
            let dest = builder.temp();
            dest_id = Some(dest);
            builder.emit(MirInst::Compare {
                dest,
                op: "==".to_string(),
                lhs: Operand::Const(Const::Str("a".to_string())),
                rhs: Operand::Const(Const::Str("b".to_string())),
                line: 1,
            target: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed =
            analyze(&program_of(vec![function])).expect("string comparison is in the slice");
        assert_eq!(
            typed.functions[0].temps.get(&dest_id.expect("a temporary")),
            Some(&Kind::Bool)
        );
    }

    #[test]
    fn abs_keeps_the_kind_of_its_argument() {
        let function = function(|builder| {
            let int = builder.temp();
            let float = builder.temp();
            builder.emit(MirInst::Call {
                dest: int,
                name: "abs".to_string(),
                args: vec![Operand::Const(Const::Int(-3))],
                line: 0,
            });
            builder.emit(MirInst::Call {
                dest: float,
                name: "abs".to_string(),
                args: vec![Operand::Const(Const::Float(-1.5))],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("abs is in the slice");
        let kinds: Vec<Kind> = typed.functions[0].temps.values().copied().collect();
        assert!(kinds.contains(&Kind::Int), "abs(-3) is an int");
        assert!(kinds.contains(&Kind::Float), "abs(-1.5) is a float");
    }

    #[test]
    fn min_and_max_take_one_numeric_kind() {
        let function = function(|builder| {
            let low = builder.temp();
            let high = builder.temp();
            builder.emit(MirInst::Call {
                dest: low,
                name: "min".to_string(),
                args: vec![
                    Operand::Const(Const::Int(3)),
                    Operand::Const(Const::Int(1)),
                    Operand::Const(Const::Int(2)),
                ],
                line: 0,
            });
            builder.emit(MirInst::Call {
                dest: high,
                name: "max".to_string(),
                args: vec![
                    Operand::Const(Const::Float(1.5)),
                    Operand::Const(Const::Float(2.5)),
                ],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("min/max are in the slice");
        let kinds: Vec<Kind> = typed.functions[0].temps.values().copied().collect();
        assert!(kinds.contains(&Kind::Int), "min of ints is an int");
        assert!(kinds.contains(&Kind::Float), "max of floats is a float");
    }

    #[test]
    fn min_with_a_null_is_dynamic() {
        // `min(null, 1)` always raises `E110` at run time (N1-1), so its
        // result has no static number kind.
        let mut dest = None;
        let function = function(|builder| {
            let temporary = builder.temp();
            dest = Some(temporary);
            builder.emit(MirInst::Call {
                dest: temporary,
                name: "min".to_string(),
                args: vec![
                    Operand::Const(Const::Null),
                    Operand::Const(Const::Int(1)),
                ],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("min with null is in the slice");
        assert_eq!(typed.functions[0].temps.get(&dest.unwrap()), Some(&Kind::Dynamic));
    }

    #[test]
    fn min_mixing_an_int_and_a_float_is_dynamic() {
        // `min(1, 2.5)` answers whichever argument won, in its own kind, so the
        // destination has no static kind (step 8C).
        let mut dest = None;
        let function = function(|builder| {
            let temporary = builder.temp();
            dest = Some(temporary);
            builder.emit(MirInst::Call {
                dest: temporary,
                name: "min".to_string(),
                args: vec![
                    Operand::Const(Const::Int(1)),
                    Operand::Const(Const::Float(2.5)),
                ],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("mixed min is in the slice");
        assert_eq!(typed.functions[0].temps.get(&dest.unwrap()), Some(&Kind::Dynamic));
    }

    #[test]
    fn rounding_builtins_give_an_int_for_any_number() {
        let function = function(|builder| {
            let from_float = builder.temp();
            let from_int = builder.temp();
            builder.emit(MirInst::Call {
                dest: from_float,
                name: "floor".to_string(),
                args: vec![Operand::Const(Const::Float(2.5))],
                line: 0,
            });
            builder.emit(MirInst::Call {
                dest: from_int,
                name: "ceil".to_string(),
                args: vec![Operand::Const(Const::Int(3))],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("rounding is in the slice");
        assert_eq!(typed.functions[0].temps.len(), 2);
        assert!(typed.functions[0]
            .temps
            .values()
            .all(|kind| *kind == Kind::Int));
    }

    #[test]
    fn rounding_a_string_is_refused_with_the_interpreters_code() {
        let function = function(|builder| {
            let dest = builder.temp();
            builder.emit(MirInst::Call {
                dest,
                name: "round".to_string(),
                args: vec![Operand::Const(Const::Str("a".to_string()))],
                line: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let error = analyze(&program_of(vec![function])).expect_err("round needs a number");
        assert!(error.starts_with("E110"), "{}", error);
        assert!(error.contains("round"), "{}", error);
        assert!(error.contains("စာသား"), "{}", error);
    }

    #[test]
    fn a_parameter_learns_its_kind_from_the_caller() {
        // fn callee(x) { return x + 1 }  called as callee(2) from main.
        let param = VarId(7);
        let mut callee = Builder::new();
        let x = callee.temp();
        let sum = callee.temp();
        callee.emit(MirInst::Binary {
            dest: sum,
            op: '+',
            lhs: Operand::Var(param),
            rhs: Operand::Const(Const::Int(1)),
        line: 1,
        target: 0,
        });
        callee.emit(MirInst::Move {
            dest: x,
            value: Operand::Var(param),
        });
        callee.terminate(Terminator::Return(Some(Operand::Temp(sum))));
        let callee = callee.finish("callee".to_string(), vec![param], Vec::new());

        let mut main = Builder::new();
        let dest = main.temp();
        main.emit(MirInst::Call {
            dest,
            name: "callee".to_string(),
            args: vec![Operand::Const(Const::Int(2))],
            line: 0,
        });
        main.terminate(Terminator::Exit);
        let main = main.finish("<main>".to_string(), Vec::new(), Vec::new());

        let typed = analyze(&program_of(vec![main, callee])).expect("kinds");
        assert_eq!(typed.functions[1].params, vec![Kind::Int]);
        assert_eq!(typed.functions[1].result, Some(Kind::Int));
    }

    #[test]
    fn a_result_used_by_a_caller_does_not_type_a_void_function() {
        let mut f = Builder::new();
        f.emit(MirInst::Print(Operand::Const(Const::Int(1))));
        f.terminate(Terminator::Return(None));
        let f = f.finish("f".to_string(), Vec::new(), Vec::new());

        let main = function(|builder| {
            let dest = builder.temp();
            builder.emit(MirInst::Call {
                dest,
                name: "f".to_string(),
                args: Vec::new(),
                line: 0,
            });
            let sum = builder.temp();
            builder.emit(MirInst::Binary {
                dest: sum,
                op: '+',
                lhs: Operand::Temp(dest),
                rhs: Operand::Const(Const::Int(1)),
            line: 1,
            target: 0,
            });
            builder.terminate(Terminator::Exit);
        });
        let error = analyze(&program_of(vec![main, f])).expect_err("f returns nothing");
        assert!(error.contains("returns nothing"), "{}", error);
    }

    #[test]
    fn a_parameter_nothing_reveals_is_refused() {
        // fn f(x) { print x } called as f(1) would be fine; here nothing is
        // known because the function is never called and `print` says nothing.
        let param = VarId(3);
        let mut f = Builder::new();
        let x = f.temp();
        f.emit(MirInst::Move {
            dest: x,
            value: Operand::Var(param),
        });
        f.emit(MirInst::Print(Operand::Var(param)));
        f.terminate(Terminator::Return(None));
        let f = f.finish("f".to_string(), vec![param], Vec::new());
        let main = function(|builder| builder.terminate(Terminator::Exit));
        let error = analyze(&program_of(vec![main, f])).expect_err("kind is unknown");
        assert!(error.contains("parameter"), "{}", error);
    }

    #[test]
    fn a_list_index_is_typed_from_its_members() {
        let mut list_id = None;
        let mut item_id = None;
        let function = function(|builder| {
            let list = builder.temp();
            list_id = Some(list);
            builder.emit(MirInst::List {
                dest: list,
                items: vec![Operand::Const(Const::Int(1)), Operand::Const(Const::Int(2))],
            });
            let index = builder.temp();
            builder.emit(MirInst::Move {
                dest: index,
                value: Operand::Const(Const::Int(0)),
            });
            let item = builder.temp();
            item_id = Some(item);
            builder.emit(MirInst::Index {
                dest: item,
                base: Operand::Temp(list),
                indices: vec![Operand::Temp(index)],
                line: 1,
            });
            builder.emit(MirInst::Print(Operand::Temp(item)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("collections are in the slice");
        let main = &typed.functions[0];
        assert_eq!(main.temps.get(&list_id.expect("a list")), Some(&Kind::List));
        assert_eq!(
            main.elems.get(&list_id.expect("a list")),
            Some(&Shape::list(Shape::Scalar(Kind::Int)))
        );
        assert_eq!(main.temps.get(&item_id.expect("an item")), Some(&Kind::Int));
    }

    #[test]
    fn a_nested_index_is_typed_from_the_inner_elements() {
        let mut row_id = None;
        let mut cell_id = None;
        let function = function(|builder| {
            let inner = builder.temp();
            builder.emit(MirInst::List {
                dest: inner,
                items: vec![Operand::Const(Const::Int(1)), Operand::Const(Const::Int(2))],
            });
            let grid = builder.temp();
            builder.emit(MirInst::List {
                dest: grid,
                items: vec![Operand::Temp(inner)],
            });
            // `grid[0]` is a list of ints; `grid[0][1]` is an int.
            let row = builder.temp();
            row_id = Some(row);
            builder.emit(MirInst::Index {
                dest: row,
                base: Operand::Temp(grid),
                indices: vec![Operand::Const(Const::Int(0))],
                line: 3,
            });
            let cell = builder.temp();
            cell_id = Some(cell);
            builder.emit(MirInst::Index {
                dest: cell,
                base: Operand::Temp(row),
                indices: vec![Operand::Const(Const::Int(1))],
                line: 3,
            });
            builder.emit(MirInst::Print(Operand::Temp(cell)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("nested indexing is in the slice");
        let main = &typed.functions[0];
        let row = row_id.expect("a row");
        assert_eq!(main.temps.get(&row).copied(), Some(Kind::List));
        assert_eq!(
            main.elems.get(&row),
            Some(&Shape::list(Shape::Scalar(Kind::Int)))
        );
        assert_eq!(
            main.temps.get(&cell_id.expect("a cell")).copied(),
            Some(Kind::Int)
        );
    }

    #[test]
    fn a_dict_loop_walks_its_keys_as_strings() {
        let mut items_id = None;
        let function = function(|builder| {
            let dict = builder.temp();
            builder.emit(MirInst::Dict {
                dest: dict,
                pairs: vec![(
                    Operand::Const(Const::Str("a".to_string())),
                    Operand::Const(Const::Int(1)),
                )],
                line: 1,
                target: 0,
            });
            let items = builder.temp();
            items_id = Some(items);
            builder.emit(MirInst::Items {
                dest: items,
                value: Operand::Temp(dict),
                line: 1,
            });
            let key = builder.temp();
            builder.emit(MirInst::Index {
                dest: key,
                base: Operand::Temp(items),
                indices: vec![Operand::Const(Const::Int(0))],
                line: 1,
            });
            builder.emit(MirInst::Print(Operand::Temp(key)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("iteration is in the slice");
        let main = &typed.functions[0];
        let items = items_id.expect("the items temporary");
        assert_eq!(main.temps.get(&items).copied(), Some(Kind::List));
        assert_eq!(
            main.elems.get(&items).cloned(),
            Some(Shape::list(Shape::Scalar(Kind::Str)))
        );
    }

    /// `+` of two strings is the interpreter's one string arithmetic and
    /// gives a string; a string beside a number stays refused.
    #[test]
    fn string_concatenation_types_as_a_string() {
        let mut dest_id = None;
        let function = function(|builder| {
            let dest = builder.temp();
            dest_id = Some(dest);
            builder.emit(MirInst::Binary {
                dest,
                op: '+',
                lhs: Operand::Const(Const::Str("မြ".to_string())),
                rhs: Operand::Const(Const::Str("န်မာ".to_string())),
            line: 1,
            target: 0,
            });
            builder.emit(MirInst::Print(Operand::Temp(dest)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("string `+` is in the slice");
        assert_eq!(
            typed.functions[0]
                .temps
                .get(&dest_id.expect("the join"))
                .copied(),
            Some(Kind::Str)
        );
    }

    /// Mixing a string with a number has no arithmetic in the language; it
    /// compiles and raises the value model's `E040` at run time. The result
    /// temporary gets a placeholder kind that is never read.
    #[test]
    fn joining_a_string_with_a_number_compiles_for_a_runtime_e040() {
        let mut dest_id = None;
        let function = function(|builder| {
            let dest = builder.temp();
            dest_id = Some(dest);
            builder.emit(MirInst::Binary {
                dest,
                op: '+',
                lhs: Operand::Const(Const::Str("a".to_string())),
                rhs: Operand::Const(Const::Int(1)),
            line: 1,
            target: 0,
            });
            builder.emit(MirInst::Print(Operand::Temp(dest)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("wrong-kind `+` compiles");
        assert_eq!(
            typed.functions[0]
                .temps
                .get(&dest_id.expect("the join"))
                .copied(),
            Some(Kind::Int)
        );
    }

    /// The interpreter's auto-range binds an `int` counter whatever the
    /// source's kind is, so both an int and a float bound walk `[Int]`.
    #[test]
    fn a_number_loop_walks_ints_from_zero() {
        for (kind, value) in [
            (Kind::Int, Operand::Const(Const::Int(5))),
            (Kind::Float, Operand::Const(Const::Float(2.5))),
        ] {
            let mut items_id = None;
            let function = function(|builder| {
                let items = builder.temp();
                items_id = Some(items);
                builder.emit(MirInst::Items { dest: items, value, line: 1 });
                let item = builder.temp();
                builder.emit(MirInst::Index {
                    dest: item,
                    base: Operand::Temp(items),
                    indices: vec![Operand::Const(Const::Int(0))],
                    line: 1,
                });
                builder.emit(MirInst::Print(Operand::Temp(item)));
                builder.terminate(Terminator::Exit);
            });
            let typed = analyze(&program_of(vec![function]))
                .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
            let main = &typed.functions[0];
            let items = items_id.expect("the items temporary");
            assert_eq!(
                main.temps.get(&items).copied(),
                Some(Kind::List),
                "{kind:?}"
            );
            assert_eq!(
                main.elems.get(&items).cloned(),
                Some(Shape::list(Shape::Scalar(Kind::Int))),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_store_into_a_list_is_typed_from_its_elements() {
        let function = function(|builder| {
            let var = VarId(0);
            let list = builder.temp();
            builder.emit(MirInst::List {
                dest: list,
                items: vec![Operand::Const(Const::Int(1))],
            });
            builder.emit(MirInst::StoreVar {
                var,
                op: None,
                value: Operand::Temp(list),
                line: 0,
                target: 0,
            });
            builder.emit(MirInst::StoreIndex {
                base: Operand::Var(var),
                indices: vec![Operand::Const(Const::Int(0))],
                value: Operand::Const(Const::Int(9)),
                line: 3,
            });
            let read = builder.temp();
            builder.emit(MirInst::Index {
                dest: read,
                base: Operand::Var(var),
                indices: vec![Operand::Const(Const::Int(0))],
                line: 4,
            });
            builder.emit(MirInst::Print(Operand::Temp(read)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("a store is in the slice");
        let main = &typed.functions[0];
        assert_eq!(main.vars.get(&VarId(0)), Some(&Kind::List));
        assert_eq!(
            main.var_elems.get(&VarId(0)),
            Some(&Shape::list(Shape::Scalar(Kind::Int)))
        );
    }

    #[test]
    fn a_store_into_a_string_is_in_the_slice() {
        // Text is immutable, but the refusal is the runtime's `E139`, not a
        // build-time `E177`: the statement compiles and raises at run time.
        let function = function(|builder| {
            let var = VarId(0);
            builder.emit(MirInst::StoreVar {
                var,
                op: None,
                value: Operand::Const(Const::Str("text".to_string())),
                line: 0,
                target: 0,
            });
            builder.emit(MirInst::StoreIndex {
                base: Operand::Var(var),
                indices: vec![Operand::Const(Const::Int(0))],
                value: Operand::Const(Const::Str("x".to_string())),
                line: 2,
            });
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("a text store is in the slice");
        assert_eq!(typed.functions[0].vars.get(&VarId(0)), Some(&Kind::Str));
    }

    #[test]
    fn destructuring_a_string_is_refused_with_the_interpreters_code() {
        let function = function(|builder| {
            builder.emit(MirInst::Destructure {
                names: vec![VarId(0), VarId(1)],
                value: Operand::Const(Const::Str("text".to_string())),
                line: 4,
            });
            builder.terminate(Terminator::Exit);
        });
        let error = analyze(&program_of(vec![function])).expect_err("text has no items");
        assert!(error.contains("E154"), "{error}");
        assert!(error.contains("လိုင်း 4"), "{error}");
    }

    #[test]
    fn a_tuple_with_the_wrong_number_of_names_is_refused() {
        let function = function(|builder| {
            let pair = builder.temp();
            builder.emit(MirInst::Tuple {
                dest: pair,
                items: vec![Operand::Const(Const::Int(1)), Operand::Const(Const::Int(2))],
            });
            builder.emit(MirInst::Destructure {
                names: vec![VarId(0), VarId(1), VarId(2)],
                value: Operand::Temp(pair),
                line: 3,
            });
            builder.terminate(Terminator::Exit);
        });
        let error = analyze(&program_of(vec![function])).expect_err("three names, two items");
        assert!(error.contains("E155"), "{error}");
    }

    #[test]
    fn comparing_two_lists_is_typed_as_a_bool() {
        let mut flag_id = None;
        let function = function(|builder| {
            let left = builder.temp();
            let right = builder.temp();
            builder.emit(MirInst::List {
                dest: left,
                items: vec![Operand::Const(Const::Int(1))],
            });
            builder.emit(MirInst::List {
                dest: right,
                items: vec![Operand::Const(Const::Int(1))],
            });
            let flag = builder.temp();
            flag_id = Some(flag);
            builder.emit(MirInst::Compare {
                dest: flag,
                op: "==".to_string(),
                lhs: Operand::Temp(left),
                rhs: Operand::Temp(right),
                line: 3,
            target: 0,
            });
            builder.emit(MirInst::Print(Operand::Temp(flag)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("equality is in the slice");
        let flag = flag_id.expect("the comparison's temporary");
        assert_eq!(
            typed.functions[0].temps.get(&flag).copied(),
            Some(Kind::Bool)
        );
    }

    #[test]
    fn ordering_two_lists_compiles_to_the_interpreters_error() {
        let function = function(|builder| {
            let left = builder.temp();
            let right = builder.temp();
            builder.emit(MirInst::List {
                dest: left,
                items: vec![Operand::Const(Const::Int(1))],
            });
            builder.emit(MirInst::List {
                dest: right,
                items: vec![Operand::Const(Const::Int(2))],
            });
            let flag = builder.temp();
            builder.emit(MirInst::Compare {
                dest: flag,
                op: "<".to_string(),
                lhs: Operand::Temp(left),
                rhs: Operand::Temp(right),
                line: 3,
            target: 0,
            });
            builder.emit(MirInst::Print(Operand::Temp(flag)));
            builder.terminate(Terminator::Exit);
        });
        // Ordering collections is E042 at run time, not a construct outside
        // the slice, so the analyzer types the comparison and codegen emits
        // the interpreter's panic with this line.
        let typed = analyze(&program_of(vec![function])).expect("E042 is the interpreter's rule");
        assert_eq!(
            typed.functions[0]
                .temps
                .values()
                .filter(|kind| **kind == Kind::Bool)
                .count(),
            1
        );
    }

    /// A literal with two element kinds is one descriptor whose elements keep
    /// their own tags; printing it needs no static element kind, so the shape
    /// is `Dynamic` and the literal compiles.
    #[test]
    fn a_list_with_two_element_kinds_has_a_dynamic_element() {
        let mut list_id = None;
        let function = function(|builder| {
            let list = builder.temp();
            list_id = Some(list);
            builder.emit(MirInst::List {
                dest: list,
                items: vec![
                    Operand::Const(Const::Int(1)),
                    Operand::Const(Const::Str("two".to_string())),
                ],
            });
            builder.emit(MirInst::Print(Operand::Temp(list)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("a mixed literal");
        let list = list_id.expect("the literal");
        assert_eq!(typed.functions[0].temps.get(&list), Some(&Kind::List));
        assert_eq!(
            typed.functions[0].elems.get(&list),
            Some(&Shape::list(Shape::Mixed))
        );
    }

    /// A dynamic value compared with `null` is settled at run time: the tag
    /// decides equality, and ordering has no answer (N1-2).
    #[test]
    fn comparing_a_dynamic_value_with_null_is_in_the_slice() {
        let mut flag_id = None;
        let function = function(|builder| {
            let list = builder.temp();
            builder.emit(MirInst::List {
                dest: list,
                items: vec![
                    Operand::Const(Const::Int(1)),
                    Operand::Const(Const::Str("two".to_string())),
                ],
            });
            let first = builder.temp();
            builder.emit(MirInst::Index {
                dest: first,
                base: Operand::Temp(list),
                indices: vec![Operand::Const(Const::Int(0))],
                line: 2,
            });
            let flag = builder.temp();
            flag_id = Some(flag);
            builder.emit(MirInst::Compare {
                dest: flag,
                op: "==".to_string(),
                lhs: Operand::Temp(first),
                rhs: Operand::Const(Const::Null),
                line: 2,
                target: 0,
            });
            builder.emit(MirInst::Print(Operand::Temp(flag)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("dynamic with null is in the slice");
        assert_eq!(
            typed.functions[0].temps.get(&flag_id.unwrap()),
            Some(&Kind::Bool)
        );
    }

    /// A read of an element whose kind varies is typed `Dynamic`: the code
    /// generator keeps the element's `{ tag, word }` address, so the tag it
    /// was stored with reaches the display instead of being guessed here.
    #[test]
    fn a_read_of_a_dynamic_element_is_typed_dynamic() {
        let mut first_id = None;
        let function = function(|builder| {
            let list = builder.temp();
            builder.emit(MirInst::List {
                dest: list,
                items: vec![
                    Operand::Const(Const::Int(1)),
                    Operand::Const(Const::Str("two".to_string())),
                ],
            });
            let first = builder.temp();
            first_id = Some(first);
            builder.emit(MirInst::Index {
                dest: first,
                base: Operand::Temp(list),
                indices: vec![Operand::Const(Const::Int(0))],
                line: 2,
            });
            builder.emit(MirInst::Print(Operand::Temp(first)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("a dynamic read");
        let first = first_id.expect("the read");
        assert_eq!(typed.functions[0].temps.get(&first), Some(&Kind::Dynamic));
    }

    /// A member computed at run time is deduplicated by the runtime's set
    /// write, so the literal compiles with the element shape its members say.
    #[test]
    fn a_set_built_from_a_run_time_member_is_in_the_slice() {
        let mut set_id = None;
        let function = function(|builder| {
            let member = builder.temp();
            builder.emit(MirInst::Move {
                dest: member,
                value: Operand::Const(Const::Int(2)),
            });
            let set = builder.temp();
            set_id = Some(set);
            builder.emit(MirInst::Set {
                dest: set,
                items: vec![Operand::Const(Const::Int(1)), Operand::Temp(member)],
            });
            builder.emit(MirInst::Print(Operand::Temp(set)));
            builder.terminate(Terminator::Exit);
        });
        let typed = analyze(&program_of(vec![function])).expect("a run-time set member");
        let set = set_id.expect("the set");
        assert_eq!(typed.functions[0].temps.get(&set), Some(&Kind::Set));
        assert_eq!(
            typed.functions[0].elems.get(&set),
            Some(&Shape::Seq(Kind::Set, Box::new(Shape::Scalar(Kind::Int))))
        );
    }

    #[test]
    fn a_collection_shape_crosses_a_call_in_both_directions() {
        // fn first(xs) { return xs[0] }  called as first([1, 2]) from main.
        let param = VarId(9);
        let mut callee = Builder::new();
        let first = callee.temp();
        callee.emit(MirInst::Index {
            dest: first,
            base: Operand::Var(param),
            indices: vec![Operand::Const(Const::Int(0))],
            line: 1,
        });
        callee.terminate(Terminator::Return(Some(Operand::Temp(first))));
        let callee = callee.finish("first".to_string(), vec![param], Vec::new());

        let mut main = Builder::new();
        let list = main.temp();
        main.emit(MirInst::List {
            dest: list,
            items: vec![Operand::Const(Const::Int(1)), Operand::Const(Const::Int(2))],
        });
        let dest = main.temp();
        main.emit(MirInst::Call {
            dest,
            name: "first".to_string(),
            args: vec![Operand::Temp(list)],
            line: 0,
        });
        main.emit(MirInst::Print(Operand::Temp(dest)));
        main.terminate(Terminator::Exit);
        let main = main.finish("<main>".to_string(), Vec::new(), Vec::new());

        let typed = analyze(&program_of(vec![main, callee])).expect("shapes cross calls");
        // The caller's list describes the parameter, and the read through it
        // types both the scalar result and the call's destination.
        assert_eq!(
            typed.functions[1].param_elems,
            vec![Some(Shape::list(Shape::Scalar(Kind::Int)))]
        );
        assert_eq!(typed.functions[1].result, Some(Kind::Int));
        assert_eq!(typed.functions[1].result_elems, None);
        assert_eq!(typed.functions[0].temps.get(&dest), Some(&Kind::Int));
    }
}
