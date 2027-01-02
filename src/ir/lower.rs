//! Lowering: syntax tree -> HIR, and HIR -> MIR.
//!
//! `hir` never fails. It resolves names as it walks, so a name no declaration
//! covers stays dynamic (`HirExpr::Name`) and a construct the IR does not model
//! becomes `HirStmt::Opaque` instead of disappearing.
//!
//! `mir` turns the nested tree into basic blocks and refuses -- with `E176`,
//! naming the construct and the line -- anything it cannot represent yet.
//! Refusing is deliberate: an IR that silently approximated a construct would
//! be a different language.

use super::builder::Builder;
use super::hir::*;
use super::mir::*;
use crate::frontend::ast::{
    CondAtom, CondChain, DestructureItem, Expr, ForSource, LogicalOp, Pattern, Stmt, WaitUnit,
};
use crate::scope::resolver::Resolver;
use crate::scope::symbol::{SymbolKind, VarId};
use crate::types::Type;

/// Lower the parsed program to HIR.
pub(crate) fn hir(stmts: &[Stmt]) -> HirProgram {
    hir_with_units(stmts, &[])
}

/// Lower a program together with the script libraries it imports.
///
/// Each library's statements are lowered first, in `units` order, and the
/// statements they produce are the program body's opening statements: a
/// library's top-level code runs before the program's first statement. Its
/// functions and classes are registered like the program's own, which is what
/// makes a library call a plain call after the native backend has compiled
/// them in. The library names are also what an `Import` statement is accepted
/// against -- an import of anything else is still refused.
pub(crate) fn hir_with_units(main: &[Stmt], units: &[(&str, &[Stmt])]) -> HirProgram {
    let mut lower = Lower::new();
    for (name, _) in units {
        lower.script_libraries.insert((*name).to_string());
    }
    // Step 8G-2: a receiver's class can arrive from a call or a parameter. The
    // scan runs first so `p.twice()` is nameable while `p`'s body is lowered.
    lower.class_flow = class_flow(units, main);
    let mut body = Vec::new();
    for (_, stmts) in units {
        body.extend(lower.stmts(stmts));
    }
    body.extend(lower.stmts(main));
    let main = HirFn {
        name: "<main>".to_string(),
        params: Vec::new(),
        body,
        line: 0,
        return_type: None,
        captures: Vec::new(),
        constructor: false,
    };
    let (symbols, unresolved) = lower.resolver.into_parts();
    HirProgram {
        main,
        functions: lower.functions,
        var_fn: lower.var_fn,
        symbols,
        unresolved,
        script_libraries: lower.script_libraries.into_iter().collect(),
    }
}

/// The class each function answers and the class each call site passes, worked
/// out from the syntax tree before any body is lowered (step 8G-2). A receiver
/// whose class arrives through a call (`q = make()`) or a parameter
/// (`fn twice_of(p)`) is then nameable, so `q.method(...)` compiles the way it
/// does for a receiver a constructor here built.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct ClassFlow {
    /// A named function whose every `return` answers one class.
    result: std::collections::BTreeMap<String, String>,
    /// A named function's parameter, by position, when every call site passes
    /// an object of one class.
    params: std::collections::BTreeMap<(String, usize), String>,
}

