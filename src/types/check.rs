//! A first type checker for Akkhara.
//!
//! TS-1 recorded type annotations; this pass (TS-2) starts to use them.
//! Unannotated code keeps the dynamic type, so existing programs do not
//! change. Only code that carries an annotation is checked at build time.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::frontend::ast::{CondAtom, CondChain, Expr, ExprMatchArm, ForSource, IfBranch, LogicalOp, MatchArm, Pattern, Stmt, SwitchArm};
use crate::types::Type;

/// Check a parsed program and return every type error found.
pub(crate) fn check_program(stmts: &[Stmt]) -> Vec<String> {
    let mut checker = Checker::new();
    checker.collect(stmts);
    checker.check_block(stmts);
    checker.errors
}

/// Check a program and return a rewritten AST with each generic function
/// monomorphized per concrete instantiation. Specialized copies have concrete
/// parameter and return types and are appended after the program's own
/// statements; the original generic definitions are dropped.
pub(crate) fn check_and_monomorphize(stmts: &[Stmt]) -> (Vec<Stmt>, Vec<String>) {
    let mut checker = Checker::new();
    checker.collect(stmts);
    checker.check_block(stmts);
    let mut out = stmts.to_vec();
    out.extend(std::mem::take(&mut checker.specializations));
    let mut rewrites = std::mem::take(&mut checker.call_rewrites);
    rewrite_stmts(&mut out, &mut rewrites);
    (out, checker.errors)
}

#[derive(Clone)]
struct GenericFn {
    type_params: Vec<String>,
    params: Vec<String>,
    param_types: Vec<Option<Type>>,
    return_type: Option<Type>,
    defaults: Vec<Option<Expr>>,
    defaults_count: usize,
    body: Vec<Stmt>,
    line: usize,
}

struct Checker {
    scopes: Vec<HashMap<String, Type>>,
    functions: HashMap<String, (Vec<Option<Type>>, Option<Type>, usize)>,
    generic_functions: HashMap<String, GenericFn>,
    /// Declared enums: variant name to payload types, in declaration order.
    enums: HashMap<String, Vec<(String, Vec<Type>)>>,
    specialized_names: HashMap<String, String>,
    specializations: Vec<Stmt>,
    call_rewrites: HashMap<(String, usize), VecDeque<String>>,
    current_return: Option<Type>,
    errors: Vec<String>,
}