/// The names of the classes the program declares, in every unit and the
/// top-level statements.
fn class_names(units: &[(&str, &[Stmt])], main: &[Stmt]) -> std::collections::HashSet<String> {
    fn collect(stmts: &[Stmt], out: &mut std::collections::HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::ClassDef { name, body, .. } => {
                    out.insert(name.clone());
                    collect(body, out);
                }
                Stmt::FuncDef { body, .. }
                | Stmt::While { body, .. }
                | Stmt::ForLoop { body, .. }
                | Stmt::EngLoop { body }
                | Stmt::EngLoopAssign { body, .. } => collect(body, out),
                Stmt::If { branches } => {
                    for branch in branches {
                        collect(&branch.body, out);
                    }
                }
                Stmt::EngFor {
                    init, step, body, ..
                } => {
                    collect(std::slice::from_ref(init), out);
                    collect(std::slice::from_ref(step), out);
                    collect(body, out);
                }
                Stmt::TryCatch {
                    try_body,
                    catch_body,
                    finally_body,
                    ..
                } => {
                    collect(try_body, out);
                    if let Some(body) = catch_body {
                        collect(body, out);
                    }
                    if let Some(body) = finally_body {
                        collect(body, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    for (_, stmts) in units {
        collect(stmts, &mut out);
    }
    collect(main, &mut out);
    out
}

/// One walk of the syntax tree that records what each function returns and what
/// each call site passes. `known` is the previous round's answer, so a class
/// that travels through two calls settles after a round or two.
struct ClassScan<'a> {
    classes: &'a std::collections::HashSet<String>,
    known: &'a ClassFlow,
    locals: std::collections::HashMap<String, String>,
    returns: std::collections::HashMap<String, Vec<Option<String>>>,
    calls: Vec<(String, Vec<Option<String>>)>,
    /// Names used as values, so a call through a value could reach them: their
    /// entries are not trusted.
    escaped: std::collections::HashSet<String>,
    function: String,
}

impl<'a> ClassScan<'a> {
    fn class_of(&self, value: &Expr) -> Option<String> {
        match value {
            Expr::NewObj(name, _, _) if self.classes.contains(name.as_str()) => {
                Some(name.clone())
            }
            Expr::NewObj(name, _, _) => self.known.result.get(name.as_str()).cloned(),
            Expr::Ident(name) => self.locals.get(name.as_str()).cloned(),
            _ => None,
        }
    }

    fn cond(&mut self, chain: &CondChain) {
        self.atom(&chain.first);
        for (_, atom) in &chain.rest {
            self.atom(atom);
        }
    }

    fn atom(&mut self, atom: &CondAtom) {
        self.expr(&atom.lhs);
        if let Some(rhs) = &atom.rhs {
            self.expr(rhs);
        }
    }

    fn expr(&mut self, value: &Expr) {
        match value {
            Expr::Binary(left, _, right, _) => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Compare(left, _, right, _) | Expr::Contains(left, right, _) => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Logical(left, _, right, _) => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Ternary(cond, then_value, else_value, _) => {
                self.expr(cond);
                self.expr(then_value);
                self.expr(else_value);
            }
            Expr::Not(inner, _) | Expr::Neg(inner, _) => self.expr(inner),
            Expr::ListLit(items) | Expr::TupleLit(items) | Expr::SetLit(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            Expr::DictLit(pairs) => {
                for (key, item) in pairs {
                    self.expr(key);
                    self.expr(item);
                }
            }
            Expr::Index(base, indices) => {
                self.expr(base);
                for index in indices {
                    self.expr(index);
                }
            }
            Expr::NewObj(name, args, _) => {
                if !self.classes.contains(name.as_str()) {
                    let classes: Vec<Option<String>> =
                        args.iter().map(|arg| self.class_of(arg)).collect();
                    self.calls.push((name.clone(), classes));
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Lambda { params, body, .. } => self.function_body("<lambda>", params, body),
            Expr::Loop { body, .. } => self.stmts(body),
            Expr::ForLoop { body, .. } => self.stmts(body),
            Expr::LibCall(_, _, args, _) => {
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::MethodCall(receiver, _, args, _) => {
                self.expr(receiver);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::FieldAccess(object, _, _) => self.expr(object),
            Expr::HttpGet(_, url, _) => self.expr(url),
            Expr::Match { subject, arms, .. } => {
                self.expr(subject);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    self.expr(&arm.value);
                }
            }
            Expr::Ident(name) => {
                if !self.locals.contains_key(name.as_str()) {
                    self.escaped.insert(name.to_string());
                }
            }
            Expr::NumLit(_)
            | Expr::Int(_)
            | Expr::Float(_)
            | Expr::StrLit(_, _)
            | Expr::BoolLit(_)
            | Expr::NullLit
            | Expr::LibFnRef(_, _, _) => {}
        }
    }

    fn function_body(&mut self, name: &str, params: &[String], body: &[Stmt]) {
        let saved_locals = std::mem::take(&mut self.locals);
        let saved_function = std::mem::replace(&mut self.function, name.to_string());
        for (position, param) in params.iter().enumerate() {
            let class = self
                .known
                .params
                .get(&(name.to_string(), position))
                .cloned();
            if let Some(class) = class {
                self.locals.insert(param.clone(), class);
            }
        }
        self.stmts(body);
        self.locals = saved_locals;
        self.function = saved_function;
    }

    fn set_local(&mut self, name: &str, class: Option<String>) {
        match class {
            Some(class) => {
                self.locals.insert(name.to_string(), class);
            }
            None => {
                self.locals.remove(name);
            }
        }
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl { name, value, .. } | Stmt::EngDecl { name, value, .. } => {
                    let class = self.class_of(value);
                    self.expr(value);
                    self.set_local(name.as_str(), class);
                }
                Stmt::EngAssign { name, value, .. } => {
                    let class = self.class_of(value);
                    self.expr(value);
                    self.set_local(name.as_str(), class);
                }
                Stmt::FuncCallAssign {
                    name,
                    fn_name,
                    args,
                    ..
                } => {
                    for arg in args {
                        self.expr(arg);
                    }
                    let class = self.known.result.get(fn_name.as_str()).cloned();
                    self.set_local(name, class);
                }
                Stmt::FuncDef { name, params, body, .. } => {
                    self.function_body(name, params, body)
                }
                Stmt::EngReturn { value, .. } => {
                    let class = value.as_ref().and_then(|value| self.class_of(value));
                    if let Some(value) = value {
                        self.expr(value);
                    }
                    if !self.function.is_empty() {
                        self.returns
                            .entry(self.function.clone())
                            .or_default()
                            .push(class);
                    }
                }
                Stmt::If { branches } => {
                    for branch in branches {
                        if let Some(cond) = &branch.cond {
                            self.cond(cond);
                        }
                        self.stmts(&branch.body);
                    }
                }
                Stmt::While { cond, body, .. } => {
                    self.cond(cond);
                    self.stmts(body);
                }
                Stmt::ForLoop {
                    var_name,
                    source,
                    body,
                    ..
                } => {
                    self.set_local(var_name, None);
                    match source {
                        ForSource::Range {
                            start, end, step, ..
                        } => {
                            if let Some(start) = start {
                                self.expr(start);
                            }
                            self.expr(end);
                            self.expr(step);
                        }
                        ForSource::RangeSigned { start, end, step } => {
                            self.expr(start);
                            self.expr(end);
                            self.expr(step);
                        }
                        ForSource::Auto(iter) => self.expr(iter),
                    }
                    self.stmts(body);
                }
                Stmt::EngLoop { body } => self.stmts(body),
                Stmt::EngLoopAssign { name, body, .. } => {
                    self.set_local(name, None);
                    self.stmts(body);
                }
                Stmt::EngFor {
                    init, cond, step, body, ..
                } => {
                    self.stmts(std::slice::from_ref(init));
                    self.cond(cond);
                    self.stmts(std::slice::from_ref(step));
                    self.stmts(body);
                }
                Stmt::Switch { subject, arms, .. } => {
                    self.expr(subject);
                    for arm in arms {
                        if let Some(case) = &arm.case {
                            self.expr(case);
                        }
                        self.stmts(&arm.body);
                    }
                }
                Stmt::Match { subject, arms, .. } => {
                    self.expr(subject);
                    for arm in arms {
                        if let Some(guard) = &arm.guard {
                            self.expr(guard);
                        }
                        self.stmts(&arm.body);
                    }
                }
                Stmt::TryCatch {
                    try_body,
                    catch_body,
                    finally_body,
                    ..
                } => {
                    self.stmts(try_body);
                    if let Some(body) = catch_body {
                        self.stmts(body);
                    }
                    if let Some(body) = finally_body {
                        self.stmts(body);
                    }
                }
                Stmt::Destructure { pattern, value, .. } => {
                    self.expr(value);
                    let mut names = Vec::new();
                    pattern.collect_names(&mut names);
                    for name in names {
                        self.set_local(name, None);
                    }
                }
                Stmt::MathAssign { target, amount, .. } => {
                    if let Expr::Ident(name) = target {
                        self.set_local(name.as_str(), None);
                    }
                    self.expr(amount);
                }
                Stmt::EngMathAssign { name, amount, .. } => {
                    self.set_local(name.as_str(), None);
                    self.expr(amount);
                }
                Stmt::IndexAssign { target, value, .. } => {
                    self.expr(target);
                    self.expr(value);
                }
                Stmt::Print { value, .. }
                | Stmt::EngPrint { value, .. }
                | Stmt::InputNoAssign { value, .. }
                | Stmt::ExprStmt { value, .. }
                | Stmt::Wait { amount: value, .. }
                | Stmt::Raise { value, .. } => self.expr(value),
                Stmt::InputAssign { name, value, .. } => {
                    self.set_local(name, None);
                    self.expr(value);
                }
                Stmt::EngInput { prompt, .. } => self.expr(prompt),
                Stmt::EngInputAssign { name, prompt, .. } => {
                    self.set_local(name, None);
                    self.expr(prompt);
                }
                Stmt::RandomDecl { name, min, max, .. } => {
                    self.set_local(name, None);
                    self.expr(min);
                    self.expr(max);
                }
                Stmt::LibCall { args, .. } => {
                    for arg in args {
                        self.expr(arg);
                    }
                }
                Stmt::LibCallAssign { name, args, .. } => {
                    self.set_local(name, None);
                    for arg in args {
                        self.expr(arg);
                    }
                }
                Stmt::HttpSend {
                    name, url, data, ..
                } => {
                    self.set_local(name, None);
                    self.expr(url);
                    self.expr(data);
                }
                Stmt::FuncAlias {
                    original, aliases, ..
                } => {
                    let class = self.locals.get(original).cloned();
                    if let Some(class) = class {
                        for alias in aliases {
                            self.set_local(alias, Some(class.clone()));
                        }
                    }
                }
                Stmt::SelfFieldSet { value, .. } | Stmt::EngBreak { value: Some(value), .. } => {
                    self.expr(value)
                }
                Stmt::EngExprCall { name, args, .. } => {
                    let classes: Vec<Option<String>> =
                        args.iter().map(|arg| self.class_of(arg)).collect();
                    self.calls.push((name.clone(), classes));
                    for arg in args {
                        self.expr(arg);
                    }
                }
                // A class's methods are lowered only when called, and their
                // `return` answers the object the constructor built.
                Stmt::ClassDef { .. }
                | Stmt::EnumDef { .. }
                | Stmt::FuncCall { .. }
                | Stmt::UseLibrary { .. }
                | Stmt::Continue { .. }
                | Stmt::EngBreak { value: None, .. } => {}
            }
        }
    }

    fn derive(&self) -> ClassFlow {
        let mut result = std::collections::BTreeMap::new();
        for (name, values) in &self.returns {
            if self.escaped.contains(name) {
                continue;
            }
            let mut found: Option<&String> = None;
            let mut agree = !values.is_empty();
            for value in values {
                match value {
                    Some(class) if found.is_none() => found = Some(class),
                    Some(class) if found == Some(class) => {}
                    _ => agree = false,
                }
            }
            if agree {
                if let Some(class) = found {
                    result.insert(name.clone(), class.clone());
                }
            }
        }
        let mut by_param: std::collections::HashMap<(String, usize), Vec<Option<String>>> =
            std::collections::HashMap::new();
        for (callee, args) in &self.calls {
            for (position, class) in args.iter().enumerate() {
                by_param
                    .entry((callee.clone(), position))
                    .or_default()
                    .push(class.clone());
            }
        }
        let mut params = std::collections::BTreeMap::new();
        for ((callee, position), values) in by_param {
            if self.escaped.contains(&callee) {
                continue;
            }
            let mut found: Option<&String> = None;
            let mut agree = !values.is_empty();
            for value in &values {
                match value {
                    Some(class) if found.is_none() => found = Some(class),
                    Some(class) if found == Some(class) => {}
                    _ => agree = false,
                }
            }
            if agree {
                if let Some(class) = found {
                    params.insert((callee, position), class.clone());
                }
            }
        }
        ClassFlow { result, params }
    }
}

/// Whether any statement in `stmts` contains a `return` with a value on at
/// least one path.
fn stmt_returns_value(stmts: &[Stmt]) -> bool {
    for stmt in stmts {
        if stmt_returns_value_one(stmt) {
            return true;
        }
    }
    false
}

fn stmt_returns_value_one(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::EngReturn { value: Some(_), .. } => true,
        Stmt::If { branches } => branches.iter().any(|b| stmt_returns_value(&b.body)),
        Stmt::While { body, .. }
        | Stmt::EngLoop { body }
        | Stmt::EngLoopAssign { body, .. } => stmt_returns_value(body),
        Stmt::ForLoop { body, .. } => stmt_returns_value(body),
        Stmt::EngFor { body, .. } => stmt_returns_value(body),
        Stmt::Switch { arms, .. } => arms.iter().any(|a| stmt_returns_value(&a.body)),
        Stmt::Match { arms, .. } => arms.iter().any(|a| stmt_returns_value(&a.body)),
        Stmt::TryCatch {
            try_body,
            catch_body,
            finally_body,
            ..
        } => {
            stmt_returns_value(try_body)
                || catch_body.as_ref().map_or(false, |b| stmt_returns_value(b))
                || finally_body.as_ref().map_or(false, |b| stmt_returns_value(b))
        }
        Stmt::FuncDef { body, .. } => stmt_returns_value(body),
        _ => false,
    }
}

/// Work out the classes a call answers and a parameter receives, with a few
/// rounds so a class that travels through two calls settles.
fn class_flow(units: &[(&str, &[Stmt])], main: &[Stmt]) -> ClassFlow {
    let classes = class_names(units, main);
    let mut flow = ClassFlow::default();
    for _ in 0..4 {
        let mut scan = ClassScan {
            classes: &classes,
            known: &flow,
            locals: std::collections::HashMap::new(),
            returns: std::collections::HashMap::new(),
            calls: Vec::new(),
            escaped: std::collections::HashSet::new(),
            function: String::new(),
        };
        for (_, stmts) in units {
            scan.stmts(stmts);
        }
        scan.stmts(main);
        let next = scan.derive();
        if next == flow {
            return flow;
        }
        flow = next;
    }
    flow
}

struct Lower {
    resolver: Resolver,
    functions: Vec<HirFn>,
    /// The receiver an object's field write, constructor `return` and
    /// `{အတု <field>}` read use: the object a constructor is filling or a
    /// method's `self` parameter.
    /// `အတု` is a keyword, so this hidden binding cannot collide with a name a
    /// program writes.
    class_self: Option<VarId>,
    /// The object a class's constructor is filling, while its body is lowered.
    /// Only a constructor's `return` answers this object; a method's `return`
    /// answers the value it is given.
    constructor_self: Option<VarId>,
    /// The script libraries compiled into this program (see
    /// `hir_with_units`). An `Import` naming one of them is accepted.
    script_libraries: std::collections::HashSet<String>,
    /// Qualified methods callable through a class name, without an instance.
    class_methods: std::collections::HashMap<(String, String), Stmt>,
    compiled_methods: std::collections::HashSet<(String, String)>,
    classes: std::collections::HashMap<String, Stmt>,
    compiled_classes: std::collections::HashSet<String>,
    /// Declared enum names and their variants (`enum -> variant -> arity`).
    enums: std::collections::HashMap<String, Vec<(String, usize)>>,
    /// `<fn> အဖြစ် <alias>`: every alias a program registers, so a call to an
    /// alias reaches the function it names. Registered before bodies are
    /// lowered, so an alias written later still applies to an earlier call.
    aliases: std::collections::HashMap<String, String>,
    /// The aliases this program may use: those whose original names a
    /// function or a class it defines. An alias of anything else stays a
    /// refusal, as it was.
    accepted_aliases: std::collections::HashSet<String>,
    /// Every function name the program writes, whether or not its definition
    /// has been lowered yet. The builtin `map`/`filter`/`reduce` bodies are
    /// only added for a name the program does not define itself.
    user_fns: std::collections::HashSet<String>,
    /// The builtin higher-order bodies already added to `functions`.
    builtin_fns: std::collections::HashSet<String>,
    /// The bindings a `pin` declaration made: a write to one is the
    /// interpreter's `E104`, raised where the write is.
    pinned: std::collections::HashSet<VarId>,
    /// The class each variable was built from (`p = Point(3)`), so a later
    /// `p.method(...)` can name the method and check its argument count at
    /// build time. A binding with no entry holds something else.
    var_class: std::collections::HashMap<VarId, String>,
    /// The routine each binding holds (`f = greet;`), so a call through the
    /// value (`f(1)`) can fill the defaults that routine declares. A binding
    /// with no entry may hold any routine, and its call passes every argument.
    var_fn: std::collections::HashMap<VarId, usize>,
    /// The classes a call answers and a parameter receives (see
    /// [`class_flow`]), so a receiver from either is nameable.
    class_flow: ClassFlow,
    /// Counter for hidden bindings that nested destructuring uses.
    hidden_counter: usize,
}

/// The hidden binding a class constructor keeps its object in.
const SELF_NAME: &str = "အတု";

impl Lower {
    fn new() -> Lower {
        Lower {
            resolver: Resolver::new(),
            functions: Vec::new(),
            class_self: None,
            constructor_self: None,
            script_libraries: std::collections::HashSet::new(),
            class_methods: std::collections::HashMap::new(),
            compiled_methods: std::collections::HashSet::new(),
            classes: std::collections::HashMap::new(),
            compiled_classes: std::collections::HashSet::new(),
            enums: std::collections::HashMap::new(),
            aliases: std::collections::HashMap::new(),
            accepted_aliases: std::collections::HashSet::new(),
            user_fns: std::collections::HashSet::new(),
            builtin_fns: std::collections::HashSet::new(),
            pinned: std::collections::HashSet::new(),
            var_class: std::collections::HashMap::new(),
            var_fn: std::collections::HashMap::new(),
            class_flow: ClassFlow::default(),
            hidden_counter: 0,
        }
    }

    /// The function an alias finally names, following a chain of aliases.
    fn resolve_alias(&self, name: &str) -> String {
        let mut current = name.to_string();
        for _ in 0..8 {
            match self.aliases.get(&current) {
                Some(next) if next != &current => current = next.clone(),
                _ => break,
            }
        }
        current
    }

    fn stmts(&mut self, list: &[Stmt]) -> Vec<HirStmt> {
        // Register names before lowering bodies, including calls to a method
        // defined later in the class or later in this statement list.
        for stmt in list {
            if let Stmt::EnumDef { name, variants, .. } = stmt {
                self.enums.insert(
                    name.clone(),
                    variants
                        .iter()
                        .map(|variant| (variant.name.clone(), variant.payload.len()))
                        .collect(),
                );
            }
            if let Stmt::ClassDef { name, body, .. } = stmt {
                self.classes.insert(name.clone(), stmt.clone());
                for method in body {
                    if let Stmt::FuncDef {
                        name: method_name, ..
                    } = method
                    {
                        self.class_methods
                            .insert((name.clone(), method_name.clone()), method.clone());
                    }
                }
            }
        }
        // A function alias is accepted only when its original names a
        // function or a class this program defines (or one a script library
        // already lowered). An alias of a library name stays a refusal.
        let mut defined: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for stmt in list {
            match stmt {
                Stmt::FuncDef { name, .. } | Stmt::ClassDef { name, .. } => {
                    defined.insert(name.as_str());
                    if matches!(stmt, Stmt::FuncDef { .. }) {
                        self.user_fns.insert(name.clone());
                    }
                }
                _ => {}
            }
        }
        let known: Vec<String> = self.functions.iter().map(|f| f.name.clone()).collect();
        let mut out = Vec::with_capacity(list.len());
        for stmt in list {
            if let Stmt::FuncAlias {
                original, aliases, ..
            } = stmt
            {
                if defined.contains(original.as_str())
                    || known.iter().any(|name| name == original)
                {
                    for alias in aliases {
                        self.aliases.insert(alias.clone(), original.clone());
                        self.accepted_aliases.insert(alias.clone());
                    }
                }
            }
            self.stmt(stmt, &mut out);
        }
        out
    }

    /// Lower one statement into zero or more HIR nodes. Only a function
    /// definition produces none: the body goes to `functions`, because a
    /// definition has no run-time effect where it is written.
    fn stmt(&mut self, stmt: &Stmt, out: &mut Vec<HirStmt>) {
        match stmt {
            Stmt::VarDecl {
                name,
                annotation,
                value,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, annotation.clone());
                self.note_class(var, value);
                let value = self.expr(value);
                self.note_fn(var, &value);
                out.push(HirStmt::Store {
                    var,
                    ty: annotation.clone(),
                    op: None,
                    value,
                    line: *line,
                });
            }
            Stmt::EngDecl {
                name,
                ty,
                value,
                line,
                is_const,
            } => {
                // A `pin` name that already exists is the interpreter's
                // `E105`, raised where the declaration is written.
                if *is_const && self.resolver.resolve(name).is_some() {
                    out.push(HirStmt::PinRedeclare {
                        message: crate::value::eng_pin_redeclare_err(name, *line),
                        line: *line,
                    });
                    return;
                }
                let var = self.declare(name, SymbolKind::Var, *line, Some(ty.clone()));
                self.note_class(var, value);
                let lowered = self.expr(value);
                self.note_fn(var, &lowered);
                // A `pin` binding stays immutable: a later write raises the
                // interpreter's `E104` where it is written.
                if *is_const {
                    self.pinned.insert(var);
                }
                out.push(HirStmt::Store {
                    var,
                    ty: Some(ty.clone()),
                    op: None,
                    value: lowered,
                    line: *line,
                });
                // The four original runtime-checked types keep their E103
                // rule. Other annotations are recorded for the type checker
                // (TS-2) and do not change a run in TS-1.
                if matches!(ty, Type::Int | Type::Float | Type::Str | Type::Bool) {
                    out.push(HirStmt::DeclCheck {
                        var,
                        name: name.to_string(),
                        type_name: ty.name_en(),
                        line: *line,
                    });
                }
            }
            Stmt::Print { value, line } | Stmt::EngPrint { value, line } => {
                out.push(HirStmt::Print {
                    value: self.expr(value),
                    line: *line,
                });
            }
            Stmt::InputNoAssign { value, line }
            | Stmt::EngInput {
                prompt: value,
                line,
            } => {
                out.push(HirStmt::Eval {
                    value: call("input", vec![self.expr(value)]),
                    line: *line,
                });
            }
            Stmt::InputAssign { name, value, line } => {
                let var = self.declare(name, SymbolKind::Var, *line, None);
                out.push(HirStmt::Store {
                    var,
                    ty: None,
                    op: None,
                    value: call("input", vec![self.expr(value)]),
                    line: *line,
                });
            }
            Stmt::EngInputAssign {
                name,
                ty,
                prompt,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, Some(ty.clone()));
                out.push(HirStmt::Store {
                    var,
                    ty: Some(ty.clone()),
                    op: None,
                    value: call("input", vec![self.expr(prompt)]),
                    line: *line,
                });
            }
            Stmt::RandomDecl {
                name,
                min,
                max,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, None);
                out.push(HirStmt::Store {
                    var,
                    ty: None,
                    op: None,
                    value: call("random", vec![self.expr(min), self.expr(max)]),
                    line: *line,
                });
            }
            Stmt::ExprStmt { value, line } => out.push(HirStmt::Eval {
                value: self.expr(value),
                line: *line,
            }),
            Stmt::MathAssign {
                target,
                op,
                amount,
                line,
            } => match target {
                Expr::Ident(name) => {
                    let var = self.resolver.declare_or_resolve(name, *line);
                    // The value is a number now, not the object it held.
                    self.var_class.remove(&var);
                    out.push(HirStmt::Store {
                        var,
                        ty: None,
                        op: Some(*op),
                        value: self.expr(amount),
                        line: *line,
                    });
                }
                Expr::Index(base, indices) if !indices.is_empty() => {
                    // `grid[row, column] += n` writes the cell `grid[row][column]`
                    // through the same nested target a chained index uses.
                    let (last, parents) = indices.split_last().expect("the guard checked it");
                    let mut target = self.expr(base);
                    for index in parents {
                        target = HirExpr::Index(Box::new(target), vec![self.expr(index)]);
                    }
                    out.push(HirStmt::SetIndexOp {
                        target,
                        indices: vec![self.expr(last)],
                        op: *op,
                        amount: self.expr(amount),
                        line: *line,
                    });
                }
                _ => out.push(opaque("a compound assignment into an element", *line)),
            },
            Stmt::IndexAssign {
                target,
                value,
                line,
            } => match target {
                Expr::Index(base, indices) if !indices.is_empty() => {
                    // `grid[row, column] = v` writes the cell `grid[row][column]`.
                    let (last, parents) = indices.split_last().expect("the guard checked it");
                    let mut target = self.expr(base);
                    for index in parents {
                        target = HirExpr::Index(Box::new(target), vec![self.expr(index)]);
                    }
                    out.push(HirStmt::SetIndex {
                        target,
                        indices: vec![self.expr(last)],
                        value: self.expr(value),
                        line: *line,
                    });
                }
                _ => out.push(opaque("an assignment that is not into an element", *line)),
            },
            Stmt::If { branches } => {
                let mut lowered = Vec::with_capacity(branches.len());
                for branch in branches {
                    let cond = branch.cond.as_ref().map(|chain| self.cond(chain));
                    // The condition's own line: a `null` condition is the
                    // value model's `E043` at run time, and its sentence names
                    // the line (step 8H).
                    let line = branch
                        .cond
                        .as_ref()
                        .map(|chain| chain.first.line)
                        .unwrap_or(0);
                    lowered.push(HirBranch {
                        cond,
                        negate: branch.negate,
                        body: self.stmts(&branch.body),
                        line,
                    });
                }
                out.push(HirStmt::If { branches: lowered });
            }
            Stmt::While {
                cond,
                negate,
                body,
                line,
            } => out.push(HirStmt::While {
                cond: self.cond(cond),
                negate: *negate,
                body: self.stmts(body),
                step: None,
                line: *line,
            }),
            Stmt::EngLoop { body } => out.push(HirStmt::Loop {
                body: self.stmts(body),
                line: 0,
            }),
            Stmt::ForLoop {
                var_name,
                source,
                body,
                line,
            } => {
                let var = self.declare(var_name, SymbolKind::LoopVar, *line, None);
                match source {
                    ForSource::Range {
                        start,
                        end,
                        step,
                        op,
                    } => {
                        let start = match start {
                            Some(value) => self.expr(value),
                            None => HirExpr::Int(0),
                        };
                        let end = self.expr(end);
                        let step = self.expr(step);
                        out.push(HirStmt::ForRange {
                            var,
                            start,
                            end,
                            step,
                            op: *op,
                            body: self.stmts(body),
                            line: *line,
                            value_var: None,
                        });
                    }
                    ForSource::RangeSigned { start, end, step } => {
                        // The step's sign picks the direction, so the IR needs
                        // to know it before it can choose the comparison; a
                        // computed step keeps that at run time and is refused.
                        let start = self.expr(start);
                        let end = self.expr(end);
                        let step = self.expr(step);
                        let op = match &step {
                            HirExpr::Int(value) if *value < 0 => '-',
                            HirExpr::Int(_) => '+',
                            _ => {
                                out.push(opaque(
                                    "a signed range whose step is not a literal",
                                    *line,
                                ));
                                let _ = var;
                                return;
                            }
                        };
                        out.push(HirStmt::ForRange {
                            var,
                            start,
                            end,
                            step,
                            op,
                            body: self.stmts(body),
                            line: *line,
                            value_var: None,
                        });

                    }
                    ForSource::Auto(iter) => out.push(HirStmt::ForEach {
                        var,
                        iter: self.expr(iter),
                        body: self.stmts(body),
                        line: *line,
                        value_var: None,
                    }),
                }
            }
            Stmt::FuncDef {
                name,
                params,
                param_types,
                return_type,
                defaults,
                body,
                line,
                ..
            } => {
                self.function(
                    name,
                    params,
                    param_types,
                    defaults,
                    body,
                    return_type.clone(),
                    *line,
                );
            }
            Stmt::FuncCall { name, args, line } | Stmt::EngExprCall { name, args, line } => {
                out.push(HirStmt::Eval {
                    value: self.call_expr(name, args),
                    line: *line,
                });
            }
            Stmt::FuncCallAssign {
                name,
                fn_name,
                args,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, None);
                // The result may be an object the build can name (step 8G-2).
                match self.class_flow.result.get(fn_name.as_str()).cloned() {
                    Some(class) => {
                        self.var_class.insert(var, class);
                    }
                    None => {
                        self.var_class.remove(&var);
                    }
                }
                out.push(HirStmt::Store {
                    var,
                    ty: None,
                    op: None,
                    value: self.call_expr(fn_name, args),
                    line: *line,
                });
            }
            Stmt::LibCall {
                lib,
                fn_name,
                args,
                line,
            } => out.push(HirStmt::Eval {
                value: self.member_call(lib, fn_name, args, *line),
                line: *line,
            }),
            Stmt::LibCallAssign {
                name,
                lib,
                fn_name,
                args,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, None);
                let value = self.member_call(lib, fn_name, args, *line);
                out.push(HirStmt::Store {
                    var,
                    ty: None,
                    op: None,
                    value,
                    line: *line,
                });
            }
            // The aliases themselves were registered by `stmts`, so the
            // statement has no run-time effect -- unless the alias names
            // something this program does not define, which stays refused.
            Stmt::FuncAlias {
                original,
                aliases,
                line,
            } => {
                if !aliases
                    .iter()
                    .all(|alias| self.accepted_aliases.contains(alias))
                {
                    // A library named here: its alias is an import alias, so a
                    // call through it resolves exactly as the `use` line's
                    // would. The import it lowers to carries no run-time
                    // effect, like any other import of a compiled library.
                    if crate::stdlib::native_library(original).is_some()
                        || self.script_libraries.contains(original)
                    {
                        for alias in aliases {
                            out.push(HirStmt::Import {
                                libs: vec![(original.clone(), Some(alias.clone()))],
                                line: *line,
                            });
                        }
                    } else if let Some(source) = self.resolver.resolve(original) {
                        // `<var> အဖြစ် <var>။`: copy the value of an existing
                        // variable into a new name, the same as a declaration.
                        for alias in aliases {
                            let var = self.declare(alias, SymbolKind::Var, *line, None);
                            out.push(HirStmt::Store {
                                var,
                                ty: None,
                                op: None,
                                value: HirExpr::Var(source),
                                line: *line,
                            });
                        }
                    } else {
                        out.push(opaque(
                            &format!("the aliases {} of \"{}\"", aliases.join(", "), original),
                            *line,
                        ));
                    }
                }
            }
            // Constructors are lowered only when referenced. A class used as
            // a method namespace need not have a callable constructor.
            Stmt::ClassDef { .. } | Stmt::EnumDef { .. } => {}
            Stmt::SelfFieldSet { field, value, line } => {
                // Inside a constructor this is a store into the object being
                // built; anywhere else the name stays dynamic, which is the
                // interpreter's `E035`.
                let object = match self.class_self {
                    Some(var) => HirExpr::Var(var),
                    None => HirExpr::Name("self".to_string()),
                };
                out.push(HirStmt::SetField {
                    object,
                    field: field.clone(),
                    value: self.expr(value),
                    line: *line,
                })
            }
            Stmt::Raise {
                identity,
                value,
                line,
            } => out.push(HirStmt::Raise {
                identity: identity.clone(),
                value: self.expr(value),
                line: *line,
            }),
            Stmt::TryCatch {
                try_body,
                catch_err,
                catch_var,
                catch_body,
                finally_body,
            } => {
                // The try body is lowered first: the catch clause's binding is
                // not in scope inside it, exactly as the interpreter has it.
                let try_body = self.stmts(try_body);
                let catch_var = match (catch_var, catch_body.is_some()) {
                    (Some(name), true) => {
                        Some(self.declare(name, SymbolKind::Var, 0, Some(Type::Str)))
                    }
                    _ => None,
                };
                let catch_body = catch_body.as_ref().map(|body| self.stmts(body));
                let finally_body = finally_body.as_ref().map(|body| self.stmts(body));
                out.push(HirStmt::TryCatch {
                    try_body,
                    catch_err: catch_err.clone(),
                    catch_var,
                    catch_body,
                    finally_body,
                    line: 0,
                });
            }
            Stmt::UseLibrary { libs, line } => out.push(HirStmt::Import {
                libs: libs.clone(),
                line: *line,
            }),
            // `<n>[s/m/h] ကို စောင့်ပါ။` is the `အချိန်` library's `စောင့်`:
            // the unit is folded into the amount, and the import is added so
            // the call resolves even though the statement names no library.
            Stmt::Wait { amount, unit, line } => {
                let mut amount = self.expr(amount);
                let factor = match unit {
                    WaitUnit::Seconds => None,
                    WaitUnit::Minutes => Some(60),
                    WaitUnit::Hours => Some(3600),
                };
                if let Some(factor) = factor {
                    amount = HirExpr::Binary(
                        '*',
                        Box::new(amount),
                        Box::new(HirExpr::Int(factor)),
                        *line,
                    );
                }
                out.push(HirStmt::Import {
                    libs: vec![("အချိန်".to_string(), None)],
                    line: *line,
                });
                out.push(HirStmt::Eval {
                    value: HirExpr::LibCall {
                        lib: "အချိန်".to_string(),
                        func: "စောင့်".to_string(),
                        args: vec![amount],
                        line: *line,
                    },
                    line: *line,
                });
            }
            // `<var> အတွက် <lib> ၏ <url> သို့ <data> ကို ပို့ပါ။` is that
            // library's `post`, stored in the named binding.
            Stmt::HttpSend {
                name,
                lib,
                url,
                data,
                line,
            } => {
                let var = self.declare(name, SymbolKind::Var, *line, None);
                let url = self.expr(url);
                let data = self.expr(data);
                out.push(HirStmt::Store {
                    var,
                    ty: None,
                    op: None,
                    value: HirExpr::LibCall {
                        lib: lib.clone(),
                        func: "post".to_string(),
                        args: vec![url, data],
                        line: *line,
                    },
                    line: *line,
                });
            }
            Stmt::EngReturn { value, line } => match self.constructor_self {
                // A `return` inside a constructor ends construction; the object
                // is still the answer, exactly as the interpreter has it.
                Some(var) => {
                    if let Some(value) = value {
                        out.push(HirStmt::Eval {
                            value: self.expr(value),
                            line: *line,
                        });
                    }
                    out.push(HirStmt::Return {
                        value: Some(HirExpr::Var(var)),
                        line: *line,
                    });
                }
                None => out.push(HirStmt::Return {
                    value: value.as_ref().map(|value| self.expr(value)),
                    line: *line,
                }),
            },
            Stmt::EngAssign { name, value, line } => {
                // The right side runs before the name exists, so a read of the
                // same name is not this brand-new binding: `n = n + 1` with no
                // `n` anywhere is a read of an unknown name, not of the slot
                // being created.
                let source = value;
                let value = self.expr(source);
                let var = self.resolver.declare_or_resolve(name, *line);
                // The binding holds whatever this value is: a routine it names
                // keeps its defaults reachable through the call, and any other
                // value clears that.
                self.note_class(var, source);
                self.note_fn(var, &value);
                if self.pinned.contains(&var) {
                    // The value still runs for its side effects, then the write
                    // raises `E104` exactly where the interpreter does.
                    out.push(HirStmt::Eval {
                        value,
                        line: *line,
                    });
                    out.push(pin_write(name, *line));
                } else {
                    out.push(HirStmt::Store {
                        var,
                        ty: None,
                        op: None,
                        value,
                        line: *line,
                    });
                }
            }
            Stmt::EngMathAssign {
                name,
                op,
                amount,
                line,
            } => {
                let amount = self.expr(amount);
                let var = self.resolver.declare_or_resolve(name, *line);
                if self.pinned.contains(&var) {
                    out.push(HirStmt::Eval {
                        value: amount,
                        line: *line,
                    });
                    out.push(pin_write(name, *line));
                } else {
                    out.push(HirStmt::Store {
                        var,
                        ty: None,
                        op: Some(*op),
                        value: amount,
                        line: *line,
                    });
                }
            }
            Stmt::EngBreak { value, line } => out.push(HirStmt::Break {
                value: value.as_ref().map(|value| self.expr(value)),
                line: *line,
            }),
            Stmt::Continue { line } => out.push(HirStmt::Continue { line: *line }),
            // One name per item, in order. Each name is declared here, so a
            // name that did not exist yet is a new binding and one that did
            // takes its item, exactly as the interpreter's `store` does.
            Stmt::Destructure { pattern, value, line } => {
                let value = self.expr(value);
                self.lower_destructure(pattern, value, *line, out);
            }
                            Stmt::Switch {
                    subject,
                    arms,
                    line,
                } => {
                    let subject = self.expr(subject);
                    let arms = arms
                        .iter()
                        .map(|arm| HirArm {
                            case: arm.case.as_ref().map(|case| self.expr(case)),
                            body: self.stmts(&arm.body),
                            line: arm.line,
                        })
                        .collect();
                    out.push(HirStmt::Switch {
                        subject,
                        arms,
                        line: *line,
                    });
                }
                Stmt::Match {
                    subject,
                    arms,
                    line,
                } => {
                    let subject = self.expr(subject);
                    let mut lowered = Vec::with_capacity(arms.len());
                    for arm in arms {
                        self.resolver.push_bindings();
                        let pattern = self.lower_pattern(&arm.pattern, arm.line);
                        let guard = arm.guard.as_ref().map(|guard| self.expr(guard));
                        let body = self.stmts(&arm.body);
                        self.resolver.pop_bindings();
                        lowered.push(HirMatchArm {
                            pattern,
                            guard,
                            body,
                            line: arm.line,
                        });
                    }
                    out.push(HirStmt::Match {
                        subject,
                        arms: lowered,
                        line: *line,
                    });
                }
            Stmt::EngFor {
                init,
                cond,
                step,
                body,
                line,
            } => {
                self.stmt(init, out);
                let step = self.single(step);
                match step {
                    Some(step) => out.push(HirStmt::While {
                        cond: self.cond(cond),
                        negate: false,
                        body: self.stmts(body),
                        step: Some(step),
                        line: *line,
                    }),
                    None => out.push(opaque("a for loop whose step is not one statement", *line)),
                }
            }
            // `<name> :<type> = loop { ... };`: the binding is seeded with its
            // type's default, then the loop runs; its `break <value>` stores
            // that value in the binding and leaves the loop.
            Stmt::EngLoopAssign {
                name,
                ty,
                body,
                line,
                ..
            } => {
                let var = match ty {
                    Some(annotation) => {
                        self.declare(name, SymbolKind::Var, *line, Some(annotation.clone()))
                    }
                    None => self.resolver.declare_or_resolve(name, *line),
                };
                if let Some(annotation) = ty {
                    let default = match annotation {
                        Type::Float => HirExpr::Float(0.0),
                        Type::Str => HirExpr::Str(String::new()),
                        Type::Bool => HirExpr::Bool(false),
                        _ => HirExpr::Int(0),
                    };
                    out.push(HirStmt::Store {
                        var,
                        ty: Some(annotation.clone()),
                        op: None,
                        value: default,
                        line: *line,
                    });
                }
                out.push(HirStmt::LoopValue {
                    var,
                    body: self.stmts(body),
                    line: *line,
                });
            }
        }
    }

    /// Lower a destructuring pattern into one `Destructure` per level. A
    /// nested list/tuple is read into a hidden binding first, then split by
    /// the next instruction, so each level keeps the same run-time count and
    /// kind checks as a flat destructuring.
    fn lower_destructure(
        &mut self,
        pattern: &DestructureItem,
        value: HirExpr,
        line: usize,
        out: &mut Vec<HirStmt>,
    ) {
        match pattern {
            DestructureItem::Name(name) => {
                // A name that already exists keeps its binding, which is the
                // same as an assignment; a new one is declared here.
                let var = self.resolver.declare_or_resolve(name, line);
                out.push(HirStmt::Store {
                    var,
                    value,
                    op: None,
                    ty: None,
                    line,
                });
            }
            DestructureItem::Seq(items) => {
                let mut vars = Vec::with_capacity(items.len());
                let mut nested: Vec<(VarId, DestructureItem)> = Vec::new();
                for item in items {
                    match item {
                        DestructureItem::Name(name) => {
                            vars.push(self.resolver.declare_or_resolve(name, line));
                        }
                        DestructureItem::Seq(inner) => {
                            self.hidden_counter += 1;
                            let hidden = format!("\u{1}destructure{}", self.hidden_counter);
                            let var = self.declare(&hidden, SymbolKind::Var, line, None);
                            vars.push(var);
                            nested.push((var, DestructureItem::Seq(inner.clone())));
                        }
                        DestructureItem::Map(entries) => {
                            self.hidden_counter += 1;
                            let hidden = format!("\u{1}destructure{}", self.hidden_counter);
                            let var = self.declare(&hidden, SymbolKind::Var, line, None);
                            vars.push(var);
                            nested.push((var, DestructureItem::Map(entries.clone())));
                        }
                    }
                }
                out.push(HirStmt::Destructure {
                    names: vars,
                    value,
                    line,
                });
                for (var, inner) in nested {
                    self.lower_destructure(&inner, HirExpr::Var(var), line, out);
                }
            }
            DestructureItem::Map(entries) => {
                // Evaluate the value once, so a complex expression on the right
                // is not re-run for every entry.
                let base = if let HirExpr::Var(v) = &value {
                    *v
                } else {
                    self.hidden_counter += 1;
                    let hidden = format!("\u{1}destructure{}", self.hidden_counter);
                    let var = self.declare(&hidden, SymbolKind::Var, line, None);
                    out.push(HirStmt::Store {
                        var,
                        value,
                        op: None,
                        ty: None,
                        line,
                    });
                    var
                };
                for (key, child) in entries {
                    let member = self.member_get_expr(HirExpr::Var(base), key, line);
                    match child {
                        DestructureItem::Name(name) => {
                            let var = self.resolver.declare_or_resolve(name, line);
                            out.push(HirStmt::Store {
                                var,
                                value: member,
                                op: None,
                                ty: None,
                                line,
                            });
                        }
                        DestructureItem::Seq(_) | DestructureItem::Map(_) => {
                            self.hidden_counter += 1;
                            let hidden = format!("\u{1}destructure{}", self.hidden_counter);
                            let var = self.declare(&hidden, SymbolKind::Var, line, None);
                            out.push(HirStmt::Store {
                                var,
                                value: member,
                                op: None,
                                ty: None,
                                line,
                            });
                            self.lower_destructure(child, HirExpr::Var(var), line, out);
                        }
                    }
                }
            }
        }
    }

    fn member_get_expr(&self, base: HirExpr, key: &str, line: usize) -> HirExpr {
        // A dict is read by key, an object by field; pick at run time so one
        // spelling works for both.
        let dict_ty = Type::Dict(Box::new(Type::Dynamic), Box::new(Type::Dynamic));
        HirExpr::Ternary(
            Box::new(HirExpr::IsType {
                value: Box::new(base.clone()),
                ty: dict_ty,
            }),
            Box::new(HirExpr::Index(
                Box::new(base.clone()),
                vec![HirExpr::Str(key.to_string())],
            )),
            Box::new(HirExpr::Field(Box::new(base), key.to_string(), line)),
        )
    }

    /// Lower one statement into a single node, for the places that need one
    /// (the step of a C-style `for`).
    fn single(&mut self, stmt: &Stmt) -> Option<Box<HirStmt>> {
        let mut nodes = Vec::new();
        self.stmt(stmt, &mut nodes);
        if nodes.len() == 1 {
            nodes.pop().map(Box::new)
        } else {
            None
        }
    }

    fn declare(&mut self, name: &str, kind: SymbolKind, line: usize, ty: Option<Type>) -> VarId {
        self.resolver.declare(name, kind, line, ty)
    }

    fn lower_pattern(&mut self, pattern: &Pattern, line: usize) -> HirPattern {
        match pattern {
            Pattern::Wildcard => HirPattern::Wildcard,
            Pattern::Ident(name) => {
                let var = self.resolver.bind_pattern(name.as_str(), line);
                HirPattern::Bind(var)
            }
            Pattern::Literal(expr) => HirPattern::Literal(self.expr(expr)),
            Pattern::Variant {
                enum_name,
                variant,
                args,
            } => HirPattern::Variant {
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                args: args
                    .iter()
                    .map(|arg| self.lower_pattern(arg, line))
                    .collect(),
            },
            Pattern::Seq(items) => HirPattern::Seq(
                items
                    .iter()
                    .map(|item| self.lower_pattern(item, line))
                    .collect(),
            ),
            Pattern::Or(alts) => HirPattern::Or(
                alts.iter()
                    .map(|alt| self.lower_pattern(alt, line))
                    .collect(),
            ),
        }
    }

    /// The index of the function called `name`, once its definition has been
    /// lowered. A function named without calling it is a function value.
    fn function_value(&mut self, name: &str) -> Option<usize> {
        let name = self.resolve_alias(name);
        self.ensure_class(&name);
        self.functions.iter().position(|f| f.name == name)
    }

    /// `name(args)`. A binding of that name in scope wins, because a callable
    /// stored in a variable is called through the value; otherwise the name
    /// is a function, a builtin or a class, which only the run time can pick.
    fn call_expr(&mut self, name: &str, args: &[Expr]) -> HirExpr {
        let args = self.exprs(args);
        match self.resolver.resolve(name) {
            Some(var) => HirExpr::CallValue(var, args),
            None => {
                let name = self.resolve_alias(name);
                self.ensure_builtin_fn(&name);
                self.ensure_class(&name);
                HirExpr::Call(name, args)
            }
        }
    }

    fn expr(&mut self, expr: &Expr) -> HirExpr {
        match expr {
            Expr::NumLit(text) => HirExpr::BadNum(text.clone()),
            Expr::Int(value) => HirExpr::Int(*value),
            Expr::Float(value) => HirExpr::Float(*value),
            Expr::StrLit(text, line) => self.text_literal(text, *line),
            Expr::BoolLit(value) => HirExpr::Bool(*value),
            Expr::NullLit => HirExpr::Null,
            Expr::Ident(name) => match self.resolver.resolve(name) {
                Some(var) => HirExpr::Var(var),
                // A function named without calling it (`alias = double;`).
                None => match self.function_value(name) {
                    Some(index) => HirExpr::Lambda(index),
                    None => {
                        // `Ident` carries no line, so the note has none either.
                        self.resolver.note_unresolved(name, 0);
                        HirExpr::Name(name.to_string())
                    }
                },
            },
            Expr::Binary(left, op, right, op_line) => HirExpr::Binary(
                *op,
                Box::new(self.expr(left)),
                Box::new(self.expr(right)),
                *op_line,
            ),
            Expr::Compare(left, op, right, _) => HirExpr::Compare(
                op.clone(),
                Box::new(self.expr(left)),
                Box::new(self.expr(right)),
            ),
            Expr::Contains(haystack, needle, _) => {
                HirExpr::Contains(Box::new(self.expr(haystack)), Box::new(self.expr(needle)))
            }
            Expr::Logical(left, op, right, _) => HirExpr::Logical(
                op.clone(),
                Box::new(self.expr(left)),
                Box::new(self.expr(right)),
            ),
            Expr::Ternary(cond, then_value, else_value, _) => HirExpr::Ternary(
                Box::new(self.expr(cond)),
                Box::new(self.expr(then_value)),
                Box::new(self.expr(else_value)),
            ),
            Expr::Not(value, _) => HirExpr::Not(Box::new(self.expr(value))),
            Expr::Neg(value, _) => HirExpr::Neg(Box::new(self.expr(value))),
            Expr::ListLit(items) => HirExpr::List(self.exprs(items)),
            Expr::TupleLit(items) => HirExpr::Tuple(self.exprs(items)),
            Expr::SetLit(items) => HirExpr::Set(self.exprs(items)),
            Expr::DictLit(pairs) => HirExpr::Dict(
                pairs
                    .iter()
                    .map(|(key, value)| (self.expr(key), self.expr(value)))
                    .collect(),
            ),
            Expr::Index(base, indices) => {
                // `grid[row, column]` is the table form of `grid[row][column]`:
                // every part after the first indexes the element before it, so
                // it lowers to the same nested reads a chained index gives.
                let mut node = self.expr(base);
                for index in indices {
                    node = HirExpr::Index(Box::new(node), vec![self.expr(index)]);
                }
                node
            }
            Expr::NewObj(name, args, _) => self.call_expr(name, args),
            Expr::Lambda {
                params,
                param_types,
                defaults,
                body,
                line,
            } => HirExpr::Lambda(self.function(
                "<lambda>",
                params,
                param_types,
                defaults,
                body,
                None,
                *line,
            )),
            Expr::Loop { body, line } => {
                self.hidden_counter += 1;
                let hidden = format!("\u{1}loop{}", self.hidden_counter);
                let var = self.declare(&hidden, SymbolKind::Var, *line, None);
                HirExpr::Loop {
                    var,
                    body: self.stmts(body),
                    line: *line,
                }
            }
            Expr::ForLoop {
                var_name,
                source,
                body,
                line,
            } => {
                self.hidden_counter += 1;
                let hidden = format!("\u{1}forloop{}", self.hidden_counter);
                let value_var = self.declare(&hidden, SymbolKind::Var, *line, None);
                let loop_var = self.declare(var_name, SymbolKind::LoopVar, *line, None);
                let hir_stmt = match source.as_ref() {
                    ForSource::Range {
                        start,
                        end,
                        step,
                        op,
                    } => HirStmt::ForRange {
                        var: loop_var,
                        start: match start {
                            Some(v) => self.expr(v),
                            None => HirExpr::Int(0),
                        },
                        end: self.expr(end),
                        step: self.expr(step),
                        op: *op,
                        body: self.stmts(body),
                        line: *line,
                        value_var: Some(value_var),
                    },
                    ForSource::RangeSigned { start, end, step } => {
                        let start = self.expr(start);
                        let end = self.expr(end);
                        let step = self.expr(step);
                        let op = match &step {
                            HirExpr::Int(v) if *v < 0 => '-',
                            HirExpr::Int(_) => '+',
                            _ => '+',
                        };
                        HirStmt::ForRange {
                            var: loop_var,
                            start,
                            end,
                            step,
                            op,
                            body: self.stmts(body),
                            line: *line,
                            value_var: Some(value_var),
                        }
                    }
                    ForSource::Auto(iter) => HirStmt::ForEach {
                        var: loop_var,
                        iter: self.expr(iter),
                        body: self.stmts(body),
                        line: *line,
                        value_var: Some(value_var),
                    },
                };
                HirExpr::ForLoop {
                    stmt: Box::new(hir_stmt),
                    value: value_var,
                    line: *line,
                }
            }
            Expr::LibCall(lib, func, args, line) => {
                if self.is_enum_constructor(lib, func) {
                    HirExpr::EnumCtor {
                        enum_name: lib.clone(),
                        variant: func.clone(),
                        args: self.exprs(args),
                    }
                } else {
                    self.member_call(lib, func, args, *line)
                }
            }
            Expr::MethodCall(receiver, func, args, line) => {
                let class = self.expr_class(receiver);
                let receiver = self.expr(receiver);
                let args = self.exprs(args);
                self.method_on_receiver(receiver, "<expression>", class, func, args, *line)
            }
            Expr::LibFnRef(lib, func, line) => {
                if self.is_enum_constructor(lib, func) {
                    HirExpr::EnumCtor {
                        enum_name: lib.clone(),
                        variant: func.clone(),
                        args: Vec::new(),
                    }
                } else if let Some(var) = self.resolver.resolve(lib) {
                    // The parser cannot tell `<lib>.<fn>` from a dot field
                    // read (`p.name`), so a name that is a variable is read
                    // as that object's field.
                    HirExpr::Field(Box::new(HirExpr::Var(var)), func.clone(), *line)
                } else {
                    HirExpr::LibFnRef {
                        lib: lib.clone(),
                        func: func.clone(),
                    }
                }
            }
            Expr::FieldAccess(object, field, line) => {
                HirExpr::Field(Box::new(self.expr(object)), field.clone(), *line)
            }
            Expr::HttpGet(lib, url, _) => HirExpr::HttpGet {
                lib: lib.clone(),
                url: Box::new(self.expr(url)),
            },
            Expr::Match { subject, arms, .. } => {
                let subject = self.expr(subject);
                let mut lowered = Vec::with_capacity(arms.len());
                for arm in arms {
                    self.resolver.push_bindings();
                    let pattern = self.lower_pattern(&arm.pattern, arm.line);
                    let guard = arm.guard.as_ref().map(|guard| self.expr(guard));
                    let value = self.expr(&arm.value);
                    self.resolver.pop_bindings();
                    lowered.push(HirMatchExprArm {
                        pattern,
                        guard,
                        value,
                        line: arm.line,
                    });
                }
                HirExpr::Match {
                    subject: Box::new(subject),
                    arms: lowered,
                }
            }
        }
    }

    /// A string literal, with the interpreter's `{Name}` placeholders and
    /// `\{`/`\}` escapes. Every placeholder becomes one `str(name)` piece and
    /// the pieces are joined left to right with `+`, which is the same text
    /// `interpolate_text` builds: a value's display form, in source order.
    ///
    /// Shapes the value model rejects at run time (`E056`/`E057`, a missing
    /// name, a `{အတု …}` field with no constructor or no name) are refused by
    /// name instead of compiled. A `{အတု <field>}` inside a constructor is
    /// compiled: it reads that field off the object being built, and a field
    /// that is not set yet raises `E059` on this literal's line.
    fn text_literal(&mut self, text: &str, line: usize) -> HirExpr {
        if !text.contains('{') && !text.contains("\\}") {
            return HirExpr::Str(text.to_string());
        }
        let mut pieces: Vec<HirExpr> = Vec::new();
        let mut literal = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            // `\{` and `\}` are literal braces, exactly as the interpreter
            // reads them; anything else after a backslash was kept verbatim
            // by the lexer already.
            if c == '\\' && matches!(chars.peek(), Some('{') | Some('}')) {
                literal.push(chars.next().unwrap());
                continue;
            }
            if c != '{' {
                literal.push(c);
                continue;
            }
            let mut name = String::new();
            let mut closed = false;
            for nc in chars.by_ref() {
                if nc == '}' {
                    closed = true;
                    break;
                }
                name.push(nc);
            }
            if !closed {
                return HirExpr::Opaque("a string with an unclosed \"{\"".to_string());
            }
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return HirExpr::Opaque("a string with an empty \"{}\"".to_string());
            }
            // The self word alone would otherwise resolve to the constructor's
            // hidden binding; the value model has no variable by that name, so
            // it raises `E058` at run time like any missing placeholder name.
            if trimmed == crate::shared::SELF_PREFIX.trim_end() {
                return HirExpr::Panic {
                    identity: "E058".to_string(),
                    message: crate::value::interpolate_missing_var_err(trimmed, line),
                };
            }
            if let Some(field) = trimmed.strip_prefix(crate::shared::SELF_PREFIX) {
                let field_name = field.trim();
                if field_name.is_empty() {
                    return HirExpr::Panic {
                        identity: "E059".to_string(),
                        message: crate::value::self_field_no_name_err(trimmed, line),
                    };
                }
                // The object under construction or the method receiver, or the
                // value model's `E060` when no class body is running.
                let base = match self.class_self {
                    Some(var) => HirExpr::Var(var),
                    None => {
                        return HirExpr::Panic {
                            identity: "E060".to_string(),
                            message: crate::value::self_field_outside_class_err(trimmed, line),
                        }
                    }
                };
                if !literal.is_empty() {
                    pieces.push(HirExpr::Str(std::mem::take(&mut literal)));
                }
                pieces.push(HirExpr::ToStr(Box::new(HirExpr::SelfField {
                    base: Box::new(base),
                    field: field_name.to_string(),
                    missing: crate::value::self_field_missing_err(field_name, trimmed, line),
                })));
                continue;
            }
            if !literal.is_empty() {
                pieces.push(HirExpr::Str(std::mem::take(&mut literal)));
            }
            let value = match self.resolver.resolve(trimmed) {
                Some(var) => HirExpr::Var(var),
                None => {
                    self.resolver.note_unresolved(trimmed, 0);
                    HirExpr::Name(trimmed.to_string())
                }
            };
            pieces.push(HirExpr::ToStr(Box::new(value)));
        }
        if !literal.is_empty() {
            pieces.push(HirExpr::Str(literal));
        }
        let mut pieces = pieces.into_iter();
        let Some(mut text) = pieces.next() else {
            return HirExpr::Str(String::new());
        };
        for piece in pieces {
            // A join cannot fail, so it carries no operator line.
            text = HirExpr::Binary('+', Box::new(text), Box::new(piece), 0);
        }
        text
    }

    fn exprs(&mut self, list: &[Expr]) -> Vec<HirExpr> {
        let mut out = Vec::with_capacity(list.len());
        for expr in list {
            out.push(self.expr(expr));
        }
        out
    }

    /// Lower a condition chain, `a && !b || c`, into one expression: each atom
    /// is a comparison (or a bare truthiness test), and the chain's operators
    /// join them.
    fn cond(&mut self, chain: &CondChain) -> HirExpr {
        let mut value = self.atom(&chain.first);
        for (op, atom) in &chain.rest {
            let right = self.atom(atom);
            value = HirExpr::Logical(op.clone(), Box::new(value), Box::new(right));
        }
        value
    }

    fn atom(&mut self, atom: &CondAtom) -> HirExpr {
        let mut value = match (&atom.type_check, &atom.op) {
            // `ကိန်း` is the broad number test, not one of the `Type` values.
            (Some(type_name), _) if type_name == "ကိန်း" => {
                HirExpr::IsNumber(Box::new(self.expr(&atom.lhs)))
            }
            (Some(type_name), _) => match Type::named(type_name) {
                Some(ty) => HirExpr::IsType {
                    value: Box::new(self.expr(&atom.lhs)),
                    ty,
                },
                None => HirExpr::Opaque(format!("a check against the type \"{}\"", type_name)),
            },
            (None, Some(op)) => match &atom.rhs {
                Some(rhs) => HirExpr::Compare(
                    op.clone(),
                    Box::new(self.expr(&atom.lhs)),
                    Box::new(self.expr(rhs)),
                ),
                None => HirExpr::Opaque("a comparison without a right side".to_string()),
            },
            (None, None) => self.expr(&atom.lhs),
        };
        if atom.negate {
            value = HirExpr::Not(Box::new(value));
        }
        value
    }

    fn member_call(&mut self, lib: &str, func: &str, args: &[Expr], line: usize) -> HirExpr {
        let args = self.exprs(args);
        if self.compile_class_method(lib, func) {
            return call(&format!("{lib}.{func}"), args);
        }
        // `p.method(...)`: a receiver whose class the build knows (it was
        // built by a constructor here) reaches that class's method, with the
        // object filling the method's `self` parameter. The call then has the
        // method's own name, so the analyzer checks its argument count and a
        // wrong one is refused with both counts.
        if let Some(var) = self.resolver.resolve(lib) {
            let class = self.var_class.get(&var).cloned();
            return self.method_on_receiver(HirExpr::Var(var), lib, class, func, args, line);
        }
        if self.script_libraries.contains(lib)
            && !self.functions.iter().any(|function| function.name == func)
        {
            self.ensure_class(func);
        }
        HirExpr::LibCall {
            lib: lib.to_string(),
            func: func.to_string(),
            args,
            line,
        }
    }

    /// Call `func` on `receiver`, whose class is known here or dispatched at
    /// run time from the classes that declare the method.
    fn method_on_receiver(
        &mut self,
        receiver: HirExpr,
        _label: &str,
        class: Option<String>,
        func: &str,
        args: Vec<HirExpr>,
        line: usize,
    ) -> HirExpr {
        let arity = args.len();
        if let Some(class) = class {
            if self.compile_class_method(&class, func) {
                let mut call_args = args;
                if self.method_takes_receiver(&class, func) {
                    call_args.insert(0, receiver);
                }
                return call(&format!("{class}.{func}"), call_args);
            }
            // The class is known and has no such method. Fall through to the
            // run-time dispatcher so the value model's `E031` is raised with
            // the call line and can be caught, exactly like a dynamic receiver.
        }
        // The object may hold any class: the dispatcher tests every declared
        // class at run time. A class without the method raises `E031`, and one
        // whose method takes another count raises `E033`.
        let dispatcher = self.ensure_dyn_method_dispatcher(func, arity, line);
        let mut dispatcher_args = vec![receiver];
        dispatcher_args.extend(args);
        HirExpr::Call(dispatcher, dispatcher_args)
    }

    /// Whether `lib.func` names a declared enum variant or one of the
    /// built-in `Option` / `Result` variants.
    fn is_enum_constructor(&self, lib: &str, func: &str) -> bool {
        if self.enums.contains_key(lib) {
            return true;
        }
        matches!(
            (lib, func),
            ("Option" | "option", "Some" | "None")
                | ("Result" | "result", "Ok" | "Err")
        )
    }

    /// Remember the routine a binding holds, so a call through it can fill the
    /// defaults that routine declares. A value that is not a function clears
    /// it, and a binding of another function value keeps the routine it names.
    fn note_fn(&mut self, var: VarId, value: &HirExpr) {
        let held = match value {
            HirExpr::Lambda(index) => Some(*index),
            HirExpr::Var(other) => self.var_fn.get(other).copied(),
            _ => None,
        };
        match held {
            Some(index) => {
                self.var_fn.insert(var, index);
            }
            None => {
                self.var_fn.remove(&var);
            }
        }
    }

    /// The class a value answers, when this build knows it: a constructor
    /// call, a binding that holds one, or a call to a function whose every
    /// `return` answers one class.
    fn expr_class(&mut self, value: &Expr) -> Option<String> {
        match value {
            Expr::NewObj(class, _, _) if self.classes.contains_key(class) => Some(class.clone()),
            Expr::NewObj(name, _, _) => self.class_flow.result.get(name.as_str()).cloned(),
            Expr::Ident(name) => self
                .resolver
                .resolve(name)
                .and_then(|var| self.var_class.get(&var).cloned()),
            _ => None,
        }
    }

    /// Remember the class a variable holds, so a later `p.method(...)` can name
    /// the method. A value of another class (or none) clears it.
    fn note_class(&mut self, var: VarId, value: &Expr) {
        match self.expr_class(value) {
            Some(class) => {
                self.var_class.insert(var, class);
            }
            None => {
                self.var_class.remove(&var);
            }
        }
    }

    /// Compile the method `class.func` on its first call, and say whether the
    /// class declares it. Existing instance constructors may depend on header
    /// parameters and `self`, which a class-name call does not supply; merely
    /// defining one must retain its existing behavior.
    fn compile_class_method(&mut self, class: &str, func: &str) -> bool {
        let key = (class.to_string(), func.to_string());
        let Some(Stmt::FuncDef {
            params,
            param_types,
            return_type,
            defaults,
            body,
            line,
            ..
        }) = self.class_methods.get(&key).cloned()
        else {
            return false;
        };
        if self.compiled_methods.insert(key) {
            let outer = self.class_self.take();
            let outer_ctor = self.constructor_self.take();
            self.function(
                &format!("{class}.{func}"),
                &params,
                &param_types,
                &defaults,
                &body,
                return_type,
                line,
            );
            self.class_self = outer;
            self.constructor_self = outer_ctor;
        }
        true
    }

    /// Whether the method `class.func` contains a `return` with a value on at
    /// least one path. Used by the dynamic dispatcher to decide whether a
    /// branch returns a value or `null`.
    fn method_returns_value(&self, class: &str, func: &str) -> bool {
        let key = (class.to_string(), func.to_string());
        let Some(Stmt::FuncDef { body, .. }) = self.class_methods.get(&key) else {
            return false;
        };
        stmt_returns_value(body)
    }

    /// Build (once) a dispatcher for a method whose receiver's class is only
    /// known at run time. It tests every declared class: a class whose method
    /// takes this count calls it, a class whose method takes another count
    /// raises `E033`, and a class without the method raises `E031`.
    fn ensure_dyn_method_dispatcher(
        &mut self,
        func: &str,
        arity: usize,
        line: usize,
    ) -> String {
        let name = format!("__dyn_{func}_{arity}_{line}");
        if self.functions.iter().any(|function| function.name == name) {
            return name;
        }
        let mut classes: Vec<String> = self.classes.keys().cloned().collect();
        classes.sort();
        // For each class that declares this method: (required, total, fits,
        // takes_receiver). A method whose first parameter is `self` gets the
        // receiver as one more argument; a method without it is called through
        // its class name with the call's own arguments.
        let mut methods: std::collections::BTreeMap<String, (usize, usize, bool, bool)> =
            std::collections::BTreeMap::new();
        let mut any_returns_value = false;
        for class in &classes {
            let key = (class.clone(), func.to_string());
            let Some(Stmt::FuncDef {
                params, defaults, ..
            }) = self.class_methods.get(&key)
            else {
                continue;
            };
            let takes_receiver = matches!(
                params.first().map(String::as_str),
                Some("self") | Some(SELF_NAME)
            );
            let total = params.len();
            let required = total.saturating_sub(defaults.iter().filter(|d| d.is_some()).count());
            let passed = if takes_receiver { arity + 1 } else { arity };
            let fits = required <= passed && passed <= total;
            if fits {
                self.compile_class_method(class, func);
                if self.method_returns_value(class, func) {
                    any_returns_value = true;
                }
            }
            methods.insert(class.clone(), (required, total, fits, takes_receiver));
        }
        let params: Vec<String> =
            std::iter::once("self".to_string())
                .chain((0..arity).map(|index| format!("a{}", index)))
                .collect();
        self.resolver.enter(&params, 0);
        let self_var = self.resolver.resolve("self").unwrap();
        let arg_vars: Vec<VarId> = (0..arity)
            .map(|index| self.resolver.resolve(&format!("a{}", index)).unwrap())
            .collect();
        let mut body = Vec::new();
        for class in &classes {
            let cond = HirExpr::IsType {
                value: Box::new(HirExpr::Var(self_var)),
                ty: Type::Named(class.clone()),
            };
            let then_body = match methods.get(class) {
                Some((_required, _total, true, takes_receiver)) => {
                    let mut call_args = Vec::new();
                    if *takes_receiver {
                        call_args.push(HirExpr::Var(self_var));
                    }
                    call_args.extend(arg_vars.iter().map(|var| HirExpr::Var(*var)));
                    let call = HirExpr::Call(format!("{}.{}", class, func), call_args);
                    if any_returns_value {
                        vec![HirStmt::Return {
                            value: Some(if self.method_returns_value(class, func) {
                                call
                            } else {
                                HirExpr::Null
                            }),
                            line: 0,
                        }]
                    } else {
                        vec![
                            HirStmt::Eval {
                                value: call,
                                line: 0,
                            },
                            HirStmt::Return {
                                value: None,
                                line: 0,
                            },
                        ]
                    }
                }
                Some((required, total, false, takes_receiver)) => {
                    let passed = if *takes_receiver { arity + 1 } else { arity };
                    let message = crate::value::eng_arity_err(
                        &format!("{class}.{func}"),
                        passed,
                        *required,
                        *total,
                        line,
                    );
                    vec![HirStmt::Panic {
                        identity: "E033".to_string(),
                        message,
                        line,
                    }]
                }
                None => {
                    let message = crate::value::eng_missing_function_err(
                        line,
                        &format!("{class}.{func}"),
                    );
                    vec![HirStmt::Panic {
                        identity: "E031".to_string(),
                        message,
                        line,
                    }]
                }
            };
            body.push(HirStmt::If {
                branches: vec![HirBranch {
                    cond: Some(cond),
                    negate: false,
                    body: then_body,
                    line: 0,
                }],
            });
        }
        if !methods.values().any(|(_, _, fits, _)| *fits) {
            // Every branch raises. Keep a reachable return of a dynamic kind
            // through a class name no program can declare, so a caller's use
            // of the call still has a result kind to compile.
            let impossible = HirExpr::IsType {
                value: Box::new(HirExpr::Var(self_var)),
                ty: Type::Named("<no method>".to_string()),
            };
            body.push(HirStmt::If {
                branches: vec![HirBranch {
                    cond: Some(impossible),
                    negate: false,
                    body: vec![HirStmt::Return {
                        value: Some(HirExpr::Field(
                            Box::new(HirExpr::Var(self_var)),
                            "__unreachable".to_string(),
                            0,
                        )),
                        line: 0,
                    }],
                    line: 0,
                }],
            });
        }
        body.push(HirStmt::Panic {
            identity: "E031".to_string(),
            message: crate::value::eng_missing_function_err(line, func),
            line,
        });
        let frame = self.resolver.leave();
        let hir_params = frame
            .params
            .iter()
            .zip(params.iter())
            .map(|(var, param_name)| HirParam {
                var: *var,
                name: param_name.clone(),
                default: None,
                ty: None,
            })
            .collect();
        self.functions.push(HirFn {
            name: name.clone(),
            params: hir_params,
            body,
            line: 0,
            return_type: None,
            captures: frame.captures,
            constructor: false,
        });
        name
    }

    /// Whether the method's first parameter is the receiver, which an object
    /// call (`p.method(...)`) fills with the object itself.
    fn method_takes_receiver(&self, class: &str, func: &str) -> bool {
        matches!(
            self.class_methods.get(&(class.to_string(), func.to_string())),
            Some(Stmt::FuncDef { params, .. })
                if matches!(params.first().map(String::as_str), Some("self") | Some(SELF_NAME))
        )
    }

    /// `map`, `filter` and `reduce` are high-level helpers rather than
    /// machine routines: the first call to one adds that body to the program,
    /// written in Akkhara, so it compiles exactly like a function the program
    /// wrote itself. A name the program defines stays the program's own.
    fn ensure_builtin_fn(&mut self, name: &str) {
        let Some(source) = builtin_fn_source(name) else {
            return;
        };
        if self.user_fns.contains(name) || !self.builtin_fns.insert(name.to_string()) {
            return;
        }
        let Ok(tokens) = crate::frontend::lexer::lex(&source) else {
            return;
        };
        let Ok(stmts) = crate::frontend::parser::parse(&tokens) else {
            return;
        };
        let mut ignored = Vec::new();
        for stmt in &stmts {
            self.stmt(stmt, &mut ignored);
        }
    }

    fn ensure_class(&mut self, name: &str) {
        if let Some(Stmt::ClassDef {
            params,
            param_types,
            body,
            line,
            ..
        }) = self.classes.get(name).cloned()
        {
            if self.compiled_classes.insert(name.to_string()) {
                self.class_def(
                    name,
                    params.as_deref(),
                    param_types.as_deref(),
                    &body,
                    line,
                );
            }
        }
    }

    /// Lower a function or lambda body under its own frame, and return its
    /// index in `functions`.
    fn function(
        &mut self,
        name: &str,
        params: &[String],
        param_types: &[Option<Type>],
        defaults: &[Option<Expr>],
        body: &[Stmt],
        return_type: Option<Type>,
        line: usize,
    ) -> usize {
        self.resolver.enter(params, line);
        // A method's receiver parameter is the object `အတု <field> သည် ...`
        // and `{အတု <field>}` name. Point the self binding at that parameter
        // while the body is lowered, then restore the outer frame's binding.
        let outer_self = match params.first().map(String::as_str) {
            Some("self") | Some(SELF_NAME) => self
                .resolver
                .resolve(&params[0])
                .map(|var| self.class_self.replace(var))
                .unwrap_or_else(|| self.class_self),
            _ => self.class_self,
        };
        // A parameter whose every call site passes one class names that class,
        // so `p.method(...)` inside the body compiles (step 8G-2).
        for (position, param) in params.iter().enumerate() {
            let class = self
                .class_flow
                .params
                .get(&(name.to_string(), position))
                .cloned();
            if let Some(class) = class {
                if let Some(var) = self.resolver.resolve(param) {
                    self.var_class.insert(var, class);
                }
            }
        }
        // A default is evaluated in the call's own frame, so it can read the
        // parameters before it (`fn f(a, b = a + 1)`). It is resolved after
        // the frame is entered for exactly that reason.
        let defaults: Vec<Option<HirExpr>> = defaults
            .iter()
            .map(|default| default.as_ref().map(|value| self.expr(value)))
            .collect();
        let body = self.stmts(body);
        self.class_self = outer_self;
        let frame = self.resolver.leave();
        let params = frame
            .params
            .iter()
            .zip(params.iter())
            .zip(defaults)
            .enumerate()
            .map(|(position, ((var, name), default))| HirParam {
                var: *var,
                name: name.clone(),
                default,
                ty: param_types.get(position).cloned().flatten(),
            })
            .collect();
        self.functions.push(HirFn {
            name: name.to_string(),
            params,
            body,
            line,
            return_type,
            captures: frame.captures,
            constructor: false,
        });
        self.functions.len() - 1
    }

    /// `နည်း Name(params) သည် ... ပြီး။`: a class becomes one function named
    /// after it, which builds the object, runs the constructor body with that
    /// object as `self`, and answers it -- what `construct_object` does in the
    /// interpreter. The first method remains the constructor, and a header
    /// parameter list wins over its own. Methods also compile under qualified
    /// names for calls through the class name; these have no implicit `self`.
    fn class_def(
        &mut self,
        name: &str,
        header: Option<&[String]>,
        header_types: Option<&[Option<Type>]>,
        body: &[Stmt],
        line: usize,
    ) {
        let (method_params, method_types, method_body) = match body.first() {
            Some(Stmt::FuncDef {
                params,
                param_types,
                body,
                ..
            }) => (params.clone(), param_types.clone(), body.clone()),
            _ => (Vec::new(), Vec::new(), Vec::new()),
        };
        let params: Vec<String> = match header {
            Some(header) => header.to_vec(),
            None => method_params,
        };
        let param_types: Vec<Option<Type>> = match header_types {
            Some(types) => types.to_vec(),
            None => method_types,
        };
        self.resolver.enter(&params, line);
        let self_var = self.declare(SELF_NAME, SymbolKind::Var, line, None);
        let outer = self.class_self.replace(self_var);
        let outer_ctor = self.constructor_self.replace(self_var);
        let mut stmts = Vec::with_capacity(method_body.len() + 2);
        stmts.push(HirStmt::NewObject {
            var: self_var,
            class: name.to_string(),
            line,
        });
        stmts.extend(self.stmts(&method_body));
        stmts.push(HirStmt::Return {
            value: Some(HirExpr::Var(self_var)),
            line,
        });
        self.class_self = outer;
        self.constructor_self = outer_ctor;
        let frame = self.resolver.leave();
        let params = frame
            .params
            .iter()
            .zip(params.iter())
            .enumerate()
            .map(|(position, (var, name))| HirParam {
                var: *var,
                name: name.clone(),
                default: None,
                ty: param_types.get(position).cloned().flatten(),
            })
            .collect();
        self.functions.push(HirFn {
            name: name.to_string(),
            params,
            body: stmts,
            line,
            return_type: None,
            captures: frame.captures,
            constructor: true,
        });
    }
}

/// The Akkhara body of one higher-order builtin, or `None` for a name that is
/// not one. Each takes the callback as an ordinary function value, so the
/// backend's own call-through-a-value path does the work. A Myanmar spelling
/// names the same body, and the definition carries the spelling the call used,
/// so the two spellings never share a function by accident.
fn builtin_fn_source(name: &str) -> Option<String> {
    let (params, body) = match name {
        "map" | "ပြောင်းလဲ" => (
            "xs, f",
            "    out = [];\n    for x in xs {\n        push(out, f(x));\n    }\n    return out;\n",
        ),
        "filter" | "စစ်ထုတ်" => (
            "xs, f",
            "    out = [];\n    for x in xs {\n        if (!f(x)) {\n            continue;\n        }\n        push(out, x);\n    }\n    return out;\n",
        ),
        "reduce" | "စုစည်း" => (
            "xs, f, init",
            "    acc = init;\n    for x in xs {\n        acc = f(acc, x);\n    }\n    return acc;\n",
        ),
        "expect_eq" => ("a, b", "    if (a != b) {\n        throw \"expect_eq failed\" as E178;\n    }\n"),
        "expect_true" => ("cond", "    if (!cond) {\n        throw \"expect_true failed\" as E178;\n    }\n"),
        "expect_error" => (
            "f, expected",
            "    စမ်းရန်\n        f();\n        throw \"expected error\" as E178;\n    E ကို ဖမ်းပါ။\n        if (expected == \"E178\") {\n            return;\n        }\n        if (starts_with(E, expected)) {\n            return;\n        }\n        throw \"unexpected error\" as E178;\n    ပြီး။\n",
        ),
        _ => return None,
    };
    Some(format!("fn {name}({params}) {{\n{body}}}\n"))
}