impl Checker {
    fn new() -> Self {
        Checker {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            generic_functions: HashMap::new(),
            enums: HashMap::new(),
            specialized_names: HashMap::new(),
            specializations: Vec::new(),
            call_rewrites: HashMap::new(),
            current_return: None,
            errors: Vec::new(),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn declare(&mut self, name: &str, ty: Type) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), ty);
        }
    }

    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return Some(ty.clone());
            }
        }
        None
    }

    fn collect(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::FuncDef {
                    name,
                    type_params,
                    params,
                    param_types,
                    return_type,
                    defaults,
                    body,
                    line,
                } => {
                    let defaults_count = defaults.iter().filter(|d| d.is_some()).count();
                    if type_params.is_empty() {
                        let resolved_params = param_types
                            .iter()
                            .map(|t| t.clone().map(|ty| resolve_type_params(&ty, type_params)))
                            .collect();
                        let resolved_ret = return_type
                            .clone()
                            .map(|ty| resolve_type_params(&ty, type_params));
                        self.functions.insert(
                            name.clone(),
                            (resolved_params, resolved_ret, defaults_count),
                        );
                    } else {
                        self.generic_functions.insert(
                            name.clone(),
                            GenericFn {
                                type_params: type_params.clone(),
                                params: params.clone(),
                                param_types: param_types.clone(),
                                return_type: return_type.clone(),
                                defaults: defaults.clone(),
                                defaults_count,
                                body: body.clone(),
                                line: *line,
                            },
                        );
                    }
                    self.collect(body);
                }
                Stmt::ClassDef {
                    name,
                    params,
                    param_types,
                    body,
                    ..
                } => {
                    if let (Some(_params), Some(types)) = (params, param_types) {
                        self.functions
                            .insert(name.clone(), (types.clone(), Some(Type::Named(name.clone())), 0));
                    }
                    // Methods defined inside a class are not free functions;
                    // registering them would clobber the constructor's arity.
                    self.collect_without_functions(body);
                }
                Stmt::EnumDef {
                    name, variants, ..
                } => {
                    self.enums.insert(
                        name.clone(),
                        variants
                            .iter()
                            .map(|variant| (variant.name.clone(), variant.payload.clone()))
                            .collect(),
                    );
                }
                Stmt::If { branches } => {
                    for branch in branches {
                        self.collect(&branch.body);
                    }
                }
                Stmt::While { body, .. } => self.collect(body),
                Stmt::ForLoop { body, .. } => self.collect(body),
                Stmt::TryCatch {
                    try_body,
                    catch_body,
                    finally_body,
                    ..
                } => {
                    self.collect(try_body);
                    if let Some(body) = catch_body {
                        self.collect(body);
                    }
                    if let Some(body) = finally_body {
                        self.collect(body);
                    }
                }
                Stmt::Switch { arms, .. } => {
                    for arm in arms {
                        self.collect(&arm.body);
                    }
                }
                Stmt::Match { arms, .. } => {
                    for arm in arms {
                        self.collect(&arm.body);
                    }
                }
                Stmt::EngLoop { body } => self.collect(body),
                Stmt::EngFor { init, step, body, .. } => {
                    self.collect(std::slice::from_ref(init.as_ref()));
                    self.collect(std::slice::from_ref(step.as_ref()));
                    self.collect(body);
                }
                Stmt::EngLoopAssign { body, .. } => self.collect(body),
                _ => {}
            }
        }
    }

    fn collect_without_functions(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::ClassDef {
                    name,
                    params,
                    param_types,
                    body,
                    ..
                } => {
                    if let (Some(_params), Some(types)) = (params, param_types) {
                        self.functions
                            .insert(name.clone(), (types.clone(), Some(Type::Named(name.clone())), 0));
                    }
                    self.collect_without_functions(body);
                }
                Stmt::If { branches } => {
                    for branch in branches {
                        self.collect_without_functions(&branch.body);
                    }
                }
                Stmt::While { body, .. } => self.collect_without_functions(body),
                Stmt::ForLoop { body, .. } => self.collect_without_functions(body),
                Stmt::TryCatch {
                    try_body,
                    catch_body,
                    finally_body,
                    ..
                } => {
                    self.collect_without_functions(try_body);
                    if let Some(body) = catch_body {
                        self.collect_without_functions(body);
                    }
                    if let Some(body) = finally_body {
                        self.collect_without_functions(body);
                    }
                }
                Stmt::Switch { arms, .. } => {
                    for arm in arms {
                        self.collect_without_functions(&arm.body);
                    }
                }
                Stmt::Match { arms, .. } => {
                    for arm in arms {
                        self.collect_without_functions(&arm.body);
                    }
                }
                Stmt::EngLoop { body } => self.collect_without_functions(body),
                Stmt::EngFor { init, step, body, .. } => {
                    self.collect_without_functions(std::slice::from_ref(init.as_ref()));
                    self.collect_without_functions(std::slice::from_ref(step.as_ref()));
                    self.collect_without_functions(body);
                }
                Stmt::EngLoopAssign { body, .. } => self.collect_without_functions(body),
                _ => {}
            }
        }
    }

    fn check_block(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::VarDecl {
                name,
                annotation,
                value,
                line,
            } => {
                let actual = self.infer_expr(value);
                if let Some(expected) = annotation {
                    self.check_collection_literal(expected, value, *line);
                    if !is_primitive(expected) && !compatible(expected, &actual) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                    self.declare(name.as_str(), expected.clone());
                } else {
                    self.declare(name.as_str(), actual);
                }
            }
            Stmt::EngDecl {
                name,
                ty,
                value,
                line,
                ..
            } => {
                let actual = self.infer_expr(value);
                self.check_collection_literal(ty, value, *line);
                if !is_primitive(ty) && !compatible(ty, &actual) {
                    self.errors.push(format!(
                        "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                        line
                    ));
                }
                self.declare(name.as_str(), ty.clone());
            }
            Stmt::EngInputAssign {
                name, ty, prompt, ..
            } => {
                self.infer_expr(prompt);
                self.declare(name, ty.clone());
            }
            Stmt::Destructure { pattern, value, line } => {
                let _ = self.infer_expr(value);
                let mut names = Vec::new();
                pattern.collect_names(&mut names);
                for name in names {
                    self.declare(name, Type::Dynamic);
                }
                let _ = line;
            }
            Stmt::FuncDef {
                type_params,
                params,
                param_types,
                return_type,
                defaults,
                body,
                ..
            } => {
                // A generic definition is checked only through its
                // instantiations; an uncalled one is not lowered at all.
                if type_params.is_empty() {
                    let resolved_param_types: Vec<Option<Type>> = param_types
                        .iter()
                        .map(|t| t.clone().map(|ty| resolve_type_params(&ty, type_params)))
                        .collect();
                    let resolved_return = return_type
                        .clone()
                        .map(|ty| resolve_type_params(&ty, type_params));
                    self.check_function_body(
                        params,
                        &resolved_param_types,
                        &resolved_return,
                        defaults,
                        body,
                    );
                }
            }
            Stmt::ClassDef {
                params,
                param_types,
                body,
                ..
            } => {
                self.push_scope();
                if let (Some(params), Some(types)) = (params, param_types) {
                    for (param, ty) in params.iter().zip(types.iter()) {
                        self.declare(param, ty.clone().unwrap_or(Type::Dynamic));
                    }
                }
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::If { branches } => {
                let mut previous: Option<(&CondChain, bool)> = None;
                for IfBranch {
                    cond,
                    negate,
                    body,
                    line: _,
                } in branches
                {
                    if let Some(cond) = cond {
                        self.check_cond(cond);
                    }
                    self.push_scope();
                    if let Some(cond) = cond {
                        self.apply_null_narrowing(cond, !*negate);
                    } else if let Some((prev, prev_negate)) = previous {
                        self.apply_null_narrowing(prev, prev_negate);
                    }
                    if let Some(cond) = cond {
                        previous = Some((cond, *negate));
                    }
                    self.check_block(body);
                    self.pop_scope();
                }
                // When a branch always leaves the function (return or raise),
                // the rest of the block only sees the branch condition false.
                let mut after: Vec<(&CondChain, bool)> = Vec::new();
                for branch in branches {
                    let Some(cond) = &branch.cond else {
                        break;
                    };
                    if body_diverges(&branch.body) {
                        after.push((cond, branch.negate));
                    } else {
                        break;
                    }
                }
                for (cond, negate) in after {
                    self.apply_null_narrowing(cond, negate);
                }
            }
            Stmt::While {
                cond,
                body,
                negate,
                ..
            } => {
                self.check_cond(cond);
                self.push_scope();
                self.apply_null_narrowing(cond, !*negate);
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::ForLoop {
                var_name,
                source,
                body,
                line: _,
            } => {
                self.push_scope();
                self.declare(var_name, Type::Dynamic);
                self.check_for_source(source);
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::Switch {
                subject, arms, line: _,
            } => {
                self.infer_expr(subject);
                for SwitchArm { case, body, .. } in arms {
                    if let Some(case) = case {
                        self.infer_expr(case);
                    }
                    self.push_scope();
                    self.check_block(body);
                    self.pop_scope();
                }
            }
            Stmt::Match {
                subject,
                arms,
                line,
            } => {
                let subject_ty = self.infer_expr(subject);
                for MatchArm {
                    pattern,
                    guard,
                    body,
                    line,
                } in arms
                {
                    self.push_scope();
                    self.bind_pattern(pattern, &subject_ty, *line);
                    if let Some(guard) = guard {
                        let guard_ty = self.infer_expr(guard);
                        if !matches!(guard_ty, Type::Bool | Type::Dynamic) {
                            self.errors.push(format!(
                                "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                                line
                            ));
                        }
                    }
                    self.check_block(body);
                    self.pop_scope();
                }
                if !self.match_patterns_exhaustive_stmt(arms, &subject_ty) {
                    self.errors.push(format!(
                        "E184 လိုင်း {} ၌ match အရေအတွက် မပြည့်စုံပါ။",
                        line
                    ));
                }
            }
            Stmt::TryCatch {
                try_body,
                catch_var,
                catch_body,
                finally_body,
                ..
            } => {
                self.push_scope();
                self.check_block(try_body);
                self.pop_scope();
                let catch_type = match &self.current_return {
                    Some(Type::Result(_, error)) => (**error).clone(),
                    _ => Type::Str,
                };
                if let Some(body) = catch_body {
                    self.push_scope();
                    if let Some(var) = catch_var {
                        self.declare(var, catch_type);
                    }
                    self.check_block(body);
                    self.pop_scope();
                }
                if let Some(body) = finally_body {
                    self.push_scope();
                    self.check_block(body);
                    self.pop_scope();
                }
            }
            Stmt::EngLoop { body } => {
                self.push_scope();
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::EngFor {
                init,
                cond,
                step,
                body,
                ..
            } => {
                self.push_scope();
                self.check_stmt(init);
                self.check_cond(cond);
                self.check_stmt(step);
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::EngLoopAssign { name, ty, body, .. } => {
                self.push_scope();
                if let Some(ty) = ty {
                    self.declare(name, ty.clone());
                } else {
                    self.declare(name, Type::Dynamic);
                }
                self.check_block(body);
                self.pop_scope();
            }
            Stmt::EngAssign { name, value, line } => {
                let actual = self.infer_expr(value);
                if let Some(expected) = self.lookup(name.as_str()) {
                    self.check_collection_literal(&expected, value, *line);
                    if !is_primitive(&expected) && !expected_matches_dynamic(expected.clone()) && !compatible(&expected, &actual) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                }
            }
            Stmt::EngMathAssign { name, amount, line, op: _ } => {
                self.infer_expr(amount);
                let _ = (name, line);
            }
            Stmt::MathAssign {
                target,
                amount,
                line,
                ..
            } => {
                self.infer_expr(target);
                self.infer_expr(amount);
                let _ = line;
            }
            Stmt::IndexAssign { target, value, .. } => {
                self.infer_expr(target);
                self.infer_expr(value);
            }
            Stmt::SelfFieldSet { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::Print { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::EngPrint { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::InputNoAssign { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::Raise { value, line, .. } => {
                let actual = self.infer_expr(value);
                if let Some(Type::Result(_, error)) = &self.current_return {
                    if !matches!(error.as_ref(), Type::Dynamic) && !compatible(error, &actual) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                }
            }
            Stmt::EngReturn { value, line } => {
                if let Some(value) = value {
                    let actual = self.infer_expr(value);
                    if let Some(expected) = &self.current_return {
                        if !return_matches(expected, &actual) {
                            self.errors.push(format!(
                                "E183 လိုင်း {} ၌ return အမျိုးအစား မကိုက်ညီပါ။",
                                line
                            ));
                        }
                    }
                } else {
                    let _ = line;
                }
            }
            Stmt::ExprStmt { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::EngExprCall { name, args, line } => {
                self.check_function_call(name, args, *line);
            }
            Stmt::FuncCall { name, args, line } => {
                self.check_function_call(name, args, *line);
            }
            Stmt::FuncCallAssign {
                name,
                fn_name,
                args,
                line,
            } => {
                let ty = self.check_function_call(fn_name, args, *line);
                self.declare(name.as_str(), ty);
            }
            Stmt::LibCall { args, .. } => {
                for arg in args {
                    self.infer_expr(arg);
                }
            }
            Stmt::LibCallAssign { args, .. } => {
                for arg in args {
                    self.infer_expr(arg);
                }
            }
            Stmt::HttpSend { url, data, .. } => {
                self.infer_expr(url);
                self.infer_expr(data);
            }
            Stmt::Wait { amount, .. } => {
                self.infer_expr(amount);
            }
            Stmt::RandomDecl { min, max, .. } => {
                self.infer_expr(min);
                self.infer_expr(max);
            }
            Stmt::InputAssign { value, .. } => {
                self.infer_expr(value);
            }
            Stmt::EngBreak { value, .. } => {
                if let Some(value) = value {
                    self.infer_expr(value);
                }
            }
            _ => {}
        }
    }

    fn push_arg_error(&mut self, expected: &Type, actual: &Type, line: usize) {
        if is_nullable(actual) && !is_nullable(expected) && !matches!(expected, Type::Dynamic) {
            self.errors.push(format!(
                "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                line
            ));
        } else {
            self.errors.push(format!(
                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                line
            ));
        }
    }

    fn check_function_call(&mut self, name: &str, args: &[Expr], line: usize) -> Type {
        if let Some(generic) = self.generic_functions.get(name).cloned() {
            return self.check_generic_call(name, &generic, args, line);
        }
        if let Some((param_types, ret, defaults_count)) = self.functions.get(name).cloned() {
            let has_annotation = param_types.iter().any(|p| p.is_some());
            if has_annotation {
                let min_args = param_types.len().saturating_sub(defaults_count);
                if args.len() < min_args || args.len() > param_types.len() {
                    self.errors.push(format!(
                        "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                        line
                    ));
                }
                for (arg, param_type) in args.iter().zip(param_types.iter()) {
                    let actual = self.infer_expr(arg);
                    if let Some(expected) = param_type {
                        if !compatible(expected, &actual) {
                            self.push_arg_error(expected, &actual, line);
                        }
                    }
                }
                for arg in args.iter().skip(param_types.len()) {
                    self.infer_expr(arg);
                }
            } else {
                for arg in args {
                    self.infer_expr(arg);
                }
            }
            ret.unwrap_or(Type::Dynamic)
        } else if let Some((param_types, ret, defaults_count)) = builtin_signature(name) {
            let min_args = param_types.len().saturating_sub(defaults_count);
            if args.len() < min_args || args.len() > param_types.len() {
                self.errors.push(format!(
                    "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                    line
                ));
            }
            for (arg, param_type) in args.iter().zip(param_types.iter()) {
                let actual = self.infer_expr(arg);
                if let Some(expected) = param_type {
                    if !compatible(expected, &actual) {
                        self.push_arg_error(expected, &actual, line);
                    }
                }
            }
            for arg in args.iter().skip(param_types.len()) {
                self.infer_expr(arg);
            }
            ret.unwrap_or_else(|| builtin_return_type(name))
        } else {
            for arg in args {
                self.infer_expr(arg);
            }
            Type::Dynamic
        }
    }

    /// Monomorphize a generic function call: bind each type parameter from
    /// the argument types, check the arguments against the substituted
    /// parameter types, and check the function body once per concrete
    /// instantiation. The replacement is the substituted return type.
    fn check_generic_call(
        &mut self,
        name: &str,
        generic: &GenericFn,
        args: &[Expr],
        line: usize,
    ) -> Type {
        let arg_types: Vec<Type> = args.iter().map(|arg| self.infer_expr(arg)).collect();
        let min_args = generic.param_types.len().saturating_sub(generic.defaults_count);
        if args.len() < min_args || args.len() > generic.param_types.len() {
            self.errors.push(format!(
                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                line
            ));
        }
        let mut subst: HashMap<String, Type> = HashMap::new();
        for (param_type, actual) in generic.param_types.iter().zip(arg_types.iter()) {
            if let Some(pattern) = param_type {
                unify_type(pattern, actual, &generic.type_params, &mut subst);
            }
        }
        for param in &generic.type_params {
            subst.entry(param.clone()).or_insert(Type::Dynamic);
        }
        let inst_params: Vec<Option<Type>> = generic
            .param_types
            .iter()
            .map(|t| t.as_ref().map(|ty| substitute_type_params(ty, &subst)))
            .collect();
        let inst_return = generic
            .return_type
            .as_ref()
            .map(|ty| substitute_type_params(ty, &subst));
        for (expected, actual) in inst_params.iter().zip(arg_types.iter()) {
            if let Some(expected) = expected {
                if !compatible(expected, actual) {
                    self.push_arg_error(expected, actual, line);
                }
            }
        }
        // One body check and one specialized function per concrete
        // instantiation. The key uses the substituted parameter and return
        // types; the specialization is recorded before its body is checked so
        // a recursive call reaches a fixed point.
        let key = format!(
            "{}<{} -> {}>",
            name,
            inst_params
                .iter()
                .map(|p| p.as_ref().map(Type::name_en).unwrap_or_else(|| "_".to_string()))
                .collect::<Vec<_>>()
                .join(", "),
            inst_return
                .as_ref()
                .map(Type::name_en)
                .unwrap_or_else(|| "_".to_string())
        );
        let mut fresh = false;
        let mangled = if let Some(existing) = self.specialized_names.get(&key) {
            existing.clone()
        } else {
            let mangled = format!("{}#mono{}", name, self.specializations.len());
            self.specialized_names.insert(key, mangled.clone());
            self.specializations.push(Stmt::FuncDef {
                name: mangled.clone(),
                type_params: Vec::new(),
                params: generic.params.clone(),
                param_types: inst_params.clone(),
                return_type: inst_return.clone(),
                defaults: generic.defaults.clone(),
                body: generic.body.clone(),
                line: generic.line,
            });
            fresh = true;
            mangled
        };
        self.call_rewrites
            .entry((name.to_string(), line))
            .or_default()
            .push_back(mangled);
        if fresh {
            self.check_function_body(
                &generic.params,
                &inst_params,
                &inst_return,
                &generic.defaults,
                &generic.body,
            );
        }
        inst_return.unwrap_or(Type::Dynamic)
    }

    fn check_function_body(
        &mut self,
        params: &[String],
        param_types: &[Option<Type>],
        return_type: &Option<Type>,
        defaults: &[Option<Expr>],
        body: &[Stmt],
    ) {
        self.push_scope();
        let saved_return = self.current_return.clone();
        self.current_return = return_type.clone();
        for (param, ty) in params.iter().zip(param_types.iter()) {
            self.declare(param, ty.clone().unwrap_or(Type::Dynamic));
        }
        for default in defaults.iter().flatten() {
            self.infer_expr(default);
        }
        self.check_block(body);
        if let Some(rt) = return_type {
            if let Some(Stmt::ExprStmt { value, line }) = body.last() {
                let actual = self.infer_expr(value);
                if !return_matches(rt, &actual) {
                    self.errors.push(format!(
                        "E183 လိုင်း {} ၌ return အမျိုးအစား မကိုက်ညီပါ။",
                        line
                    ));
                }
            }
        }
        self.current_return = saved_return;
        self.pop_scope();
    }

    fn check_cond(&mut self, chain: &CondChain) {
        self.infer_expr(&chain.first.lhs);
        if let Some(rhs) = &chain.first.rhs {
            self.infer_expr(rhs);
        }
        for (_, atom) in &chain.rest {
            self.infer_expr(&atom.lhs);
            if let Some(rhs) = &atom.rhs {
                self.infer_expr(rhs);
            }
        }
    }

    fn apply_null_narrowing(&mut self, chain: &CondChain, truthy: bool) {
        if chain.rest.is_empty() {
            self.apply_atom_narrowing(&chain.first, truthy);
            return;
        }
        // `a && b` narrows the true branch for every atom, and `a || b`
        // narrows the false branch for every atom. Mixed chains are left
        // alone because they do not guarantee either fact.
        let mut has_and = false;
        let mut has_or = false;
        for (op, _) in &chain.rest {
            match op {
                LogicalOp::And => has_and = true,
                LogicalOp::Or => has_or = true,
            }
        }
        if has_and && has_or {
            return;
        }
        let active = if has_and { truthy } else { !truthy };
        if !active {
            return;
        }
        self.apply_atom_narrowing(&chain.first, truthy);
        for (_, atom) in &chain.rest {
            self.apply_atom_narrowing(atom, truthy);
        }
    }

    fn apply_atom_narrowing(&mut self, atom: &CondAtom, truthy: bool) {
        // A `!` flips which branch sees the atom as true.
        let truthy = if atom.negate { !truthy } else { truthy };
        let lhs_ident = if let Expr::Ident(n) = &atom.lhs {
            Some(n.as_str().to_string())
        } else {
            None
        };
        // Union narrowing from a type check: `x is int`, `x သည် ကိန်း`.
        if let Some(tc) = &atom.type_check {
            if tc != "null" && tc != "ဗလာ" {
                if let Some(name) = &lhs_ident {
                    if let Some(ty) = self.lookup(name) {
                        if let Some(narrowed) = narrow_by_type_check(&ty, tc, truthy) {
                            self.declare(name, narrowed);
                        }
                    }
                }
                return;
            }
        }
        // Determine which identifier is being tested and whether the truthy
        // branch means "non-null".
        let mut ident_name: Option<String> = None;
        let mut truthy_means_non_null = false;
        let mut truthy_means_null = false;
        if let Some(op) = &atom.op {
            let rhs_ident = if let Some(Expr::Ident(n)) = &atom.rhs {
                Some(n.as_str().to_string())
            } else {
                None
            };
            let lhs_null = matches!(&atom.lhs, Expr::NullLit);
            let rhs_null = matches!(&atom.rhs, Some(Expr::NullLit));
            if lhs_ident.is_some() && rhs_null {
                ident_name = lhs_ident.clone();
                if op == "!=" {
                    truthy_means_non_null = true;
                } else if op == "==" {
                    truthy_means_null = true;
                }
            } else if rhs_ident.is_some() && lhs_null {
                ident_name = rhs_ident;
                if op == "!=" {
                    truthy_means_non_null = true;
                } else if op == "==" {
                    truthy_means_null = true;
                }
            }
        }
        if let Some(tc) = &atom.type_check {
            if tc == "null" || tc == "ဗလာ" {
                if let Some(name) = lhs_ident {
                    ident_name = Some(name);
                    truthy_means_null = true;
                }
            }
        }
        let Some(name) = ident_name else {
            return;
        };
        let Some(ty) = self.lookup(&name) else {
            return;
        };
        let wants_non_null = if truthy {
            truthy_means_non_null
        } else {
            truthy_means_null
        };
        let wants_null = if truthy {
            truthy_means_null
        } else {
            truthy_means_non_null
        };
        if !wants_non_null && !wants_null {
            return;
        }
        if let Some(narrowed) = narrow_nullable(&ty, wants_non_null) {
            self.declare(&name, narrowed);
        }
    }

    fn check_collection_literal(&mut self, expected: &Type, value: &Expr, line: usize) {
        match (expected, value) {
            (Type::List(exp_elem), Expr::ListLit(items)) => {
                for item in items {
                    let actual = self.infer_expr(item);
                    if !compatible(exp_elem, &actual) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                }
            }
            (Type::Set(exp_elem), Expr::SetLit(items)) => {
                for item in items {
                    let actual = self.infer_expr(item);
                    if !compatible(exp_elem, &actual) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                }
            }
            (Type::Tuple(exp_items), Expr::TupleLit(items)) => {
                if exp_items.len() == items.len() {
                    for (exp, item) in exp_items.iter().zip(items.iter()) {
                        let actual = self.infer_expr(item);
                        if !compatible(exp, &actual) {
                            self.errors.push(format!(
                                "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                                line
                            ));
                        }
                    }
                }
            }
            (Type::Dict(ek, ev), Expr::DictLit(pairs)) => {
                for (k, v) in pairs {
                    let kt = self.infer_expr(k);
                    let vt = self.infer_expr(v);
                    if !compatible(ek, &kt) || !compatible(ev, &vt) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                            line
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    /// Check a variant construction `Enum.Variant(args)` or `Option.*` /
    /// `Result.*`. Returns `None` when the name is not an enum at all, so the
    /// caller keeps the ordinary library-call path.
    fn infer_enum_constructor(
        &mut self,
        enum_name: &str,
        variant: &str,
        args: &[Expr],
        line: usize,
    ) -> Option<Type> {
        let actuals: Vec<Type> = args.iter().map(|arg| self.infer_expr(arg)).collect();
        if let Some(variants) = self.enums.get(enum_name).cloned() {
            if let Some((_, payload)) = variants.iter().find(|(name, _)| name == variant) {
                if args.len() != payload.len() {
                    self.errors.push(format!(
                        "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                        line
                    ));
                }
                for (index, (arg, actual)) in args.iter().zip(actuals.iter()).enumerate() {
                    if let Some(expected) = payload.get(index) {
                        self.check_collection_literal(expected, arg, line);
                        if !compatible(expected, actual) {
                            self.push_arg_error(expected, actual, line);
                        }
                    }
                }
            } else {
                self.errors.push(format!(
                    "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                    line
                ));
            }
            return Some(Type::Named(enum_name.to_string()));
        }
        match enum_name {
            "Option" | "option" => {
                let ty = match variant {
                    "Some" => {
                        if args.len() != 1 {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                        Type::Option(Box::new(
                            actuals.first().cloned().unwrap_or(Type::Dynamic),
                        ))
                    }
                    "None" => {
                        if !args.is_empty() {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                        Type::Option(Box::new(Type::Dynamic))
                    }
                    _ => {
                        self.errors.push(format!(
                            "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                            line
                        ));
                        Type::Option(Box::new(Type::Dynamic))
                    }
                };
                Some(ty)
            }
            "Result" | "result" => {
                let first = actuals.first().cloned().unwrap_or(Type::Dynamic);
                let ty = match variant {
                    "Ok" => {
                        if args.len() != 1 {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                        Type::Result(Box::new(first), Box::new(Type::Dynamic))
                    }
                    "Err" => {
                        if args.len() != 1 {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                        Type::Result(Box::new(Type::Dynamic), Box::new(first))
                    }
                    _ => {
                        self.errors.push(format!(
                            "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                            line
                        ));
                        Type::Result(Box::new(Type::Dynamic), Box::new(Type::Dynamic))
                    }
                };
                Some(ty)
            }
            _ => None,
        }
    }

    fn match_patterns_exhaustive_stmt(&self, arms: &[MatchArm], subject: &Type) -> bool {
        let unguarded: Vec<Pattern> = arms
            .iter()
            .filter(|arm| arm.guard.is_none())
            .map(|arm| arm.pattern.clone())
            .collect();
        self.patterns_exhaustive(&unguarded, subject)
    }

    fn match_patterns_exhaustive_expr(&self, arms: &[ExprMatchArm], subject: &Type) -> bool {
        let unguarded: Vec<Pattern> = arms
            .iter()
            .filter(|arm| arm.guard.is_none())
            .map(|arm| arm.pattern.clone())
            .collect();
        self.patterns_exhaustive(&unguarded, subject)
    }

    fn patterns_exhaustive(&self, patterns: &[Pattern], subject: &Type) -> bool {
        match subject {
            Type::Bool => {
                let mut seen_true = false;
                let mut seen_false = false;
                for pattern in patterns {
                    if self.pattern_is_wildcard(pattern) {
                        return true;
                    }
                    match pattern {
                        Pattern::Literal(Expr::BoolLit(true)) => seen_true = true,
                        Pattern::Literal(Expr::BoolLit(false)) => seen_false = true,
                        Pattern::Or(alts) => {
                            if alts.iter().any(|alt| self.pattern_is_wildcard(alt)) {
                                return true;
                            }
                            for alt in alts {
                                match alt {
                                    Pattern::Literal(Expr::BoolLit(true)) => seen_true = true,
                                    Pattern::Literal(Expr::BoolLit(false)) => seen_false = true,
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                seen_true && seen_false
            }
            Type::Option(_) => {
                let mut seen_some = false;
                let mut seen_none = false;
                for pattern in patterns {
                    if self.pattern_is_wildcard(pattern) {
                        return true;
                    }
                    match pattern {
                        Pattern::Variant {
                            enum_name,
                            variant,
                            ..
                        } if enum_name.eq_ignore_ascii_case("option") => {
                            if variant.eq_ignore_ascii_case("some") {
                                seen_some = true;
                            } else if variant.eq_ignore_ascii_case("none") {
                                seen_none = true;
                            }
                        }
                        Pattern::Or(alts) => {
                            if alts.iter().any(|alt| self.pattern_is_wildcard(alt)) {
                                return true;
                            }
                            for alt in alts {
                                if let Pattern::Variant {
                                    enum_name,
                                    variant,
                                    ..
                                } = alt
                                {
                                    if enum_name.eq_ignore_ascii_case("option") {
                                        if variant.eq_ignore_ascii_case("some") {
                                            seen_some = true;
                                        } else if variant.eq_ignore_ascii_case("none") {
                                            seen_none = true;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                seen_some && seen_none
            }
            Type::Result(_, _) => true,
            Type::Named(name) => {
                let Some(variants) = self.enums.get(name) else {
                    return true;
                };
                if variants.is_empty() {
                    return true;
                }
                let mut covered: HashSet<String> = HashSet::new();
                for pattern in patterns {
                    if self.pattern_is_wildcard(pattern) {
                        return true;
                    }
                    match pattern {
                        Pattern::Variant {
                            enum_name,
                            variant,
                            ..
                        } if enum_name == name => {
                            covered.insert(variant.clone());
                        }
                        Pattern::Or(alts) => {
                            if alts.iter().any(|alt| self.pattern_is_wildcard(alt)) {
                                return true;
                            }
                            for alt in alts {
                                if let Pattern::Variant {
                                    enum_name,
                                    variant,
                                    ..
                                } = alt
                                {
                                    if enum_name == name {
                                        covered.insert(variant.clone());
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                variants.iter().all(|(variant, _)| covered.contains(variant))
            }
            _ => true,
        }
    }

    fn pattern_is_wildcard(&self, pattern: &Pattern) -> bool {
        matches!(pattern, Pattern::Wildcard | Pattern::Ident(_))
            || matches!(pattern, Pattern::Or(alts) if alts.iter().any(|alt| self.pattern_is_wildcard(alt)))
    }

    /// Declare the names a pattern binds in the current scope, and check
    /// enum variant arity where the enum or built-in type is known.
    fn bind_pattern(&mut self, pattern: &Pattern, subject: &Type, line: usize) {
        match pattern {
            Pattern::Wildcard | Pattern::Literal(_) => {}
            Pattern::Ident(name) => {
                self.declare(name.as_str(), Type::Dynamic);
            }
            Pattern::Variant {
                enum_name,
                variant,
                args,
            } => {
                let mut payload: Option<Vec<Type>> = None;
                if let Some(variants) = self.enums.get(enum_name) {
                    if let Some((_, types)) = variants.iter().find(|(name, _)| name == variant) {
                        payload = Some(types.clone());
                    } else {
                        self.errors.push(format!(
                            "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                            line
                        ));
                    }
                } else if matches!(enum_name.as_str(), "Option" | "option" | "Result" | "result") {
                    match (enum_name.as_str(), variant.as_str(), subject) {
                        ("Option" | "option", "Some", Type::Option(inner)) => {
                            payload = Some(vec![(**inner).clone()]);
                        }
                        ("Option" | "option", "Some", _) => payload = Some(vec![Type::Dynamic]),
                        ("Option" | "option", "None", _) => payload = Some(Vec::new()),
                        ("Result" | "result", "Ok", Type::Result(ok, _)) => {
                            payload = Some(vec![(**ok).clone()]);
                        }
                        ("Result" | "result", "Err", Type::Result(_, err)) => {
                            payload = Some(vec![(**err).clone()]);
                        }
                        ("Result" | "result", "Ok" | "Err", _) => {
                            payload = Some(vec![Type::Dynamic]);
                        }
                        _ => {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                    }
                } else {
                    payload = Some(vec![Type::Dynamic; args.len()]);
                }
                if let Some(types) = payload {
                    if types.len() != args.len() {
                        self.errors.push(format!(
                            "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                            line
                        ));
                    }
                    for (index, arg) in args.iter().enumerate() {
                        let ty = types.get(index).cloned().unwrap_or(Type::Dynamic);
                        self.bind_pattern(arg, &ty, line);
                    }
                } else {
                    for arg in args {
                        self.bind_pattern(arg, &Type::Dynamic, line);
                    }
                }
            }
            Pattern::Seq(items) => {
                let element = match subject {
                    Type::List(inner) => (**inner).clone(),
                    Type::Tuple(types) if types.len() == items.len() => Type::Dynamic,
                    _ => Type::Dynamic,
                };
                for (index, item) in items.iter().enumerate() {
                    let ty = match subject {
                        Type::Tuple(types) => types.get(index).cloned().unwrap_or(Type::Dynamic),
                        _ => element.clone(),
                    };
                    self.bind_pattern(item, &ty, line);
                }
            }
            Pattern::Or(alts) => {
                for alt in alts {
                    self.bind_pattern(alt, subject, line);
                }
            }
        }
    }

    fn check_for_source(&mut self, source: &ForSource) {
        match source {
            ForSource::Range { start, end, step, .. } => {
                if let Some(start) = start {
                    self.infer_expr(start);
                }
                self.infer_expr(end);
                self.infer_expr(step);
            }
            ForSource::RangeSigned { start, end, step } => {
                self.infer_expr(start);
                self.infer_expr(end);
                self.infer_expr(step);
            }
            ForSource::Auto(value) => {
                self.infer_expr(value);
            }
        }
    }

    fn infer_expr(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::Int(_) => Type::Int,
            Expr::Float(_) => Type::Float,
            Expr::BoolLit(_) => Type::Bool,
            Expr::StrLit(_, _) => Type::Str,
            Expr::NullLit => Type::Null,
            Expr::NumLit(_) => Type::Dynamic,
            Expr::Ident(name) => self.lookup(name.as_str()).unwrap_or(Type::Dynamic),
            Expr::Binary(a, op, b, line) => {
                let ta = self.infer_expr(a);
                let tb = self.infer_expr(b);
                if is_nullable(&ta) || is_nullable(&tb) {
                    self.errors.push(format!(
                        "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                        line
                    ));
                    return Type::Dynamic;
                }
                match op {
                    '+' => {
                        if ta == Type::Str && tb == Type::Str {
                            Type::Str
                        } else if is_number(&ta) && is_number(&tb) {
                            if ta == Type::Float || tb == Type::Float {
                                Type::Float
                            } else {
                                Type::Int
                            }
                        } else {
                            // A settled non-number beside anything else is the
                            // value model's `E040` at run time, not a build-time
                            // type error.
                            Type::Dynamic
                        }
                    }
                    '-' | '*' | '/' | '%' | '^' => {
                        if is_number(&ta) && is_number(&tb) {
                            if ta == Type::Float || tb == Type::Float {
                                Type::Float
                            } else {
                                Type::Int
                            }
                        } else {
                            // Wrong-kind arithmetic raises `E040` at run time.
                            Type::Dynamic
                        }
                    }
                    _ => Type::Dynamic,
                }
            }
            Expr::Compare(a, _, b, _) => {
                self.infer_expr(a);
                self.infer_expr(b);
                Type::Bool
            }
            Expr::Contains(a, b, _) => {
                self.infer_expr(a);
                self.infer_expr(b);
                Type::Bool
            }
            Expr::Logical(a, _, b, _) => {
                self.infer_expr(a);
                self.infer_expr(b);
                Type::Bool
            }
            Expr::ListLit(items) => {
                let mut elem = Type::Dynamic;
                for item in items {
                    let t = self.infer_expr(item);
                    if elem == Type::Dynamic {
                        elem = t;
                    } else if !compatible(&elem, &t) {
                        elem = Type::Dynamic;
                    }
                }
                Type::List(Box::new(elem))
            }
            Expr::TupleLit(items) => {
                Type::Tuple(items.iter().map(|item| self.infer_expr(item)).collect())
            }
            Expr::SetLit(items) => {
                let mut elem = Type::Dynamic;
                for item in items {
                    let t = self.infer_expr(item);
                    if elem == Type::Dynamic {
                        elem = t;
                    } else if !compatible(&elem, &t) {
                        elem = Type::Dynamic;
                    }
                }
                Type::Set(Box::new(elem))
            }
            Expr::DictLit(pairs) => {
                let mut key = Type::Dynamic;
                let mut value = Type::Dynamic;
                for (k, v) in pairs {
                    let kt = self.infer_expr(k);
                    let vt = self.infer_expr(v);
                    if key == Type::Dynamic {
                        key = kt;
                    } else if !compatible(&key, &kt) {
                        key = Type::Dynamic;
                    }
                    if value == Type::Dynamic {
                        value = vt;
                    } else if !compatible(&value, &vt) {
                        value = Type::Dynamic;
                    }
                }
                Type::Dict(Box::new(key), Box::new(value))
            }
            Expr::Index(base, indices) => {
                let base_type = self.infer_expr(base);
                for index in indices {
                    self.infer_expr(index);
                }
                match base_type {
                    Type::List(elem) => *elem,
                    Type::Tuple(items) => {
                        if items.len() == 1 {
                            items[0].clone()
                        } else {
                            Type::Dynamic
                        }
                    }
                    Type::Dict(_, value) => *value,
                    Type::Str => Type::Str,
                    Type::Dynamic => Type::Dynamic,
                    _ => Type::Dynamic,
                }
            }
            Expr::FieldAccess(base, _, line) => {
                let bt = self.infer_expr(base);
                if is_nullable(&bt) {
                    self.errors.push(format!(
                        "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                        line
                    ));
                }
                Type::Dynamic
            }
            Expr::NewObj(name, args, line) => {
                if let Some(generic) = self.generic_functions.get(name).cloned() {
                    return self.check_generic_call(name, &generic, args, *line);
                }
                if let Some((param_types, ret, defaults_count)) = self.functions.get(name).cloned() {
                    let has_annotation = param_types.iter().any(|p| p.is_some());
                    if has_annotation {
                        let min_args = param_types.len().saturating_sub(defaults_count);
                        if args.len() < min_args || args.len() > param_types.len() {
                            self.errors.push(format!(
                                "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                                line
                            ));
                        }
                        for (arg, param_type) in args.iter().zip(param_types.iter()) {
                            let actual = self.infer_expr(arg);
                            if let Some(expected) = param_type {
                                self.check_collection_literal(expected, arg, *line);
                                if !compatible(expected, &actual) {
                                    self.push_arg_error(expected, &actual, *line);
                                }
                            }
                        }
                    } else {
                        for arg in args {
                            self.infer_expr(arg);
                        }
                    }
                    ret.unwrap_or(Type::Named(name.clone()))
                } else if let Some((param_types, ret, defaults_count)) = builtin_signature(name) {
                    let min_args = param_types.len().saturating_sub(defaults_count);
                    if args.len() < min_args || args.len() > param_types.len() {
                        self.errors.push(format!(
                            "E182 လိုင်း {} ၌ အမျိုးအစား သို့မဟုတ် အရေအတွက် မမှန်ကန်ပါ။",
                            line
                        ));
                    }
                    for (arg, param_type) in args.iter().zip(param_types.iter()) {
                        let actual = self.infer_expr(arg);
                        if let Some(expected) = param_type {
                            self.check_collection_literal(expected, arg, *line);
                            if !compatible(expected, &actual) {
                                self.push_arg_error(expected, &actual, *line);
                            }
                        }
                    }
                    // infer remaining args
                    for arg in args.iter().skip(param_types.len()) {
                        self.infer_expr(arg);
                    }
                    ret.unwrap_or_else(|| builtin_return_type(name))
                } else if crate::value::is_eng_builtin(name) {
                    for arg in args {
                        self.infer_expr(arg);
                    }
                    builtin_return_type(name)
                } else {
                    for arg in args {
                        self.infer_expr(arg);
                    }
                    Type::Named(name.clone())
                }
            }
            Expr::LibCall(lib, func, args, line) => {
                if let Some(ty) = self.infer_enum_constructor(lib, func, args, *line) {
                    return ty;
                }
                for arg in args {
                    self.infer_expr(arg);
                }
                Type::Dynamic
            }
            Expr::MethodCall(receiver, _, args, _) => {
                self.infer_expr(receiver);
                for arg in args {
                    self.infer_expr(arg);
                }
                Type::Dynamic
            }
            Expr::LibFnRef(lib, func, line) => self
                .infer_enum_constructor(lib, func, &[], *line)
                .unwrap_or(Type::Dynamic),
            Expr::Lambda {
                params,
                param_types,
                defaults,
                body,
                ..
            } => {
                self.push_scope();
                let mut param_types_resolved = Vec::new();
                for (param, ty) in params.iter().zip(param_types.iter()) {
                    let resolved = ty.clone().unwrap_or(Type::Dynamic);
                    self.declare(param, resolved.clone());
                    param_types_resolved.push(resolved);
                }
                for default in defaults.iter().flatten() {
                    self.infer_expr(default);
                }
                self.check_block(body);
                self.pop_scope();
                Type::Func(param_types_resolved, Box::new(Type::Dynamic))
            }
            Expr::Loop { body, .. } => {
                self.push_scope();
                self.check_block(body);
                self.pop_scope();
                Type::Dynamic
            }
            Expr::ForLoop { var_name, source, body, .. } => {
                self.push_scope();
                // declare loop var as Dynamic
                self.declare(var_name, Type::Dynamic);
                let _ = source;
                self.check_block(body);
                self.pop_scope();
                Type::Dynamic
            }
            Expr::Ternary(cond, then_expr, else_expr, _) => {
                self.infer_expr(cond);
                let t = self.infer_expr(then_expr);
                let e = self.infer_expr(else_expr);
                if compatible(&t, &e) {
                    t
                } else {
                    Type::Dynamic
                }
            }
            Expr::Neg(value, line) => {
                let ty = self.infer_expr(value);
                if is_nullable(&ty) {
                    self.errors.push(format!(
                        "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                        line
                    ));
                }
                ty
            }
            Expr::Not(value, _) => {
                self.infer_expr(value);
                Type::Bool
            }
            Expr::HttpGet(_, url, _) => {
                self.infer_expr(url);
                Type::Dynamic
            }
            Expr::Match { subject, arms, line } => {
                let subject_ty = self.infer_expr(subject);
                let mut result = Type::Dynamic;
                for arm in arms {
                    self.push_scope();
                    self.bind_pattern(&arm.pattern, &subject_ty, arm.line);
                    if let Some(guard) = &arm.guard {
                        let guard_ty = self.infer_expr(guard);
                        if !matches!(guard_ty, Type::Bool | Type::Dynamic) {
                            self.errors.push(format!(
                                "E181 လိုင်း {} ၌ အမျိုးအစား မကိုက်ညီပါ။",
                                arm.line
                            ));
                        }
                    }
                    let value_ty = self.infer_expr(&arm.value);
                    if result == Type::Dynamic {
                        result = value_ty.clone();
                    } else if value_ty != Type::Dynamic && !compatible(&result, &value_ty) {
                        self.errors.push(format!(
                            "E181 လိုင်း {} ၌ မကိုက်ညီသော match arm အမျိုးအစားများ ရှိပါသည်။",
                            arm.line
                        ));
                    }
                    self.pop_scope();
                }
                if !self.match_patterns_exhaustive_expr(arms, &subject_ty) {
                    self.errors.push(format!(
                        "E184 လိုင်း {} ၌ match အရေအတွက် မပြည့်စုံပါ။",
                        line
                    ));
                }
                result
            }
            _ => Type::Dynamic,
        }
    }
}

fn resolve_type_params(ty: &Type, params: &[String]) -> Type {
    match ty {
        Type::Named(n) if params.iter().any(|p| p == n) => Type::Dynamic,
        Type::List(inner) => Type::List(Box::new(resolve_type_params(inner, params))),
        Type::Set(inner) => Type::Set(Box::new(resolve_type_params(inner, params))),
        Type::Option(inner) => Type::Option(Box::new(resolve_type_params(inner, params))),
        Type::Result(ok, err) => Type::Result(
            Box::new(resolve_type_params(ok, params)),
            Box::new(resolve_type_params(err, params)),
        ),
        Type::Dict(k, v) => Type::Dict(
            Box::new(resolve_type_params(k, params)),
            Box::new(resolve_type_params(v, params)),
        ),
        Type::Tuple(items) => {
            Type::Tuple(items.iter().map(|t| resolve_type_params(t, params)).collect())
        }
        Type::Union(items) => {
            Type::Union(items.iter().map(|t| resolve_type_params(t, params)).collect())
        }
        Type::Func(args, ret) => Type::Func(
            args.iter().map(|t| resolve_type_params(t, params)).collect(),
            Box::new(resolve_type_params(ret, params)),
        ),
        other => other.clone(),
    }
}

fn compatible(expected: &Type, actual: &Type) -> bool {
    if expected == actual {
        return true;
    }
    match (expected, actual) {
        (Type::Union(expected_members), Type::Union(actual_members)) => {
            return actual_members.iter().all(|actual_member| {
                expected_members
                    .iter()
                    .any(|expected_member| compatible(expected_member, actual_member))
            });
        }
        (Type::Union(expected_members), _) => {
            return expected_members
                .iter()
                .any(|expected_member| compatible(expected_member, actual));
        }
        (_, Type::Union(actual_members)) => {
            return actual_members
                .iter()
                .all(|actual_member| compatible(expected, actual_member));
        }
        _ => {}
    }
    if matches!(expected, Type::Dynamic) || matches!(actual, Type::Dynamic) {
        return true;
    }
    if let Type::Option(inner) = expected {
        if **inner == *actual || *actual == Type::Null {
            return true;
        }
    }
    if let Type::List(expected_elem) = expected {
        if let Type::List(actual_elem) = actual {
            return compatible(expected_elem, actual_elem);
        }
    }
    if let Type::Dict(ek, ev) = expected {
        if let Type::Dict(ak, av) = actual {
            return compatible(ek, ak) && compatible(ev, av);
        }
    }
    if let Type::Set(expected_elem) = expected {
        if let Type::Set(actual_elem) = actual {
            return compatible(expected_elem, actual_elem);
        }
    }
    if let Type::Option(expected_inner) = expected {
        if let Type::Option(actual_inner) = actual {
            return compatible(expected_inner, actual_inner);
        }
    }
    if let Type::Result(eo, ee) = expected {
        if let Type::Result(ao, ae) = actual {
            return compatible(eo, ao) && compatible(ee, ae);
        }
    }
    if let Type::Tuple(expected_items) = expected {
        if let Type::Tuple(actual_items) = actual {
            if expected_items.len() == actual_items.len() {
                return expected_items
                    .iter()
                    .zip(actual_items.iter())
                    .all(|(a, b)| compatible(a, b));
            }
        }
    }
    false
}

fn is_number(ty: &Type) -> bool {
    matches!(ty, Type::Int | Type::Uint | Type::Float)
}

fn is_primitive(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Int | Type::Uint | Type::Float | Type::Bool | Type::Str | Type::Null
    )
}

fn builtin_return_type(name: &str) -> Type {
    match crate::value::canonical_builtin(name) {
        "len" => Type::Int,
        "str" | "စာ" | "စာသား" => Type::Str,
        "input" => Type::Str,
        _ => Type::Dynamic,
    }
}

fn builtin_signature(name: &str) -> Option<(Vec<Option<Type>>, Option<Type>, usize)> {
    let d = Some(Type::Dynamic);
    match crate::value::canonical_builtin(name) {
        "abs" | "sqrt" | "floor" | "ceil" | "round" => Some((vec![d], None, 0)),
        "len" => Some((vec![d], Some(Type::Int), 0)),
        "str" | "စာ" | "စာသား" => Some((vec![d], Some(Type::Str), 0)),
        "input" => Some((vec![d], Some(Type::Str), 0)),
        _ => None,
    }
}

fn expected_matches_dynamic(ty: Type) -> bool {
    matches!(ty, Type::Dynamic)
}

fn is_nullable(ty: &Type) -> bool {
    matches!(ty, Type::Option(_) | Type::Result(..))
}

/// A function declared `result<T, E>` returns `T` on the normal path (or a
/// matching `result<T, E>` it passes through); `raise` carries `E`.
fn return_matches(declared: &Type, actual: &Type) -> bool {
    if let Type::Result(ok, _) = declared {
        return compatible(ok, actual) || compatible(declared, actual);
    }
    compatible(declared, actual)
}

fn body_diverges(body: &[Stmt]) -> bool {
    matches!(
        body.last(),
        Some(Stmt::EngReturn { .. }) | Some(Stmt::Raise { .. })
    )
}

/// Bind generic type parameters in `pattern` against a concrete `actual`
/// argument type. Only type parameters are inferred; a concrete part is
/// checked by the caller after substitution.
fn unify_type(
    pattern: &Type,
    actual: &Type,
    params: &[String],
    subst: &mut HashMap<String, Type>,
) {
    if let Type::Named(name) = pattern {
        if params.iter().any(|p| p == name) {
            match subst.get(name) {
                None => {
                    subst.insert(name.clone(), actual.clone());
                }
                Some(existing) => {
                    // Keep the first concrete binding; `dynamic` yields to a
                    // later concrete type. A conflict fails the compatibility
                    // check once the parameter type is substituted.
                    if matches!(existing, Type::Dynamic) && !matches!(actual, Type::Dynamic) {
                        subst.insert(name.clone(), actual.clone());
                    }
                }
            }
            return;
        }
    }
    if !contains_type_param(pattern, params) {
        return;
    }
    match (pattern, actual) {
        (Type::List(p), Type::List(a))
        | (Type::Set(p), Type::Set(a))
        | (Type::Option(p), Type::Option(a)) => unify_type(p, a, params, subst),
        (Type::Option(p), a) if !matches!(a, Type::Null) => unify_type(p, a, params, subst),
        (Type::Dict(pk, pv), Type::Dict(ak, av))
        | (Type::Result(pk, pv), Type::Result(ak, av)) => {
            unify_type(pk, ak, params, subst);
            unify_type(pv, av, params, subst);
        }
        (Type::Tuple(ps), Type::Tuple(actuals)) if ps.len() == actuals.len() => {
            for (p, a) in ps.iter().zip(actuals.iter()) {
                unify_type(p, a, params, subst);
            }
        }
        (Type::Func(ps, pr), Type::Func(actuals, ar)) if ps.len() == actuals.len() => {
            for (p, a) in ps.iter().zip(actuals.iter()) {
                unify_type(p, a, params, subst);
            }
            unify_type(pr, ar, params, subst);
        }
        (Type::Union(ps), a) => {
            for p in ps {
                let mut trial = subst.clone();
                unify_type(p, a, params, &mut trial);
                let substituted = substitute_type_params(p, &trial);
                if matches!(a, Type::Dynamic) || compatible(&substituted, a) {
                    *subst = trial;
                    return;
                }
            }
        }
        _ => {}
    }
}

fn contains_type_param(ty: &Type, params: &[String]) -> bool {
    match ty {
        Type::Named(name) => params.iter().any(|p| p == name),
        Type::List(inner) | Type::Set(inner) | Type::Option(inner) => {
            contains_type_param(inner, params)
        }
        Type::Dict(k, v) | Type::Result(k, v) => {
            contains_type_param(k, params) || contains_type_param(v, params)
        }
        Type::Tuple(items) | Type::Union(items) => {
            items.iter().any(|t| contains_type_param(t, params))
        }
        Type::Func(args, ret) => {
            args.iter().any(|t| contains_type_param(t, params))
                || contains_type_param(ret, params)
        }
        _ => false,
    }
}

fn substitute_type_params(ty: &Type, subst: &HashMap<String, Type>) -> Type {
    match ty {
        Type::Named(name) => subst
            .get(name)
            .cloned()
            .unwrap_or_else(|| Type::Named(name.clone())),
        Type::List(inner) => Type::List(Box::new(substitute_type_params(inner, subst))),
        Type::Set(inner) => Type::Set(Box::new(substitute_type_params(inner, subst))),
        Type::Option(inner) => Type::Option(Box::new(substitute_type_params(inner, subst))),
        Type::Result(ok, err) => Type::Result(
            Box::new(substitute_type_params(ok, subst)),
            Box::new(substitute_type_params(err, subst)),
        ),
        Type::Dict(k, v) => Type::Dict(
            Box::new(substitute_type_params(k, subst)),
            Box::new(substitute_type_params(v, subst)),
        ),
        Type::Tuple(items) => {
            Type::Tuple(items.iter().map(|t| substitute_type_params(t, subst)).collect())
        }
        Type::Union(items) => {
            Type::Union(items.iter().map(|t| substitute_type_params(t, subst)).collect())
        }
        Type::Func(args, ret) => Type::Func(
            args.iter().map(|t| substitute_type_params(t, subst)).collect(),
            Box::new(substitute_type_params(ret, subst)),
        ),
        other => other.clone(),
    }
}

/// Narrow an `Option<T>` or a union with a null member after a null test.
/// `non_null` is true for the branch where the value is known not to be null.
fn narrow_nullable(ty: &Type, non_null: bool) -> Option<Type> {
    match ty {
        Type::Option(inner) => Some(if non_null {
            (**inner).clone()
        } else {
            Type::Null
        }),
        Type::Union(members) => {
            let has_null = members
                .iter()
                .any(|m| matches!(m, Type::Null | Type::Option(_)));
            if !has_null {
                return None;
            }
            if !non_null {
                return Some(Type::Null);
            }
            let mut kept: Vec<Type> = Vec::new();
            for member in members {
                match member {
                    Type::Null => {}
                    Type::Option(inner) => {
                        if !matches!(**inner, Type::Null) && !kept.contains(inner) {
                            kept.push((**inner).clone());
                        }
                    }
                    other => {
                        if !kept.contains(other) {
                            kept.push(other.clone());
                        }
                    }
                }
            }
            match kept.len() {
                0 => Some(Type::Null),
                1 => kept.into_iter().next(),
                _ => Some(Type::Union(kept)),
            }
        }
        _ => None,
    }
}

/// Narrow a union when a condition checks the value's run-time type.
fn narrow_by_type_check(ty: &Type, type_name: &str, truthy: bool) -> Option<Type> {
    let Type::Union(members) = ty else {
        return None;
    };
    let kept: Vec<Type> = if truthy {
        members
            .iter()
            .filter(|m| type_matches_check(m, type_name))
            .cloned()
            .collect()
    } else {
        members
            .iter()
            .filter(|m| !type_matches_check(m, type_name))
            .cloned()
            .collect()
    };
    match kept.len() {
        0 => None,
        1 => kept.into_iter().next(),
        _ => Some(Type::Union(kept)),
    }
}

fn type_matches_check(member: &Type, type_name: &str) -> bool {
    match type_name {
        "ကိန်း" | "number" => matches!(member, Type::Int | Type::Uint | Type::Float),
        "ကိန်းပြည့်" | "int" => matches!(member, Type::Int),
        "ဒဿမ" | "ဒဿမကိန်း" | "float" => matches!(member, Type::Float),
        "စာသား" | "str" | "string" => matches!(member, Type::Str),
        "မှန်/မှား" | "bool" => matches!(member, Type::Bool),
        "ဗလာ" | "null" => matches!(member, Type::Null),
        "စာရင်း" | "list" => matches!(member, Type::List(_)),
        "အဘိဓာန်" | "dict" => matches!(member, Type::Dict(_, _)),
        "အစု" | "အုပ်စု" | "tuple" => matches!(member, Type::Tuple(_)),
        "ဇယား" | "table" => matches!(member, Type::Table),
        other => Type::parse(other)
            .map(|t| compatible(&t, member) && compatible(member, &t))
            .unwrap_or(false),
    }
}

type CallRewrites = HashMap<(String, usize), VecDeque<String>>;

/// Rewrite generic call names in the monomorphized AST, consuming the
/// decisions the checker recorded in traversal order. Original generic
/// definitions are removed because their place is taken by the specialized
/// copies appended at the end.
fn rewrite_stmts(stmts: &mut Vec<Stmt>, rewrites: &mut CallRewrites) {
    let mut kept = Vec::with_capacity(stmts.len());
    for mut stmt in stmts.drain(..) {
        if matches!(&stmt, Stmt::FuncDef { type_params, .. } if !type_params.is_empty()) {
            continue;
        }
        rewrite_stmt(&mut stmt, rewrites);
        kept.push(stmt);
    }
    *stmts = kept;
}

fn take_rewrite(rewrites: &mut CallRewrites, name: &str, line: usize) -> Option<String> {
    let key = (name.to_string(), line);
    let result = rewrites.get_mut(&key).and_then(|queue| queue.pop_front());
    if rewrites.get(&key).is_some_and(|queue| queue.is_empty()) {
        rewrites.remove(&key);
    }
    result
}

fn rewrite_stmt(stmt: &mut Stmt, rewrites: &mut CallRewrites) {
    match stmt {
        Stmt::VarDecl { value, .. } => rewrite_expr(value, rewrites),
        Stmt::EngDecl { value, .. } => rewrite_expr(value, rewrites),
        Stmt::EngInputAssign { prompt, .. } => rewrite_expr(prompt, rewrites),
        Stmt::Destructure { value, .. } => rewrite_expr(value, rewrites),
        Stmt::FuncDef { defaults, body, .. } => {
            for default in defaults.iter_mut().flatten() {
                rewrite_expr(default, rewrites);
            }
            rewrite_stmts(body, rewrites);
        }
        Stmt::ClassDef { body, .. } => rewrite_stmts(body, rewrites),
        Stmt::If { branches } => {
            for branch in branches {
                if let Some(cond) = &mut branch.cond {
                    rewrite_cond(cond, rewrites);
                }
                rewrite_stmts(&mut branch.body, rewrites);
            }
        }
        Stmt::While { cond, body, .. } => {
            rewrite_cond(cond, rewrites);
            rewrite_stmts(body, rewrites);
        }
        Stmt::ForLoop { source, body, .. } => {
            rewrite_for_source(source, rewrites);
            rewrite_stmts(body, rewrites);
        }
        Stmt::Switch { subject, arms, .. } => {
            rewrite_expr(subject, rewrites);
            for arm in arms {
                if let Some(case) = &mut arm.case {
                    rewrite_expr(case, rewrites);
                }
                rewrite_stmts(&mut arm.body, rewrites);
            }
        }
        Stmt::Match { subject, arms, .. } => {
            rewrite_expr(subject, rewrites);
            for arm in arms {
                rewrite_pattern(&mut arm.pattern, rewrites);
                if let Some(guard) = &mut arm.guard {
                    rewrite_expr(guard, rewrites);
                }
                rewrite_stmts(&mut arm.body, rewrites);
            }
        }
        Stmt::TryCatch {
            try_body,
            catch_body,
            finally_body,
            ..
        } => {
            rewrite_stmts(try_body, rewrites);
            if let Some(body) = catch_body {
                rewrite_stmts(body, rewrites);
            }
            if let Some(body) = finally_body {
                rewrite_stmts(body, rewrites);
            }
        }
        Stmt::EngLoop { body } => rewrite_stmts(body, rewrites),
        Stmt::EngFor {
            init, cond, step, body, ..
        } => {
            rewrite_stmt(init, rewrites);
            rewrite_cond(cond, rewrites);
            rewrite_stmt(step, rewrites);
            rewrite_stmts(body, rewrites);
        }
        Stmt::EngLoopAssign { body, .. } => rewrite_stmts(body, rewrites),
        Stmt::EngAssign { value, .. } => rewrite_expr(value, rewrites),
        Stmt::EngMathAssign { amount, .. } => rewrite_expr(amount, rewrites),
        Stmt::MathAssign { target, amount, .. } => {
            rewrite_expr(target, rewrites);
            rewrite_expr(amount, rewrites);
        }
        Stmt::IndexAssign { target, value, .. } => {
            rewrite_expr(target, rewrites);
            rewrite_expr(value, rewrites);
        }
        Stmt::SelfFieldSet { value, .. } => rewrite_expr(value, rewrites),
        Stmt::Print { value, .. }
        | Stmt::EngPrint { value, .. }
        | Stmt::InputNoAssign { value, .. }
        | Stmt::Raise { value, .. }
        | Stmt::ExprStmt { value, .. }
        | Stmt::Wait { amount: value, .. } => rewrite_expr(value, rewrites),
        Stmt::EngReturn { value, .. } => {
            if let Some(value) = value {
                rewrite_expr(value, rewrites);
            }
        }
        Stmt::EngExprCall { name, args, line } => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
            if let Some(mangled) = take_rewrite(rewrites, name, *line) {
                *name = mangled;
            }
        }
        Stmt::FuncCall { name, args, line } => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
            if let Some(mangled) = take_rewrite(rewrites, name, *line) {
                *name = mangled;
            }
        }
        Stmt::FuncCallAssign {
            fn_name, args, line, ..
        } => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
            if let Some(mangled) = take_rewrite(rewrites, fn_name, *line) {
                *fn_name = mangled;
            }
        }
        Stmt::LibCall { args, .. } | Stmt::LibCallAssign { args, .. } => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
        }
        Stmt::HttpSend { url, data, .. } => {
            rewrite_expr(url, rewrites);
            rewrite_expr(data, rewrites);
        }
        Stmt::RandomDecl { min, max, .. } => {
            rewrite_expr(min, rewrites);
            rewrite_expr(max, rewrites);
        }
        Stmt::InputAssign { value, .. } => rewrite_expr(value, rewrites),
        Stmt::EngBreak { value, .. } => {
            if let Some(value) = value {
                rewrite_expr(value, rewrites);
            }
        }
        _ => {}
    }
}

fn rewrite_cond(chain: &mut CondChain, rewrites: &mut CallRewrites) {
    rewrite_expr(&mut chain.first.lhs, rewrites);
    if let Some(rhs) = &mut chain.first.rhs {
        rewrite_expr(rhs, rewrites);
    }
    for (_, atom) in &mut chain.rest {
        rewrite_expr(&mut atom.lhs, rewrites);
        if let Some(rhs) = &mut atom.rhs {
            rewrite_expr(rhs, rewrites);
        }
    }
}

fn rewrite_for_source(source: &mut ForSource, rewrites: &mut CallRewrites) {
    match source {
        ForSource::Range {
            start, end, step, ..
        } => {
            if let Some(start) = start {
                rewrite_expr(start, rewrites);
            }
            rewrite_expr(end, rewrites);
            rewrite_expr(step, rewrites);
        }
        ForSource::RangeSigned { start, end, step } => {
            rewrite_expr(start, rewrites);
            rewrite_expr(end, rewrites);
            rewrite_expr(step, rewrites);
        }
        ForSource::Auto(value) => rewrite_expr(value, rewrites),
    }
}

fn rewrite_expr(expr: &mut Expr, rewrites: &mut CallRewrites) {
    match expr {
        Expr::Binary(left, _, right, _)
        | Expr::Compare(left, _, right, _)
        | Expr::Contains(left, right, _)
        | Expr::Logical(left, _, right, _) => {
            rewrite_expr(left, rewrites);
            rewrite_expr(right, rewrites);
        }
        Expr::Ternary(cond, then_value, else_value, _) => {
            rewrite_expr(cond, rewrites);
            rewrite_expr(then_value, rewrites);
            rewrite_expr(else_value, rewrites);
        }
        Expr::Not(value, _) | Expr::Neg(value, _) => rewrite_expr(value, rewrites),
        Expr::ListLit(items) | Expr::TupleLit(items) | Expr::SetLit(items) => {
            for item in items.iter_mut() {
                rewrite_expr(item, rewrites);
            }
        }
        Expr::DictLit(pairs) => {
            for (key, value) in pairs.iter_mut() {
                rewrite_expr(key, rewrites);
                rewrite_expr(value, rewrites);
            }
        }
        Expr::Index(base, indices) => {
            rewrite_expr(base, rewrites);
            for index in indices.iter_mut() {
                rewrite_expr(index, rewrites);
            }
        }
        Expr::NewObj(name, args, line) => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
            if let Some(mangled) = take_rewrite(rewrites, name, *line) {
                *name = mangled;
            }
        }
        Expr::Lambda { defaults, body, .. } => {
            for default in defaults.iter_mut().flatten() {
                rewrite_expr(default, rewrites);
            }
            rewrite_stmts(body, rewrites);
        }
        Expr::Loop { body, .. } => {
            rewrite_stmts(body, rewrites);
        }
        Expr::ForLoop { body, .. } => {
            rewrite_stmts(body, rewrites);
        }
        Expr::LibCall(_, _, args, _) => {
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
        }
        Expr::MethodCall(receiver, _, args, _) => {
            rewrite_expr(receiver, rewrites);
            for arg in args.iter_mut() {
                rewrite_expr(arg, rewrites);
            }
        }
        Expr::FieldAccess(base, _, _) | Expr::HttpGet(_, base, _) => {
            rewrite_expr(base, rewrites);
        }
        Expr::Match { subject, arms, .. } => {
            rewrite_expr(subject, rewrites);
            for arm in arms.iter_mut() {
                rewrite_pattern(&mut arm.pattern, rewrites);
                if let Some(guard) = &mut arm.guard {
                    rewrite_expr(guard, rewrites);
                }
                rewrite_expr(&mut arm.value, rewrites);
            }
        }
        _ => {}
    }
}

fn rewrite_pattern(pattern: &mut Pattern, rewrites: &mut CallRewrites) {
    match pattern {
        Pattern::Literal(expr) => rewrite_expr(expr, rewrites),
        Pattern::Variant { args, .. } => {
            for arg in args.iter_mut() {
                rewrite_pattern(arg, rewrites);
            }
        }
        Pattern::Seq(items) => {
            for item in items.iter_mut() {
                rewrite_pattern(item, rewrites);
            }
        }
        Pattern::Or(alts) => {
            for alt in alts.iter_mut() {
                rewrite_pattern(alt, rewrites);
            }
        }
        Pattern::Wildcard | Pattern::Ident(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_errors(source: &str) -> Vec<String> {
        let tokens = crate::frontend::lexer::lex_source(source).expect("lex");
        let stmts = crate::frontend::parser::parse_source(&tokens, source).expect("parse");
        check_program(&stmts)
    }

    #[test]
    fn match_arms_and_guards_are_type_checked() {
        let good = type_errors(
            "enum Shape { Circle(float), Rect(float, float) }\n\
             x = match (Shape.Circle(2.5)) { Shape.Circle(r) => r, Shape.Rect(w, h) => w };\n\
             y = match (1) { 1 | 2 => \"few\", _ => \"other\" };\n",
        );
        assert!(good.is_empty(), "errors: {good:?}");

        let mismatch = type_errors("x = 1;\ny = match (x) { 1 => \"a\", _ => 2 };\n");
        assert!(
            mismatch.iter().any(|e| e.starts_with("E181")),
            "errors: {mismatch:?}"
        );

        let bad_arity = type_errors(
            "enum Shape { Circle(float) }\n\
             x = match (Shape.Circle(1.0)) { Shape.Circle(a, b) => a, _ => 0 };\n",
        );
        assert!(
            bad_arity.iter().any(|e| e.starts_with("E182")),
            "errors: {bad_arity:?}"
        );

        let bad_guard = type_errors("x = 1;\ny = match (x) { 1 if (\"no\") => 1, _ => 2 };\n");
        assert!(
            bad_guard.iter().any(|e| e.starts_with("E181")),
            "errors: {bad_guard:?}"
        );
    }

    #[test]
    fn match_exhaustiveness_is_checked() {
        let bool_missing = type_errors("x : bool = true;\ny = match (x) { true => 1 };\n");
        assert!(bool_missing.iter().any(|e| e.starts_with("E184")), "errors: {bool_missing:?}");

        let bool_ok = type_errors("x : bool = true;\ny = match (x) { true => 1, false => 2 };\n");
        assert!(bool_ok.is_empty(), "errors: {bool_ok:?}");

        let option_missing = type_errors(
            "x : Option<int> = Option.Some(1);\ny = match (x) { Option.Some(v) => v };\n",
        );
        assert!(
            option_missing.iter().any(|e| e.starts_with("E184")),
            "errors: {option_missing:?}"
        );

        let enum_missing = type_errors(
            "enum Color { Red, Green }\nx : Color = Color.Red;\ny = match (x) { Color.Red => 1 };\n",
        );
        assert!(enum_missing.iter().any(|e| e.starts_with("E184")), "errors: {enum_missing:?}");

        let guarded_does_not_count = type_errors(
            "x : bool = true;\ny = match (x) { true if (x) => 1, _ => 2 };\n",
        );
        // The guarded `true` arm does not cover `true`, but `_` covers all, so exhaustive.
        assert!(guarded_does_not_count.is_empty(), "errors: {guarded_does_not_count:?}");

        let guarded_missing = type_errors(
            "x : bool = true;\ny = match (x) { true if (x) => 1, false => 2 };\n",
        );
        assert!(
            guarded_missing.iter().any(|e| e.starts_with("E184")),
            "errors: {guarded_missing:?}"
        );
    }

    #[test]
    fn enum_payload_types_are_checked() {
        let ok = type_errors(
            "enum Shape { Circle(float), Rect(float, float) }\n\
             s : Shape = Shape.Circle(2.5);\n\
             r : Shape = Shape.Rect(1.0, 2.0);\n",
        );
        assert!(ok.is_empty(), "errors: {ok:?}");
        let bad_payload = type_errors(
            "enum Shape { Circle(float) }\n\
             s : Shape = Shape.Circle(\"big\");\n",
        );
        assert!(
            bad_payload.iter().any(|e| e.starts_with("E182")),
            "errors: {bad_payload:?}"
        );
        let bad_arity = type_errors(
            "enum Shape { Circle(float) }\n\
             s : Shape = Shape.Circle(1.0, 2.0);\n",
        );
        assert!(
            bad_arity.iter().any(|e| e.starts_with("E182")),
            "errors: {bad_arity:?}"
        );
    }

    #[test]
    fn option_and_result_constructors_are_typed() {
        let ok = type_errors(
            "o : Option<int> = Option.Some(7);\n\
             n : Option<int> = Option.None;\n\
             r : Result<int, str> = Result.Ok(5);\n\
             e : Result<int, str> = Result.Err(\"bad\");\n",
        );
        assert!(ok.is_empty(), "errors: {ok:?}");
        for source in [
            "o : Option<int> = Option.Some(\"no\");\n",
            "r : Result<int, str> = Result.Ok(\"oops\");\n",
            "e : Result<int, str> = Result.Err(5);\n",
        ] {
            let errors = type_errors(source);
            assert!(
                errors.iter().any(|e| e.starts_with("E181")),
                "{source}: {errors:?}"
            );
        }
    }

    #[test]
    fn generic_function_monomorphizes_at_each_call_site() {
        let errors = type_errors(
            "fn id<T>(x : T) -> T { return x; }\n\
             a : int = id(5);\n\
             b : str = id(\"hi\");\n",
        );
        assert!(errors.is_empty(), "errors: {errors:?}");
    }

    #[test]
    fn generic_return_type_is_concrete_per_call() {
        let errors = type_errors(
            "fn id<T>(x : T) -> T { return x; }\n\
             a : list<int> = id(5);\n",
        );
        assert!(
            errors.iter().any(|e| e.starts_with("E181")),
            "errors: {errors:?}"
        );
    }

    #[test]
    fn generic_type_parameter_conflict_is_rejected() {
        let errors = type_errors(
            "fn same<T>(a : T, b : T) -> T { return a; }\n\
             y : int = same(1, \"s\");\n",
        );
        assert!(
            errors.iter().any(|e| e.starts_with("E182")),
            "errors: {errors:?}"
        );
    }

    #[test]
    fn generic_body_is_checked_with_the_instantiated_type() {
        let errors = type_errors(
            "fn only_int<T>(x : T) -> int { return x; }\n\
             y : int = only_int(\"s\");\n",
        );
        assert!(
            errors.iter().any(|e| e.starts_with("E183")),
            "errors: {errors:?}"
        );
    }

    #[test]
    fn generic_collection_element_type_is_inferred() {
        let ok = type_errors(
            "fn head<T>(xs : list<T>) -> T { return xs[0]; }\n\
             a : int = head([1, 2]);\n",
        );
        assert!(ok.is_empty(), "errors: {ok:?}");
        let bad = type_errors(
            "fn head<T>(xs : list<T>) -> T { return xs[0]; }\n\
             b : list<int> = head([1, 2]);\n",
        );
        assert!(
            bad.iter().any(|e| e.starts_with("E181")),
            "errors: {bad:?}"
        );
    }

    #[test]
    fn union_narrows_in_the_then_and_else_branches() {
        let errors = type_errors(
            "fn need_int(x : int) -> int { return x; }\n\
             fn need_str(x : str) -> str { return x; }\n\
             x : int | str = 5;\n\
             if (x သည် ကိန်း) {\n\
                 need_int(x);\n\
             } else {\n\
                 need_str(x);\n\
             }\n",
        );
        assert!(errors.is_empty(), "errors: {errors:?}");
    }

    #[test]
    fn union_with_null_narrows_after_a_null_check() {
        let errors = type_errors(
            "fn need_int(x : int) -> int { return x; }\n\
             x : int | null = null;\n\
             if (x != null) {\n\
                 need_int(x);\n\
             }\n",
        );
        assert!(errors.is_empty(), "errors: {errors:?}");
    }

    #[test]
    fn unchecked_option_argument_is_e181() {
        let errors = type_errors(
            "fn need(x : int) -> int { return x; }\n\
             o : option<int> = 5;\n\
             need(o);\n",
        );
        assert!(
            errors.iter().any(|e| e.starts_with("E181")),
            "errors: {errors:?}"
        );
    }

    #[test]
    fn and_or_conditions_narrow_each_checked_option() {
        let errors = type_errors(
            "fn need(x : int) -> int { return x; }\n\
             a : int? = 5;\n\
             b : int? = 6;\n\
             if (a != null && b != null) {\n\
                 need(a);\n\
                 need(b);\n\
             }\n\
             if (a == null || b == null) {\n\
                 print(\"missing\");\n\
             } else {\n\
                 need(a);\n\
                 need(b);\n\
             }\n",
        );
        assert!(errors.is_empty(), "errors: {errors:?}");
    }

    #[test]
    fn early_return_narrows_the_rest_of_the_function() {
        let errors = type_errors(
            "fn safe(a : int?) -> int {\n\
                 if (a == null) {\n\
                     return 0;\n\
                 }\n\
                 return a;\n\
             }\n",
        );
        assert!(errors.is_empty(), "errors: {errors:?}");
    }

    #[test]
    fn result_ok_return_and_raise_are_checked() {
        let ok = type_errors(
            "fn load(ok : bool) -> result<int, str> {\n\
                 if (!ok) {\n\
                     throw \"bad\" as LoadError;\n\
                 }\n\
                 return 42;\n\
             }\n\
             r : result<int, str> = load(true);\n",
        );
        assert!(ok.is_empty(), "errors: {ok:?}");
        let bad_return = type_errors(
            "fn bad() -> result<int, str> {\n\
                 throw \"bad\" as BadError;\n\
                 return \"oops\";\n\
             }\n",
        );
        assert!(
            bad_return.iter().any(|e| e.starts_with("E183")),
            "errors: {bad_return:?}"
        );
        let bad_raise = type_errors(
            "fn bad() -> result<int, str> {\n\
                 throw 5 as BadError;\n\
                 return 1;\n\
             }\n",
        );
        assert!(
            bad_raise.iter().any(|e| e.starts_with("E181")),
            "errors: {bad_raise:?}"
        );
        let bad_use = type_errors(
            "fn load() -> result<int, str> { return 1; }\n\
             r : result<int, str> = load();\n\
             x : int = r + 1;\n",
        );
        assert!(
            bad_use.iter().any(|e| e.starts_with("E181")),
            "errors: {bad_use:?}"
        );
    }

    #[test]
    fn union_error_without_narrowing_is_reported() {
        let errors = type_errors(
            "x : int | str = \"a\";\n\
             y : list<int> = x;\n",
        );
        assert!(
            errors.iter().any(|e| e.starts_with("E181")),
            "errors: {errors:?}"
        );
    }

    #[test]
    fn monomorphization_rewrites_calls_and_appends_specializations() {
        let source = "fn id<T>(x : T) -> T { return x; }\n\
                      a : int = id(5);\n\
                      b : str = id(\"hi\");\n";
        let tokens = crate::frontend::lexer::lex_source(source).expect("lex");
        let stmts = crate::frontend::parser::parse_source(&tokens, source).expect("parse");
        let (out, errors) = check_and_monomorphize(&stmts);
        assert!(errors.is_empty(), "errors: {errors:?}");
        let names: Vec<String> = out
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::FuncDef {
                    name,
                    type_params,
                    ..
                } if type_params.is_empty() => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(names.len(), 2, "names: {names:?}");
        assert!(names.iter().all(|name| name.starts_with("id#mono")));
        let mut calls = Vec::new();
        for stmt in &out {
            if let Stmt::EngDecl {
                value: Expr::NewObj(name, ..),
                ..
            } = stmt
            {
                calls.push(name.clone());
            }
        }
        calls.sort();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].starts_with("id#mono"));
        assert_ne!(calls[0], calls[1]);
    }
}