fn call(name: &str, args: Vec<HirExpr>) -> HirExpr {
    HirExpr::Call(name.to_string(), args)
}

fn opaque(what: &str, line: usize) -> HirStmt {
    HirStmt::Opaque {
        what: what.to_string(),
        line,
    }
}

// --- HIR -> MIR ------------------------------------------------------------

/// How a call fills the trailing parameters a default gives a function.
#[derive(Debug, Clone)]
struct DefaultInfo {
    /// The function's index in `HirProgram.functions`, which a call through a
    /// value knows from the binding it holds.
    index: usize,
    /// The function's own name, for a refusal message.
    name: String,
    /// The parameters without a default: the fewest a call may supply. A call
    /// below that keeps its own count, so the analyzer refuses it.
    required: usize,
    /// The full parameter count.
    total: usize,
    /// For each parameter, the helper that computes its default, if it has
    /// one. A helper takes the parameters before it and returns the value.
    helpers: Vec<Option<String>>,
}

/// The defaults of every function, by name and by index.
#[derive(Debug, Clone, Default)]
struct Defaults {
    /// By function name. A lambda is written `<lambda>` more than once, so only
    /// a named function has an entry here -- a named call knows only the name.
    by_name: std::collections::HashMap<String, DefaultInfo>,
    /// By function index, which a call through a function value uses.
    by_index: std::collections::HashMap<usize, DefaultInfo>,
}

/// The name of the helper that computes the parameter `position` of the
/// function at `index`. `#` cannot appear in a name a program writes, so it
/// cannot collide; the index keeps two lambdas' helpers apart.
fn default_helper_name(function: &str, index: usize, position: usize) -> String {
    format!("{}#default#{}#{}", function, index, position)
}

/// Lower every HIR function to basic blocks, top-level statements first.
pub(crate) fn mir(program: &HirProgram) -> Result<MirProgram, String> {
    // The functions whose trailing parameters carry a default. A call that
    // leaves one off computes it with a helper first, so the call itself
    // still passes every argument and the defaults run in the callee's own
    // frame, where they can read the parameters before them.
    let mut defaults = Defaults::default();
    for (index, function) in program.functions.iter().enumerate() {
        if function.constructor {
            continue;
        }
        let required = function
            .params
            .iter()
            .filter(|param| param.default.is_none())
            .count();
        if required < function.params.len() {
            let info = DefaultInfo {
                index,
                name: function.name.clone(),
                required,
                total: function.params.len(),
                helpers: (0..function.params.len())
                    .map(|position| {
                        function.params[position]
                            .default
                            .as_ref()
                            .map(|_| default_helper_name(&function.name, index, position))
                    })
                    .collect(),
            };
            defaults.by_index.insert(index, info.clone());
            if function.name != "<lambda>" {
                defaults.by_name.insert(function.name.clone(), info);
            }
        }
    }
    let var_fn = &program.var_fn;
    let mut functions = Vec::with_capacity(program.functions.len() + 1);
    let mut needed = Vec::new();
    let (main, more) = lower_fn(
        &program.main,
        true,
        &program.script_libraries,
        &defaults,
        var_fn,
    )?;
    functions.push(main);
    needed.extend(more);
    for function in &program.functions {
        let (lowered, more) = lower_fn(
            function,
            false,
            &program.script_libraries,
            &defaults,
            var_fn,
        )?;
        functions.push(lowered);
        needed.extend(more);
    }
    // Each helper is a plain function: its parameters are the ones before the
    // defaulted one, and its body returns the default. Only the helpers a
    // call actually needs are built, so an unused default costs nothing.
    let mut made = std::collections::HashSet::new();
    while let Some((index, position)) = needed.pop() {
        if !made.insert((index, position)) {
            continue;
        }
        let Some(function) = program.functions.get(index) else {
            continue;
        };
        let Some(default) = function.params[position].default.clone() else {
            continue;
        };
        let name = function.name.clone();
        let helper = HirFn {
            name: default_helper_name(&name, index, position),
            params: function.params[..position].to_vec(),
            body: vec![HirStmt::Return {
                value: Some(default),
                line: function.line,
            }],
            line: function.line,
            return_type: None,
            captures: function.captures.clone(),
            constructor: false,
        };
        let (lowered, more) = lower_fn(&helper, false, &program.script_libraries, &defaults, var_fn)?;
        functions.push(lowered);
        needed.extend(more);
    }
    // The libraries this program may call, in written order. The statements
    // themselves lower to nothing: a compiled library is pure computation
    // with no loader to run, and any alias its `use` named resolves
    // through this list.
    let mut libraries = Vec::new();
    for statement in &program.main.body {
        if let HirStmt::Import { libs, .. } = statement {
            libraries.extend(libs.iter().cloned());
        }
    }
    Ok(MirProgram {
        functions,
        libraries,
    })
}

/// Lower one function. It also reports the default helpers its calls need, so
/// `mir` can build them after the program's own functions.
fn lower_fn(
    function: &HirFn,
    is_main: bool,
    libraries: &[String],
    defaults: &Defaults,
    var_fn: &std::collections::HashMap<VarId, usize>,
) -> Result<(MirFn, Vec<(usize, usize)>), String> {
    let mut builder = Builder::new();
    let mut ctx = Ctx {
        loops: Vec::new(),
        breaks: Vec::new(),
        handlers: Vec::new(),
        escape: None,
        is_main,
        finallys: Vec::new(),
        script_libraries: libraries.to_vec(),
        defaults: defaults.clone(),
        var_fn: var_fn.clone(),
        needed: Vec::new(),
    };
    // A function body's last expression is its value: `fn(x) { x * x; }`
    // returns the product, which is what the interpreter's bodies do. The
    // top-level program keeps it a statement, because `<main>` has no value.
    let (tail, head) = match function.body.split_last() {
        Some((last, head)) => (Some(last), head),
        None => (None, &function.body[..]),
    };
    stmts(&mut builder, &mut ctx, head)?;
    match tail {
        Some(HirStmt::Eval { value, line }) if !is_main => {
            let value = operand(&mut builder, &mut ctx, value, *line)?;
            builder.terminate(Terminator::Return(Some(value)));
        }
        Some(last) => stmts(&mut builder, &mut ctx, std::slice::from_ref(last))?,
        None => {}
    }
    // Close the body explicitly. Leaving it open would let `finish` give it a
    // fall-through to the next block, and a statement after an `if` is not
    // the last block that was created -- it would fall into the `if` body.
    if !builder.is_terminated() {
        builder.terminate(if is_main {
            Terminator::Exit
        } else {
            Terminator::Return(None)
        });
    }
    let mut mir = builder.finish(
        function.name.clone(),
        function.params.iter().map(|param| param.var).collect(),
        function
            .captures
            .iter()
            .map(|capture| capture.var)
            .collect(),
    );
    mir.constructor = function.constructor;
    mir.required = function
        .params
        .iter()
        .filter(|param| param.default.is_none())
        .count();
    Ok((mir, ctx.needed))
}

/// Fill the trailing parameters a default gives a function. The helper for
/// each one takes the arguments before it, so a default can read the
/// parameters before it, and the call then passes every argument.
fn fill_defaults(builder: &mut Builder, ctx: &mut Ctx, args: &mut Vec<Operand>, info: &DefaultInfo) {
    if args.len() < info.required || args.len() >= info.total {
        return;
    }
    for position in args.len()..info.total {
        let Some(helper) = info.helpers[position].clone() else {
            break;
        };
        if !ctx.needed.contains(&(info.index, position)) {
            ctx.needed.push((info.index, position));
        }
        let dest = builder.temp();
        builder.emit(MirInst::Call {
            dest,
            name: helper,
            args: args.clone(),
            line: 0,
        });
        let target = raise_target(builder, ctx);
        builder.emit(MirInst::CheckError { target });
        args.push(Operand::Temp(dest));
    }
}

fn unsupported(line: usize, what: &str) -> String {
    format!("E176 လိုင်း {} တွင် {} ကို MIR ဖြင့် မထောက်ပံ့သေးပါ။", line, what)
}

/// What a `raise` has to unwind through while one function is being lowered.
struct Ctx {
    /// The blocks a `break` and a `continue` jump to, innermost loop last,
    /// with the `finally` depth the loop was entered at (a `break` that would
    /// leave a `finally` is refused instead of skipping it).
    loops: Vec<(BlockId, BlockId, usize)>,
    /// Where a `break` leaves, innermost last, with the `finally` depth it
    /// was entered at and the binding a `break <value>` assigns (only a
    /// loop-as-value has one; a plain loop or a switch has none). A loop and
    /// a `switch` both push here (a `break` in a switch arm stops the switch,
    /// not the loop around it), while `continue` still reads `loops`, because
    /// it skips a switch and reaches the loop.
    breaks: Vec<(BlockId, usize, Option<VarId>)>,
    /// The dispatch block of every enclosing try, innermost last. A raise
    /// jumps to the innermost one; a call is followed by a check that does.
    handlers: Vec<BlockId>,
    /// The block a raise goes to when no try in this function catches it,
    /// created on first use.
    escape: Option<BlockId>,
    /// `<main>` reports an uncaught raise; a function returns with it pending
    /// so its caller's own check deals with it.
    is_main: bool,
    /// The `finally` bodies that have to run before control leaves, innermost
    /// last. A `break`, `continue` or `return` emits a copy of each one on its
    /// way out, so a jump never skips a `finally`.
    finallys: Vec<Vec<HirStmt>>,
    /// The script libraries compiled into this program: an import naming one
    /// has no loader to run, so it is accepted instead of refused.
    script_libraries: Vec<String>,
    /// How a call fills the trailing parameters a default gives a function
    /// (see `mir`).
    defaults: Defaults,
    /// The routine each binding holds, so a call through one can fill that
    /// routine's defaults (see `Lower::var_fn`).
    var_fn: std::collections::HashMap<VarId, usize>,
    /// The default helpers this function's calls need, as `(function index,
    /// parameter)`. `mir` builds each one after the program's own functions.
    needed: Vec<(usize, usize)>,
}

/// Where a raise (or a call that may raise) goes when no try in this function
/// catches it.
fn escape_block(builder: &mut Builder, ctx: &mut Ctx) -> BlockId {
    if let Some(block) = ctx.escape {
        return block;
    }
    let block = builder.block();
    ctx.escape = Some(block);
    let current = builder.current();
    builder.switch(block);
    builder.terminate(if ctx.is_main {
        Terminator::ReportError
    } else {
        Terminator::Propagate
    });
    builder.switch(current);
    block
}

/// The innermost enclosing handler, or this function's escape block.
fn raise_target(builder: &mut Builder, ctx: &mut Ctx) -> BlockId {
    match ctx.handlers.last() {
        Some(handler) => *handler,
        None => escape_block(builder, ctx),
    }
}

/// Put an operand in a fresh temporary, so a value that is read more than once
/// (the subject of a `switch`) is evaluated exactly once.
fn move_to_temp(builder: &mut Builder, value: Operand) -> Temp {
    let dest = builder.temp();
    builder.emit(MirInst::Move { dest, value });
    dest
}

/// Test one match pattern against `value`. On a mismatch control branches to
/// `fail`; on success the builder is left in a fresh open block.
fn test_pattern(
    builder: &mut Builder,
    ctx: &mut Ctx,
    value: &Operand,
    pattern: &HirPattern,
    fail: BlockId,
    line: usize,
) -> Result<(), String> {
    match pattern {
        HirPattern::Wildcard => Ok(()),
        HirPattern::Bind(var) => {
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: None,
                value: value.clone(),
                line,
                target,
            });
            Ok(())
        }
        HirPattern::Literal(expr) => {
            let literal = operand(builder, ctx, expr, line)?;
            let dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest,
                op: "==".to_string(),
                lhs: value.clone(),
                rhs: literal,
                line,
                target,
            });
            branch_to_success(builder, ctx, Operand::Temp(dest), fail, line);
            Ok(())
        }
        HirPattern::Variant {
            enum_name,
            variant,
            args,
        } => {
            let class_dest = builder.temp();
            builder.emit(MirInst::IsType {
                dest: class_dest,
                value: value.clone(),
                ty: Type::Named(enum_name.clone()),
            });
            branch_to_success(builder, ctx, Operand::Temp(class_dest), fail, line)?;

            let field_dest = builder.temp();
            builder.emit(MirInst::Field {
                dest: field_dest,
                base: value.clone(),
                field: "variant".to_string(),
                line,
                missing: None,
            });
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            let variant_dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest: variant_dest,
                op: "==".to_string(),
                lhs: Operand::Temp(field_dest),
                rhs: Operand::Const(Const::Str(variant.clone())),
                line,
                target,
            });
            branch_to_success(builder, ctx, Operand::Temp(variant_dest), fail, line)?;

            for (index, arg) in args.iter().enumerate() {
                let payload = builder.temp();
                builder.emit(MirInst::Field {
                    dest: payload,
                    base: value.clone(),
                    field: format!("arg{}", index),
                    line,
                    missing: None,
                });
                let target = raise_target(builder, ctx);
                builder.emit(MirInst::CheckError { target });
                test_pattern(builder, ctx, &Operand::Temp(payload), arg, fail, line)?;
            }
            Ok(())
        }
        HirPattern::Seq(items) => {
            let list_dest = builder.temp();
            builder.emit(MirInst::IsType {
                dest: list_dest,
                value: value.clone(),
                ty: Type::List(Box::new(Type::Dynamic)),
            });
            let check_tuple = builder.block();
            let sequence_ok = builder.block();
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Branch {
                cond: Operand::Temp(list_dest),
                then_block: sequence_ok,
                else_block: check_tuple,
                line,
                target,
            });
            builder.switch(check_tuple);
            let tuple_dest = builder.temp();
            builder.emit(MirInst::IsType {
                dest: tuple_dest,
                value: value.clone(),
                ty: Type::Tuple(Vec::new()),
            });
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Branch {
                cond: Operand::Temp(tuple_dest),
                then_block: sequence_ok,
                else_block: fail,
                line,
                target,
            });
            builder.switch(sequence_ok);

            let len_dest = builder.temp();
            builder.emit(MirInst::Len {
                dest: len_dest,
                value: value.clone(),
            });
            let length_dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest: length_dest,
                op: "==".to_string(),
                lhs: Operand::Temp(len_dest),
                rhs: Operand::Const(Const::Int(items.len() as i64)),
                line,
                target,
            });
            branch_to_success(builder, ctx, Operand::Temp(length_dest), fail, line)?;

            for (index, item) in items.iter().enumerate() {
                let element = builder.temp();
                builder.emit(MirInst::Index {
                    dest: element,
                    base: value.clone(),
                    indices: vec![Operand::Const(Const::Int(index as i64))],
                    line,
                });
                test_pattern(builder, ctx, &Operand::Temp(element), item, fail, line)?;
            }
            Ok(())
        }
        HirPattern::Or(alts) => {
            let success = builder.block();
            for (index, alt) in alts.iter().enumerate() {
                let next = if index + 1 < alts.len() {
                    Some(builder.block())
                } else {
                    None
                };
                let alt_fail = next.unwrap_or(fail);
                test_pattern(builder, ctx, value, alt, alt_fail, line)?;
                builder.terminate(Terminator::Goto(success));
                if let Some(next) = next {
                    builder.switch(next);
                }
            }
            builder.switch(success);
            Ok(())
        }
    }
}

/// Branch to a fresh success block when `cond` is true, otherwise to `fail`.
fn branch_to_success(
    builder: &mut Builder,
    ctx: &mut Ctx,
    cond: Operand,
    fail: BlockId,
    line: usize,
) -> Result<(), String> {
    let success = builder.block();
    let target = raise_target(builder, ctx);
    builder.terminate(Terminator::Branch {
        cond,
        then_block: success,
        else_block: fail,
        line,
        target,
    });
    builder.switch(success);
    Ok(())
}

/// The base, the indices and the enclosing path of a write target. `base` is
/// the collection being written; `parents` holds each enclosing element's
/// collection and index, innermost first, so the new copy can be lifted back
/// through them after the write.
fn index_path(
    builder: &mut Builder,
    ctx: &mut Ctx,
    target: &HirExpr,
    indices: &[HirExpr],
    line: usize,
) -> Result<(Operand, Vec<Operand>, Vec<(Operand, Vec<Operand>)>), String> {
    // The target's own index levels, outermost first: each entry is the
    // collection expression of that level and its keys.
    let mut levels = Vec::new();
    let mut node = target;
    while let HirExpr::Index(parent, parent_indices) = node {
        levels.push((parent.as_ref(), parent_indices.as_slice()));
        node = parent;
    }
    // Evaluate the innermost collection, then each level's keys, reading every
    // enclosing element once. The same operands are kept for the lift back out,
    // so a side effect in an index (a call, say) happens exactly once.
    let mut collection = operand(builder, ctx, node, line)?;
    let mut parents = Vec::with_capacity(levels.len());
    for (_, level_keys) in levels.iter().rev() {
        let keys = operands(builder, ctx, level_keys, line)?;
        let element = builder.temp();
        builder.emit(MirInst::Index {
            dest: element,
            base: collection.clone(),
            indices: keys.clone(),
            line,
        });
        // Reading the element that holds the inner collection can itself fail
        // (`E049`/`E053`), which the interpreter's `set_index` reaches first.
        let target_block = raise_target(builder, ctx);
        builder.emit(MirInst::CheckError { target: target_block });
        parents.push((collection, keys));
        collection = Operand::Temp(element);
    }
    // The parents were collected outermost first; the write goes innermost
    // first, lifting each updated copy through its parent.
    parents.reverse();
    let keys = operands(builder, ctx, indices, line)?;
    Ok((collection, keys, parents))
}

/// Write `value` at `keys` into `base`, then lift the new copy through every
/// enclosing element (`parents`, innermost first). Each descriptor is copied,
/// never shared, which is the interpreter's value semantics: two bindings of
/// one collection keep their own contents.
fn write_through(
    builder: &mut Builder,
    ctx: &mut Ctx,
    mut base: Operand,
    mut keys: Vec<Operand>,
    mut value: Operand,
    parents: Vec<(Operand, Vec<Operand>)>,
    line: usize,
) -> Result<(), String> {
    for (parent, parent_keys) in parents {
        builder.emit(MirInst::StoreIndex {
            base: base.clone(),
            indices: keys,
            value,
            line,
        });
        let target_block = raise_target(builder, ctx);
        builder.emit(MirInst::CheckError { target: target_block });
        value = base;
        base = parent;
        keys = parent_keys;
    }
    builder.emit(MirInst::StoreIndex {
        base,
        indices: keys,
        value,
        line,
    });
    let target_block = raise_target(builder, ctx);
    builder.emit(MirInst::CheckError { target: target_block });
    Ok(())
}

/// The statement a write to a `pin` binding lowers to: the interpreter's
/// `E104` sentence, raised where the write is.
fn pin_write(name: &str, line: usize) -> HirStmt {
    HirStmt::PinWrite {
        message: crate::value::eng_const_reassign_err(name, line),
        line,
    }
}

fn stmts(builder: &mut Builder, ctx: &mut Ctx, list: &[HirStmt]) -> Result<(), String> {
    for stmt in list {
        statement(builder, ctx, stmt)?;
    }
    Ok(())
}

/// How a jump out of a `finally` ends once the bodies have run.
enum Leave {
    Goto(BlockId),
    Return(Option<Operand>),
}

/// Emit the `finally` bodies a jump has to run before it leaves, innermost
/// first, then make the jump. `target_depth` is the `finally` depth the
/// destination sits at: the bodies from there outwards run, and the ones
/// inside it do not. A body is lowered again per path, so a `return` inside
/// the try does not skip the `finally` and its side effects happen once per
/// path that runs it.
fn leave_through(
    builder: &mut Builder,
    ctx: &mut Ctx,
    target_depth: usize,
    finish: Leave,
) -> Result<(), String> {
    let chain = std::mem::take(&mut ctx.finallys);
    let mut result = Ok(());
    for (index, body) in chain.iter().enumerate().rev() {
        if index < target_depth {
            break;
        }
        // While this body runs, the bodies outside it are still pending: a
        // jump out of it has to run them too.
        ctx.finallys = chain[..index].to_vec();
        result = stmts(builder, ctx, body);
        if result.is_err() {
            break;
        }
    }
    ctx.finallys = chain;
    result?;
    builder.terminate(match finish {
        Leave::Goto(block) => Terminator::Goto(block),
        Leave::Return(value) => Terminator::Return(value),
    });
    Ok(())
}

fn statement(builder: &mut Builder, ctx: &mut Ctx, stmt: &HirStmt) -> Result<(), String> {
    match stmt {
        // `x :int = input(...)`: the runtime answers text, and the compiler
        // does not parse a number or a bool out of it yet, so this is refused
        // by name instead of failing later with a confusing kind clash.
        HirStmt::Store {
            ty: Some(Type::Int | Type::Float | Type::Bool),
            op: None,
            value: HirExpr::Call(name, _),
            ..
        } if name == "input" => {
            return Err(crate::shared::errors::native_unsupported(
                "console input converted to int, float or bool (declare the binding `str` and convert the text yourself)",
            ));
        }
        HirStmt::Store {
            var,
            op,
            value,
            line,
            ..
        } => {
            let value = operand(builder, ctx, value, *line)?;
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: *op,
                value,
                line: *line,
                target,
            });
        }
        HirStmt::DeclCheck {
            var,
            name,
            type_name,
            line,
        } => {
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::EngDeclCheck {
                var: *var,
                name: name.clone(),
                type_name: type_name.clone(),
                line: *line,
                target,
            });
        }
        HirStmt::SetIndex {
            target,
            indices,
            value,
            line,
        } => {
            let value = operand(builder, ctx, value, *line)?;
            let (base, keys, parents) = index_path(builder, ctx, target, indices, *line)?;
            write_through(builder, ctx, base, keys, value, parents, *line)?;
        }
        HirStmt::SetIndexOp {
            target,
            indices,
            op,
            amount,
            line,
        } => {
            // Evaluate the target and the indices once, read the element, then
            // apply the operator and write the answer back through the same
            // index, the way one `xs[i] += n` statement does.
            let (base, keys, parents) = index_path(builder, ctx, target, indices, *line)?;
            let current = builder.temp();
            builder.emit(MirInst::Index {
                dest: current,
                base: base.clone(),
                indices: keys.clone(),
                line: *line,
            });
            // A read out of range or a missing key is the interpreter's
            // `E049`/`E053`, raised before the write can happen.
            let target_block = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError {
                target: target_block,
            });
            let amount = operand(builder, ctx, amount, *line)?;
            let updated = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Binary {
                dest: updated,
                op: *op,
                lhs: Operand::Temp(current),
                rhs: amount,
                line: *line,
                target,
            });
            write_through(
                builder,
                ctx,
                base,
                keys,
                Operand::Temp(updated),
                parents,
                *line,
            )?;
        }
        HirStmt::Destructure { names, value, line } => {
            let value = operand(builder, ctx, value, *line)?;
            builder.emit(MirInst::Destructure {
                names: names.clone(),
                value,
                line: *line,
            });
        }
        HirStmt::NewObject { var, class, line } => {
            let dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::NewObject {
                dest,
                class: class.clone(),
            });
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: None,
                value: Operand::Temp(dest),
                line: *line,
                target,
            });
        }
        HirStmt::SetField {
            object,
            field,
            value,
            line,
        } => {
            let base = operand(builder, ctx, object, *line)?;
            let value = operand(builder, ctx, value, *line)?;
            builder.emit(MirInst::StoreField {
                base,
                field: field.clone(),
                value,
                line: *line,
            });
        }
        HirStmt::Print { value, line } => {
            let value = operand(builder, ctx, value, *line)?;
            builder.emit(MirInst::Print(value));
        }
        HirStmt::Eval { value, line } => {
            let value = operand(builder, ctx, value, *line)?;
            builder.emit(MirInst::Eval(value));
        }
        HirStmt::If { branches } => {
            let end = builder.block();
            for branch in branches {
                match &branch.cond {
                    Some(cond) => {
                        let body = builder.block();
                        let next = builder.block();
                        let cond = operand(builder, ctx, cond, branch.line)?;
                        let (then_block, else_block) = if branch.negate {
                            (next, body)
                        } else {
                            (body, next)
                        };
                        let target = raise_target(builder, ctx);
                        builder.terminate(Terminator::Branch {
                            cond,
                            then_block,
                            else_block,
                            line: branch.line,
                            target,
                        });
                        builder.switch(body);
                        stmts(builder, ctx, &branch.body)?;
                        builder.terminate(Terminator::Goto(end));
                        builder.switch(next);
                    }
                    None => {
                        stmts(builder, ctx, &branch.body)?;
                        builder.terminate(Terminator::Goto(end));
                    }
                }
            }
            if !builder.is_terminated() {
                builder.terminate(Terminator::Goto(end));
            }
            builder.switch(end);
        }
        HirStmt::Switch {
            subject,
            arms,
            line,
        } => {
            // `interp` evaluates the subject once, then each case expression in
            // written order until one is equal to it, and stops there; the
            // `default` arm runs only when none matched, wherever it is written.
            // A chain of comparisons reproduces that order exactly, including
            // the side effects of the case expressions that are reached.
            let subject = operand(builder, ctx, subject, *line)?;
            let subject = move_to_temp(builder, subject);
            let end = builder.block();
            let bodies: Vec<BlockId> = arms.iter().map(|_| builder.block()).collect();
            for (index, arm) in arms.iter().enumerate() {
                let Some(case) = &arm.case else { continue };
                let case = operand(builder, ctx, case, arm.line)?;
                let matched = builder.temp();
                let target = raise_target(builder, ctx);
                builder.emit(MirInst::Compare {
                    dest: matched,
                    op: "==".to_string(),
                    lhs: Operand::Temp(subject),
                    rhs: case,
                    line: arm.line,
                    target,
                });
                let next = builder.block();
                let target = raise_target(builder, ctx);
                builder.terminate(Terminator::Branch {
                    cond: Operand::Temp(matched),
                    then_block: bodies[index],
                    else_block: next,
                    line: arm.line,
                    target,
                });
                builder.switch(next);
            }
            match arms.iter().position(|arm| arm.case.is_none()) {
                Some(index) => builder.terminate(Terminator::Goto(bodies[index])),
                None => builder.terminate(Terminator::Goto(end)),
            }
            for (index, arm) in arms.iter().enumerate() {
                builder.switch(bodies[index]);
                // A `break` inside an arm stops the switch; a `continue` still
                // belongs to the loop the switch sits in.
                ctx.breaks.push((end, ctx.finallys.len(), None));
                stmts(builder, ctx, &arm.body)?;
                ctx.breaks.pop();
                builder.terminate(Terminator::Goto(end));
            }
            builder.switch(end);
        }
        HirStmt::Match {
            subject,
            arms,
            line,
        } => {
            let subject = operand(builder, ctx, subject, *line)?;
            let subject = Operand::Temp(move_to_temp(builder, subject));
            let end = builder.block();
            for arm in arms {
                let fail = builder.block();
                test_pattern(builder, ctx, &subject, &arm.pattern, fail, arm.line)?;
                if let Some(guard) = &arm.guard {
                    let cond = operand(builder, ctx, guard, arm.line)?;
                    let body_block = builder.block();
                    let target = raise_target(builder, ctx);
                    builder.terminate(Terminator::Branch {
                        cond,
                        then_block: body_block,
                        else_block: fail,
                        line: arm.line,
                        target,
                    });
                    builder.switch(body_block);
                }
                ctx.breaks.push((end, ctx.finallys.len(), None));
                stmts(builder, ctx, &arm.body)?;
                ctx.breaks.pop();
                builder.terminate(Terminator::Goto(end));
                builder.switch(fail);
            }
            builder.terminate(Terminator::Goto(end));
            builder.switch(end);
        }
        HirStmt::While {
            cond,
            negate,
            body,
            step,
            line,
        } => {
            let head = builder.block();
            let body_block = builder.block();
            let step_block = if step.is_some() {
                builder.block()
            } else {
                head
            };
            let end = builder.block();
            builder.terminate(Terminator::Goto(head));
            builder.switch(head);
            let cond = operand(builder, ctx, cond, *line)?;
            let (then_block, else_block) = if *negate {
                (end, body_block)
            } else {
                (body_block, end)
            };
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Branch {
                cond,
                then_block,
                else_block,
                line: *line,
                target,
            });
            builder.switch(body_block);
            ctx.loops.push((end, step_block, ctx.finallys.len()));
            ctx.breaks.push((end, ctx.finallys.len(), None));
            stmts(builder, ctx, body)?;
            ctx.breaks.pop();
            ctx.loops.pop();
            builder.terminate(Terminator::Goto(step_block));
            if let Some(step) = step {
                builder.switch(step_block);
                statement(builder, ctx, step)?;
                builder.terminate(Terminator::Goto(head));
            }
            builder.switch(end);
        }
        HirStmt::Loop { body, .. } => {
            let body_block = builder.block();
            let end = builder.block();
            builder.terminate(Terminator::Goto(body_block));
            builder.switch(body_block);
            ctx.loops.push((end, body_block, ctx.finallys.len()));
            ctx.breaks.push((end, ctx.finallys.len(), None));
            stmts(builder, ctx, body)?;
            ctx.breaks.pop();
            ctx.loops.pop();
            builder.terminate(Terminator::Goto(body_block));
            builder.switch(end);
        }
        // A loop whose value is what its `break <value>` carries. The binding
        // was seeded before the loop, so a body that never breaks leaves the
        // default in place, exactly as a declaration's default does.
        HirStmt::LoopValue { var, body, .. } => {
            let body_block = builder.block();
            let end = builder.block();
            builder.terminate(Terminator::Goto(body_block));
            builder.switch(body_block);
            ctx.loops.push((end, body_block, ctx.finallys.len()));
            ctx.breaks.push((end, ctx.finallys.len(), Some(*var)));
            stmts(builder, ctx, body)?;
            ctx.breaks.pop();
            ctx.loops.pop();
            builder.terminate(Terminator::Goto(body_block));
            builder.switch(end);
        }
        HirStmt::ForRange {
            var,
            start,
            end,
            step,
            op,
            body,
            line,
            value_var,
        } => {
            let start = operand(builder, ctx, start, *line)?;
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: None,
                value: start,
                line: *line,
                target,
            });
            // `interp` evaluates the bound and the step once, before the loop.
            let end = operand(builder, ctx, end, *line)?;
            let step = operand(builder, ctx, step, *line)?;
            let head = builder.block();
            let body_block = builder.block();
            let next = builder.block();
            let exit = builder.block();
            builder.terminate(Terminator::Goto(head));
            builder.switch(head);
            let dest = builder.temp();
            let comparison = if matches!(op, '+' | '*') { "<" } else { ">" };
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest,
                op: comparison.to_string(),
                lhs: Operand::Var(*var),
                rhs: end,
                line: *line,
                target,
            });
            builder.terminate(Terminator::Branch {
                cond: Operand::Temp(dest),
                then_block: body_block,
                else_block: exit,
                line: *line,
                target,
            });
            builder.switch(body_block);
            ctx.loops.push((exit, next, ctx.finallys.len()));
            ctx.breaks.push((exit, ctx.finallys.len(), *value_var));
            stmts(builder, ctx, body)?;
            ctx.breaks.pop();
            ctx.loops.pop();
            builder.terminate(Terminator::Goto(next));
            builder.switch(next);
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: Some(*op),
                value: step,
                line: *line,
                target,
            });
            builder.terminate(Terminator::Goto(head));
            builder.switch(exit);
        }
        HirStmt::ForEach {
            var,
            iter,
            body,
            line,
            value_var,
        } => {
            let source = operand(builder, ctx, iter, *line)?;
            let items = builder.temp();
            builder.emit(MirInst::Items {
                dest: items,
                value: source,
                line: *line,
            });
            // `items` can raise at run time (a settled object cannot be
            // iterated, `E045`); unwind to the nearest handler when it does.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            let index = builder.temp();
            builder.emit(MirInst::Move {
                dest: index,
                value: Operand::Const(Const::Int(0)),
            });
            let head = builder.block();
            let body_block = builder.block();
            let next = builder.block();
            let exit = builder.block();
            builder.terminate(Terminator::Goto(head));
            builder.switch(head);
            let length = builder.temp();
            builder.emit(MirInst::Len {
                dest: length,
                value: Operand::Temp(items),
            });
            let dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest,
                op: "<".to_string(),
                lhs: Operand::Temp(index),
                rhs: Operand::Temp(length),
                line: *line,
                target,
            });
            builder.terminate(Terminator::Branch {
                cond: Operand::Temp(dest),
                then_block: body_block,
                else_block: exit,
                line: *line,
                target,
            });
            builder.switch(body_block);
            let item = builder.temp();
            builder.emit(MirInst::Index {
                dest: item,
                base: Operand::Temp(items),
                indices: vec![Operand::Temp(index)],
                line: *line,
            });
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::StoreVar {
                var: *var,
                op: None,
                value: Operand::Temp(item),
                line: *line,
                target,
            });
            ctx.loops.push((exit, next, ctx.finallys.len()));
            ctx.breaks.push((exit, ctx.finallys.len(), *value_var));
            stmts(builder, ctx, body)?;
            ctx.breaks.pop();
            ctx.loops.pop();
            builder.terminate(Terminator::Goto(next));
            builder.switch(next);
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Binary {
                dest: index,
                op: '+',
                lhs: Operand::Temp(index),
                rhs: Operand::Const(Const::Int(1)),
                // A loop counter is always an int, so this never fails; the
                // line and the target are only what an error would quote.
                line: 0,
                target,
            });
            builder.terminate(Terminator::Goto(head));
            builder.switch(exit);
        }
        HirStmt::Return { value, line } => {
            let value = match value {
                Some(value) => Some(operand(builder, ctx, value, *line)?),
                None => None,
            };
            leave_through(builder, ctx, 0, Leave::Return(value))?;
        }
        HirStmt::Break { value, line } => match ctx.breaks.last().copied() {
            Some((exit, depth, value_var)) => {
                // A `break <value>` in a loop-as-value stores its value in the
                // loop's binding; in a plain loop or a switch the value is
                // evaluated for its side effects and dropped.
                if let Some(value) = value {
                    let value = operand(builder, ctx, value, *line)?;
                    if let Some(var) = value_var {
                        let target = raise_target(builder, ctx);
                        builder.emit(MirInst::StoreVar {
                            var,
                            op: None,
                            value,
                            line: *line,
                            target,
                        });
                    }
                }
                // A loop entered outside a `finally` still has to run it.
                leave_through(builder, ctx, depth, Leave::Goto(exit))?;
            }
            None => return Err(unsupported(*line, "a break outside a loop")),
        },
        HirStmt::Continue { line } => match ctx.loops.last() {
            Some((_, next, depth)) => {
                leave_through(builder, ctx, *depth, Leave::Goto(*next))?
            }
            None => return Err(unsupported(*line, "a continue outside a loop")),
        },
        HirStmt::Raise {
            identity,
            value,
            line,
        } => {
            if ctx.finallys.len() > 0 {
                // The finally body still runs: the handler the raise jumps to
                // is the dispatch block, which runs it on every path.
            }
            let value = operand(builder, ctx, value, *line)?;
            builder.emit(MirInst::SetError {
                identity: identity.clone(),
                prefix: crate::shared::errors::raised_prefix(*line, identity),
                value,
            });
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Goto(target));
        }
        HirStmt::TryCatch {
            try_body,
            catch_err,
            catch_var,
            catch_body,
            finally_body,
            line,
        } => {
            let dispatch = builder.block();
            let catch_block = builder.block();
            let finally_caught = builder.block();
            let no_match = builder.block();
            let finally_ok = builder.block();
            let after = builder.block();
            let caught = catch_err.is_some() && catch_body.is_some();

            ctx.handlers.push(dispatch);
            if let Some(finally) = finally_body {
                ctx.finallys.push(finally.clone());
            }
            stmts(builder, ctx, try_body)?;
            if finally_body.is_some() {
                ctx.finallys.pop();
            }
            ctx.handlers.pop();
            builder.terminate(Terminator::Goto(finally_ok));

            // The body finished without a raise: `finally`, then on.
            builder.switch(finally_ok);
            if let Some(finally) = finally_body {
                stmts(builder, ctx, finally)?;
            }
            builder.terminate(Terminator::Goto(after));

            // A raise arrived: run the clause's filter.
            builder.switch(dispatch);
            if caught {
                let name = catch_err.as_deref().unwrap_or("E");
                if name == "E" {
                    builder.terminate(Terminator::Goto(catch_block));
                } else {
                    let dest = builder.temp();
                    builder.emit(MirInst::ErrorMatches {
                        dest,
                        identity: name.to_string(),
                    });
                    let target = raise_target(builder, ctx);
                    builder.terminate(Terminator::Branch {
                        cond: Operand::Temp(dest),
                        then_block: catch_block,
                        else_block: no_match,
                        line: 0,
                        target,
                    });
                }
            } else {
                builder.terminate(Terminator::Goto(no_match));
            }

            builder.switch(catch_block);
            if let Some(var) = catch_var {
                builder.emit(MirInst::BindError { var: *var });
            }
            builder.emit(MirInst::ClearError);
            if let Some(body) = catch_body {
                stmts(builder, ctx, body)?;
            }
            builder.terminate(Terminator::Goto(finally_caught));

            builder.switch(finally_caught);
            if let Some(finally) = finally_body {
                stmts(builder, ctx, finally)?;
            }
            builder.terminate(Terminator::Goto(after));

            // Not this clause's raise: `finally` runs, then it keeps going to
            // the enclosing handler (or out of the function).
            builder.switch(no_match);
            if let Some(finally) = finally_body {
                stmts(builder, ctx, finally)?;
            }
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Goto(target));

            builder.switch(after);
            let _ = line;
        }
        // The libraries the native backend compiles are pure computation, so
        // an import of one has no run-time effect and needs no loader. One it
        // does not compile is refused here, so a build never silently drops a
        // library's side effects.
        HirStmt::Import { libs, line } => {
            for (name, _) in libs {
                if crate::stdlib::native_library(name).is_none()
                    && !ctx.script_libraries.iter().any(|lib| lib == name)
                {
                    return Err(unsupported(
                        *line,
                        &format!("a library import of \"{name}\""),
                    ));
                }
            }
        }
        // A write to a `pin` binding: the sentence is already written, and the
        // runtime raises it so a clause for `E104` catches it like any other
        // run-time error.
        HirStmt::PinWrite { message, line } => {
            builder.emit(MirInst::Panic {
                identity: "E104".to_string(),
                message: message.clone(),
            });
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Goto(target));
        }
        // A `pin` declaration that redeclares an existing name: the sentence
        // is already written and the runtime raises it as `E105`.
        HirStmt::PinRedeclare { message, line } => {
            let _ = line;
            builder.emit(MirInst::Panic {
                identity: "E105".to_string(),
                message: message.clone(),
            });
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Goto(target));
        }
        HirStmt::Panic {
            identity,
            message,
            line,
        } => {
            let _ = line;
            builder.emit(MirInst::Panic {
                identity: identity.clone(),
                message: message.clone(),
            });
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Goto(target));
        }
        HirStmt::Opaque { what, line } => return Err(unsupported(*line, what)),
    }
    Ok(())
}

fn operands(
    builder: &mut Builder,
    ctx: &mut Ctx,
    list: &[HirExpr],
    line: usize,
) -> Result<Vec<Operand>, String> {
    let mut out = Vec::with_capacity(list.len());
    for expr in list {
        out.push(operand(builder, ctx, expr, line)?);
    }
    Ok(out)
}

/// Flatten one HIR expression into instructions, returning the operand that
/// holds its value. A `?:` or a short-circuit side opens blocks, so after this
/// returns the builder's current block is the join block.
fn operand(
    builder: &mut Builder,
    ctx: &mut Ctx,
    expr: &HirExpr,
    line: usize,
) -> Result<Operand, String> {
    if let HirExpr::ForLoop { stmt, value, .. } = expr {
        statement(builder, ctx, stmt)?;
        return Ok(Operand::Var(*value));
    }
    if let HirExpr::Loop { var, body, .. } = expr {
        let body_block = builder.block();
        let end = builder.block();
        builder.terminate(Terminator::Goto(body_block));
        builder.switch(body_block);
        ctx.loops.push((end, body_block, ctx.finallys.len()));
        ctx.breaks.push((end, ctx.finallys.len(), Some(*var)));
        stmts(builder, ctx, body)?;
        ctx.breaks.pop();
        ctx.loops.pop();
        builder.terminate(Terminator::Goto(body_block));
        builder.switch(end);
        return Ok(Operand::Var(*var));
    }
    Ok(match expr {
        HirExpr::Int(value) => Operand::Const(Const::Int(*value)),
        HirExpr::Float(value) => Operand::Const(Const::Float(*value)),
        HirExpr::Str(text) => Operand::Const(Const::Str(text.clone())),
        HirExpr::Bool(value) => Operand::Const(Const::Bool(*value)),
        HirExpr::Null => Operand::Const(Const::Null),
        HirExpr::Loop { .. } => unreachable!("handled above"),
        HirExpr::ForLoop { .. } => unreachable!("handled above"),
        HirExpr::Var(var) => Operand::Var(*var),
        HirExpr::Name(name) => Operand::Name(name.clone()),
        HirExpr::BadNum(text) => {
            return Err(unsupported(line, &format!("the number \"{}\"", text)))
        }
        HirExpr::Binary(op, left, right, op_line) => {
            let lhs = operand(builder, ctx, left, line)?;
            let rhs = operand(builder, ctx, right, line)?;
            // A division or a remainder checks its divisor first, the way the
            // interpreter does, so a zero divisor becomes the `E036`/`E037`
            // (or `E038`/`E039`) error that unwinds like a raise. The check is
            // unconditional: which code it reports depends on the operand
            // kinds, which the backend settles.
            if *op == '/' || *op == '%' {
                let target = raise_target(builder, ctx);
                builder.emit(MirInst::GuardZero {
                    lhs: lhs.clone(),
                    rhs: rhs.clone(),
                    op: *op,
                    line: *op_line,
                    target,
                });
            }
            let dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Binary {
                dest,
                op: *op,
                lhs,
                rhs,
                line: *op_line,
                target,
            });
            Operand::Temp(dest)
        }
        HirExpr::Compare(op, left, right) => {
            let lhs = operand(builder, ctx, left, line)?;
            let rhs = operand(builder, ctx, right, line)?;
            let dest = builder.temp();
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Compare {
                dest,
                op: op.clone(),
                lhs,
                rhs,
                line,
                target,
            });
            Operand::Temp(dest)
        }
        HirExpr::Logical(op, left, right) => {
            let lhs = operand(builder, ctx, left, line)?;
            let dest = builder.temp();
            let rhs_block = builder.block();
            let short_block = builder.block();
            let end = builder.block();
            let (then_block, else_block, short_value) = match op {
                LogicalOp::And => (rhs_block, short_block, Const::Bool(false)),
                LogicalOp::Or => (short_block, rhs_block, Const::Bool(true)),
            };
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Branch {
                cond: lhs,
                then_block,
                else_block,
                line,
                target,
            });
            builder.switch(rhs_block);
            let rhs = operand(builder, ctx, right, line)?;
            builder.emit(MirInst::Move { dest, value: rhs });
            builder.terminate(Terminator::Goto(end));
            builder.switch(short_block);
            builder.emit(MirInst::Move {
                dest,
                value: Operand::Const(short_value),
            });
            builder.terminate(Terminator::Goto(end));
            builder.switch(end);
            Operand::Temp(dest)
        }
        HirExpr::Not(value) => {
            let value = operand(builder, ctx, value, line)?;
            let dest = builder.temp();
            // Only a bool can be negated: any other value raises the value
            // model's `E043` at run time. The raise leaves through the
            // handler the terminator branch would use, or the function's
            // escape block.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Not {
                dest,
                value,
                line,
                target,
            });
            Operand::Temp(dest)
        }
        HirExpr::Neg(value) => {
            let value = operand(builder, ctx, value, line)?;
            let dest = builder.temp();
            // Only a number can be negated: any other value raises the value
            // model's `E040` at run time. The raise leaves through the
            // handler the terminator branch would use, or the function's
            // escape block.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Neg {
                dest,
                value,
                line,
                target,
            });
            Operand::Temp(dest)
        }
        HirExpr::List(items) => {
            let items = operands(builder, ctx, items, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::List { dest, items });
            Operand::Temp(dest)
        }
        HirExpr::Tuple(items) => {
            let items = operands(builder, ctx, items, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Tuple { dest, items });
            Operand::Temp(dest)
        }
        HirExpr::Set(items) => {
            let items = operands(builder, ctx, items, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Set { dest, items });
            Operand::Temp(dest)
        }
        HirExpr::Dict(pairs) => {
            let mut lowered = Vec::with_capacity(pairs.len());
            for (key, value) in pairs {
                let key = operand(builder, ctx, key, line)?;
                let value = operand(builder, ctx, value, line)?;
                lowered.push((key, value));
            }
            let dest = builder.temp();
            // A key that is not text raises `E185` at run time; the raise
            // leaves through the enclosing handler, or the escape block.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::Dict {
                dest,
                pairs: lowered,
                line,
                target,
            });
            Operand::Temp(dest)
        }
        HirExpr::Index(base, indices) => {
            let base = operand(builder, ctx, base, line)?;
            let indices = operands(builder, ctx, indices, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Index {
                dest,
                base,
                indices,
                line,
            });
            // An index can raise (out of range, missing key, or a base that
            // is not a collection, such as an object): unwind like a raise.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::Field(object, field, of_line) => {
            let base = operand(builder, ctx, object, *of_line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Field {
                dest,
                base,
                field: field.clone(),
                line: *of_line,
                missing: None,
            });
            // A missing field is `E082` and a read off a value that is not an
            // object is `E083`: both are raised by the object layer, so the
            // read is followed by the same pending-error check a call carries.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::SelfField {
            base,
            field,
            missing,
        } => {
            let base = operand(builder, ctx, base, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Field {
                dest,
                base,
                field: field.clone(),
                line,
                missing: Some(missing.clone()),
            });
            // A field that is not set yet raises `E059`, and a read off a
            // value that is not an object `E083`; both unwind like a raise.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::Call(name, args) => {
            let mut args = operands(builder, ctx, args, line)?;
            // A call that leaves a default off computes it first, in order, so
            // one default can read an earlier one; the call then passes every
            // argument, exactly as the interpreter's frame does.
            if let Some(info) = ctx.defaults.by_name.get(name).cloned() {
                fill_defaults(builder, ctx, &mut args, &info);
            }
            let dest = builder.temp();
            builder.emit(MirInst::Call {
                dest,
                name: name.clone(),
                args,
                line,
            });
            // A raise inside the callee left its error pending; this function
            // either handles it here or passes it on exactly as its own raise.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::CallValue(var, args) => {
            let callee = Operand::Var(*var);
            let mut args = operands(builder, ctx, args, line)?;
            // A binding whose routine this build knows (`f = greet;`) fills the
            // defaults that routine declares, exactly like a named call.
            let info = ctx
                .var_fn
                .get(var)
                .and_then(|index| ctx.defaults.by_index.get(index))
                .cloned();
            if let Some(info) = info {
                fill_defaults(builder, ctx, &mut args, &info);
            }
            let dest = builder.temp();
            builder.emit(MirInst::CallValue { dest, callee, args, line });
            // A call through a value may raise exactly where a named one does.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::EnumCtor {
            enum_name,
            variant,
            args,
        } => {
            let dest = builder.temp();
            builder.emit(MirInst::NewObject {
                dest,
                class: enum_name.clone(),
            });
            builder.emit(MirInst::StoreField {
                base: Operand::Temp(dest),
                field: "variant".to_string(),
                value: Operand::Const(Const::Str(variant.clone())),
                line,
            });
            for (index, arg) in args.iter().enumerate() {
                let value = operand(builder, ctx, arg, line)?;
                builder.emit(MirInst::StoreField {
                    base: Operand::Temp(dest),
                    field: format!("arg{}", index),
                    value,
                    line,
                });
            }
            Operand::Temp(dest)
        }
        HirExpr::LibCall {
            lib,
            func,
            args,
            line: call_line,
        } => {
            let args = operands(builder, ctx, args, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::LibCall {
                dest,
                lib: lib.clone(),
                func: func.clone(),
                args,
                line: *call_line,
            });
            // A library function can raise (`ကျပန်း ၏ ကိန်း` with a range that
            // is empty is `E064`), so the call is followed by the same check a
            // named one carries.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::Lambda(index) => Operand::Fn(index + 1),
        HirExpr::Match { subject, arms } => {
            let dest = builder.temp();
            let subject = operand(builder, ctx, subject, line)?;
            let subject = Operand::Temp(move_to_temp(builder, subject));
            let end = builder.block();
            for arm in arms {
                let fail = builder.block();
                test_pattern(builder, ctx, &subject, &arm.pattern, fail, arm.line)?;
                if let Some(guard) = &arm.guard {
                    let cond = operand(builder, ctx, guard, arm.line)?;
                    let body_block = builder.block();
                    let target = raise_target(builder, ctx);
                    builder.terminate(Terminator::Branch {
                        cond,
                        then_block: body_block,
                        else_block: fail,
                        line: arm.line,
                        target,
                    });
                    builder.switch(body_block);
                }
                let value = operand(builder, ctx, &arm.value, arm.line)?;
                builder.emit(MirInst::Move { dest, value });
                builder.terminate(Terminator::Goto(end));
                builder.switch(fail);
            }
            builder.emit(MirInst::Move {
                dest,
                value: Operand::Const(Const::Null),
            });
            builder.terminate(Terminator::Goto(end));
            builder.switch(end);
            Operand::Temp(dest)
        }
        HirExpr::Ternary(cond, then_value, else_value) => {
            let dest = builder.temp();
            let cond = operand(builder, ctx, cond, line)?;
            let then_block = builder.block();
            let else_block = builder.block();
            let end = builder.block();
            let target = raise_target(builder, ctx);
            builder.terminate(Terminator::Branch {
                cond,
                then_block,
                else_block,
                line,
                target,
            });
            builder.switch(then_block);
            let value = operand(builder, ctx, then_value, line)?;
            builder.emit(MirInst::Move { dest, value });
            builder.terminate(Terminator::Goto(end));
            builder.switch(else_block);
            let value = operand(builder, ctx, else_value, line)?;
            builder.emit(MirInst::Move { dest, value });
            builder.terminate(Terminator::Goto(end));
            builder.switch(end);
            Operand::Temp(dest)
        }
        HirExpr::Contains(haystack, needle) => {
            // The operator spelling of `contains(<haystack>, <needle>)`.
            let haystack = operand(builder, ctx, haystack, line)?;
            let needle = operand(builder, ctx, needle, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::Call {
                dest,
                name: "contains".to_string(),
                args: vec![haystack, needle],
                line,
            });
            Operand::Temp(dest)
        }
        HirExpr::IsType { value, ty } => {
            let value = operand(builder, ctx, value, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::IsType {
                dest,
                value,
                ty: ty.clone(),
            });
            Operand::Temp(dest)
        }
        HirExpr::IsNumber(value) => {
            let value = operand(builder, ctx, value, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::IsNumber { dest, value });
            Operand::Temp(dest)
        }
        HirExpr::ToStr(value) => {
            let value = operand(builder, ctx, value, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::ToStr { dest, value });
            Operand::Temp(dest)
        }
        HirExpr::Panic { identity, message } => {
            let dest = builder.temp();
            builder.emit(MirInst::Panic {
                identity: identity.clone(),
                message: message.clone(),
            });
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            builder.emit(MirInst::Move {
                dest,
                value: Operand::Const(Const::Null),
            });
            Operand::Temp(dest)
        }
        HirExpr::LibFnRef { lib, func } => {
            return Err(unsupported(
                line,
                &format!("the function value \"{}.{}\"", lib, func),
            ))
        }
        HirExpr::HttpGet { lib, url } => {
            // A URL written as a constant is read here; any other value is
            // read where the request is sent (`rt_http_url_get`).
            let value = operand(builder, ctx, url, line)?;
            let dest = builder.temp();
            builder.emit(MirInst::HttpGet {
                dest,
                lib: lib.clone(),
                url: value,
                line,
            });
            // A request nothing answers is the interpreter's `E080`, so the
            // request is followed by the same pending-error check a call
            // carries.
            let target = raise_target(builder, ctx);
            builder.emit(MirInst::CheckError { target });
            Operand::Temp(dest)
        }
        HirExpr::Opaque(what) => return Err(unsupported(line, what)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(source: &str) -> HirProgram {
        let tokens = crate::frontend::lexer::lex(source).expect("lex");
        let stmts = crate::frontend::parser::parse(&tokens).expect("parse");
        hir(&stmts)
    }

    #[test]
    fn a_name_becomes_a_binding() {
        let program = program("x သည် 1 ဖြစ်၏။\nx ကို ဖော်ပြပါ။");
        assert_eq!(program.symbols.len(), 1);
        let symbol = program.symbols.iter().next().expect("one symbol");
        assert_eq!(symbol.name, "x");
        match &program.main.body[1] {
            HirStmt::Print {
                value: HirExpr::Var(var),
                ..
            } => assert_eq!(*var, symbol.id),
            other => panic!("expected a print of a binding, got {:?}", other),
        }
    }

    #[test]
    fn an_unknown_name_stays_dynamic() {
        let program = program("y သည် some_name ဖြစ်၏။");
        assert!(program
            .unresolved
            .iter()
            .any(|name| name.name == "some_name"));
    }

    #[test]
    fn a_range_loop_is_a_counted_loop() {
        let program = program("i သည် 0, 3 ထဲမှ တစ်ခုစီ 1 တိုးခြင်းဖြင့်\n    i ကို ဖော်ပြပါ။\nပြီး။");
        assert!(matches!(program.main.body[0], HirStmt::ForRange { .. }));
    }

    #[test]
    fn a_lambda_gets_its_own_frame_and_capture() {
        let program = program("n သည် 2 ဖြစ်၏။\nf သည် fn(x) { x * n } ဖြစ်၏။");
        assert_eq!(program.functions.len(), 1);
        let lambda = &program.functions[0];
        assert_eq!(lambda.params.len(), 1);
        assert_eq!(lambda.captures.len(), 1);
    }

    #[test]
    fn mir_builds_blocks_for_an_if() {
        let program = program("x သည် 1 ဖြစ်၏။\nအကယ်၍ (x == 1) ဖြစ်လျှင်\n    \"one\" ကို ဖော်ပြပါ။\nပြီး။");
        let mir = mir(&program).expect("lower to mir");
        assert!(mir.functions[0].blocks.len() >= 3);
        assert!(mir.functions[0]
            .blocks
            .iter()
            .any(|block| matches!(block.term, Some(Terminator::Branch { .. }))));
    }

    #[test]
    fn mir_lowers_a_switch_to_one_comparison_per_case() {
        let program = program(
            "x သည် 2 ဖြစ်၏။\nswitch (x) {\n    default: print(\"other\");\n    case 1: print(\"one\");\n    case 2: print(\"two\");\n}\n",
        );
        let mir = mir(&program).expect("lower to mir");
        let blocks = &mir.functions[0].blocks;
        // One branch per `case`; the default arm is reached after all of them.
        let branches = blocks
            .iter()
            .filter(|block| matches!(block.term, Some(Terminator::Branch { .. })))
            .count();
        assert_eq!(branches, 2);
        let comparisons = blocks
            .iter()
            .flat_map(|block| block.insts.iter())
            .filter(|inst| matches!(inst, MirInst::Compare { op, .. } if op == "=="))
            .count();
        assert_eq!(comparisons, 2);
    }

    #[test]
    fn a_break_inside_a_switch_needs_no_loop() {
        let program = program("switch (1) {\n    case 1: break;\n}\n");
        assert!(mir(&program).is_ok());
    }

    #[test]
    fn a_division_guards_its_divisor() {
        let program = program("x သည် 10 / 2 ဖြစ်၏။\nx ကို ဖော်ပြပါ။");
        let mir = mir(&program).expect("a division lowers");
        let guard = mir.functions[0]
            .blocks
            .iter()
            .flat_map(|block| &block.insts)
            .find(|instruction| matches!(instruction, MirInst::GuardZero { .. }))
            .expect("the divisor is checked first");
        // No try in the program: the check goes to the function's escape block.
        let MirInst::GuardZero {
            op, line, target, ..
        } = guard
        else {
            unreachable!()
        };
        assert_eq!(*op, '/');
        assert_eq!(*line, 1);
        let escape = mir.functions[0]
            .blocks
            .iter()
            .find(|block| block.id == *target)
            .expect("the guard's target exists");
        assert!(matches!(
            escape.term,
            Some(Terminator::ReportError) | Some(Terminator::Propagate)
        ));
    }

    #[test]
    fn an_interpolated_literal_becomes_a_str_chain() {
        let program = program("x သည် 2.5 ဖြစ်၏။\n\"v {x}!\" ကို ဖော်ပြပါ။");
        let HirStmt::Print { value, .. } = &program.main.body[1] else {
            panic!("expected a print, got {:?}", &program.main.body[1]);
        };
        // `("v " + str(x)) + "!"`, left to right in source order.
        let HirExpr::Binary('+', head, tail, _) = value else {
            panic!("expected a concat, got {:?}", value);
        };
        assert!(matches!(&**tail, HirExpr::Str(text) if text == "!"));
        let HirExpr::Binary('+', lead, piece, _) = &**head else {
            panic!("expected the second concat, got {:?}", head);
        };
        assert!(matches!(&**lead, HirExpr::Str(text) if text == "v "));
        assert!(matches!(
            &**piece,
            HirExpr::ToStr(inner) if matches!(&**inner, HirExpr::Var(_))
        ));
    }

    #[test]
    fn an_escaped_brace_pair_stays_literal_text() {
        let program = program("\"\\{\\}\" ကို ဖော်ပြပါ။");
        let HirStmt::Print { value, .. } = &program.main.body[0] else {
            panic!("expected a print, got {:?}", &program.main.body[0]);
        };
        assert!(matches!(value, HirExpr::Str(text) if text == "{}"));
    }

    #[test]
    fn an_unclosed_placeholder_is_refused_by_name() {
        let program = program("\"oops {x\" ကို ဖော်ပြပါ။");
        let HirStmt::Print { value, .. } = &program.main.body[0] else {
            panic!("expected a print, got {:?}", &program.main.body[0]);
        };
        assert!(matches!(value, HirExpr::Opaque(what) if what.contains("unclosed")));
    }

    #[test]
    fn a_construct_outside_mir_is_refused() {
        // `1.2.3` is kept as text because the parser cannot make a number of
        // it, and MIR has no instruction for it yet.
        let program = program("1.2.3 ကို ဖော်ပြပါ။");
        let error = mir(&program).expect_err("a bad number is not in MIR yet");
        assert!(error.contains("E176"), "{}", error);
    }
}
