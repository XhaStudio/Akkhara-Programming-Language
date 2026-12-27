//! The language's types, named once.
//!
//! The interpreter is dynamically typed: a value carries its own type and
//! nothing is checked before a program runs. This module names those types so
//! the lexer, the warnings, and a future type checker can all refer to the
//! same set, and so the spelling a program writes (`ကိန်းပြည့်`, `int`) maps
//! to exactly one `Type`.
//!
//! The model is recursive so a declaration can write a type argument
//! (`list<int>`, `dict<str, int>`, `option<str>`). The bare collection names a
//! program wrote before these exist as their element type `dynamic`.

pub(crate) mod bool;
pub(crate) mod check;
pub(crate) mod dict;
pub(crate) mod float;
pub(crate) mod func;
pub(crate) mod int;
pub(crate) mod list;
pub(crate) mod null;
pub(crate) mod object;
pub(crate) mod set;
pub(crate) mod str;
pub(crate) mod tuple;
pub(crate) mod uint;

/// One Akkhara type.
///
/// `Int` and `Uint` are separate even though the interpreter has one integer
/// value, and `Float` is separate from both: a language that writes the type
/// names in a declaration needs them distinguishable (`ကိန်းပြည့်`,
/// `ဒဿမကိန်း`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    Int,
    Uint,
    Float,
    Bool,
    Str,
    Null,
    /// An ordered sequence; the argument is its element type (`dynamic` when
    /// the program wrote the bare name `list`).
    List(Box<Type>),
    /// A fixed group of element types; empty when written as bare `tuple`.
    Tuple(Vec<Type>),
    /// Key and value types, in that order.
    Dict(Box<Type>, Box<Type>),
    /// A set of elements of the given type.
    Set(Box<Type>),
    Table,
    Object,
    /// Parameter types and the return type.
    Func(Vec<Type>, Box<Type>),
    /// A value that may be absent (`null`).
    Option(Box<Type>),
    /// A success value or an error value.
    Result(Box<Type>, Box<Type>),
    /// A value of one of several types.
    Union(Vec<Type>),
    /// A value whose type is not known until run time.
    Dynamic,
    /// A user-defined type, named by the program (for example a class).
    Named(String),
}

impl Type {
    /// The type a bare name spells, in either spelling.
    ///
    /// Both spellings are accepted because both are written in real
    /// programs; `ကိန်း` ("number") is the one name that does not map to a
    /// single type -- it covers `Int`, `Uint` and `Float`. A parameterized
    /// name is read by [`Type::parse`] instead.
    pub(crate) fn named(name: &str) -> Option<Type> {
        Some(match name {
            "ကိန်းပြည့်" | "int" => Type::Int,
            "အနုတ်လက္ခဏာမဲ့ကိန်း" | "uint" => Type::Uint,
            "ဒဿမကိန်း" | "float" => Type::Float,
            "မှန်/မှား" | "bool" => Type::Bool,
            "စာသား" | "str" | "string" => Type::Str,
            "null" | "ဗလာ" => Type::Null,
            "စာရင်း" | "list" => Type::List(Box::new(Type::Dynamic)),
            "tuple" | "အစု" => Type::Tuple(Vec::new()),
            "dict" | "အဘိဓာန်" => Type::Dict(Box::new(Type::Dynamic), Box::new(Type::Dynamic)),
            "set" | "အစုအဝေး" => Type::Set(Box::new(Type::Dynamic)),
            "table" | "ဇယား" => Type::Table,
            "object" | "အရာဝတ္ထု" => Type::Object,
            "func" | "အလုပ်" => Type::Func(Vec::new(), Box::new(Type::Dynamic)),
            "option" | "Option" => Type::Option(Box::new(Type::Dynamic)),
            "result" | "Result" => Type::Result(Box::new(Type::Dynamic), Box::new(Type::Dynamic)),
            "dynamic" => Type::Dynamic,
            _ => return None,
        })
    }

    /// Parse a written type, including type arguments and function types.
    ///
    /// `list<int>`, `dict<str, int>`, `option<str>`, `result<int, str>`,
    /// `tuple<int, str>`, `fn(int, str) -> bool` and a user-defined name such
    /// as `Point` are accepted. The bare names are the same as [`Type::named`].
    #[allow(dead_code)]
    pub(crate) fn parse(text: &str) -> Result<Type, String> {
        let s = text.trim();
        if s.is_empty() {
            return Err("empty type name".to_string());
        }
        // Union type: `int | str`.
        if s.contains('|') {
            let mut types = Vec::new();
            for part in s.split('|') {
                types.push(Type::parse(part.trim())?);
            }
            return Ok(Type::Union(types));
        }
        // Function type: `fn(<params>) -> <return>`, `func(...)`, or the
        // Myanmar spelling `အလုပ်(...)`.
        for prefix in ["fn(", "func(", "အလုပ်("] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let close = matching_paren(rest)
                    .ok_or_else(|| format!("unclosed parameter list in type \"{}\"", s))?;
                let params_text = &rest[..close];
                let after = rest[close + 1..].trim();
                let ret_text = after
                    .strip_prefix("->")
                    .ok_or_else(|| format!("missing `->` in function type \"{}\"", s))?
                    .trim();
                let mut params = Vec::new();
                if !params_text.trim().is_empty() {
                    for part in split_top_level_type_parts(params_text)? {
                        params.push(Type::parse(part)?);
                    }
                }
                let ret = Type::parse(ret_text)?;
                return Ok(Type::Func(params, Box::new(ret)));
            }
        }
        // Generic spelling: `<base><<arg>, ...>`.
        if let Some(open) = s.find('<') {
            if !s.ends_with('>') {
                return Err(format!("unclosed type arguments in \"{}\"", s));
            }
            let base = s[..open].trim();
            let inner = &s[open + 1..s.len() - 1];
            let mut args = Vec::new();
            if !inner.trim().is_empty() {
                for part in split_top_level_type_parts(inner)? {
                    args.push(Type::parse(part)?);
                }
            }
            return Type::apply_generic(base, args, s);
        }
        if s == "ကိန်း" {
            return Err("\"ကိန်း\" is not one exact type".to_string());
        }
        if let Some(ty) = Type::named(s) {
            return Ok(ty);
        }
        if s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '/')
        {
            return Ok(Type::Named(s.to_string()));
        }
        Err(format!("unknown type \"{}\"", s))
    }

    /// Apply the type arguments written between `<` and `>` to `base`.
    fn apply_generic(base: &str, args: Vec<Type>, full: &str) -> Result<Type, String> {
        let one = |args: Vec<Type>| -> Result<Type, String> {
            match args.as_slice() {
                [only] => Ok(only.clone()),
                _ => Err(format!("`{}` takes one type argument in \"{}\"", base, full)),
            }
        };
        let two = |args: Vec<Type>| -> Result<(Type, Type), String> {
            match args.as_slice() {
                [first, second] => Ok((first.clone(), second.clone())),
                _ => Err(format!("`{}` takes two type arguments in \"{}\"", base, full)),
            }
        };
        match base {
            "စာရင်း" | "list" => Ok(Type::List(Box::new(one(args)?))),
            "အစုအဝေး" | "set" => Ok(Type::Set(Box::new(one(args)?))),
            "အဘိဓာန်" | "dict" => {
                let (key, value) = two(args)?;
                Ok(Type::Dict(Box::new(key), Box::new(value)))
            }
            "အစု" | "tuple" => Ok(Type::Tuple(args)),
            "option" | "Option" => Ok(Type::Option(Box::new(one(args)?))),
            "result" | "Result" => {
                let (ok, err) = two(args)?;
                Ok(Type::Result(Box::new(ok), Box::new(err)))
            }
            _ => Err(format!("`{}` does not take type arguments in \"{}\"", base, full)),
        }
    }

    /// The Myanmar spelling, as a program writes it.
    pub(crate) fn name_mm(&self) -> String {
        match self {
            Type::Int => "ကိန်းပြည့်".to_string(),
            Type::Uint => "အနုတ်လက္ခဏာမဲ့ကိန်း".to_string(),
            Type::Float => "ဒဿမကိန်း".to_string(),
            Type::Bool => "မှန်/မှား".to_string(),
            Type::Str => "စာသား".to_string(),
            Type::Null => "ဗလာ".to_string(),
            Type::List(inner) => format!("စာရင်း<{}>", inner.name_mm()),
            Type::Tuple(items) => format!("အစု<{}>", join_types_mm(items)),
            Type::Dict(key, value) => {
                format!("အဘိဓာန်<{}, {}>", key.name_mm(), value.name_mm())
            }
            Type::Set(inner) => format!("အစုအဝေး<{}>", inner.name_mm()),
            Type::Table => "ဇယား".to_string(),
            Type::Object => "အရာဝတ္ထု".to_string(),
            Type::Func(params, ret) => {
                format!("အလုပ်({}) -> {}", join_types_mm(params), ret.name_mm())
            }
            Type::Option(inner) => format!("option<{}>", inner.name_mm()),
            Type::Result(ok, err) => format!("result<{}, {}>", ok.name_mm(), err.name_mm()),
            Type::Union(items) => items.iter().map(|t| t.name_mm()).collect::<Vec<_>>().join(" | "),
            Type::Dynamic => "dynamic".to_string(),
            Type::Named(name) => name.clone(),
        }
    }

    /// The English spelling, as a declaration writes it (`int`, `float`, ...).
    pub(crate) fn name_en(&self) -> String {
        match self {
            Type::Int => "int".to_string(),
            Type::Uint => "uint".to_string(),
            Type::Float => "float".to_string(),
            Type::Bool => "bool".to_string(),
            Type::Str => "str".to_string(),
            Type::Null => "null".to_string(),
            Type::List(inner) => format!("list<{}>", inner.name_en()),
            Type::Tuple(items) => format!("tuple<{}>", join_types_en(items)),
            Type::Dict(key, value) => format!("dict<{}, {}>", key.name_en(), value.name_en()),
            Type::Set(inner) => format!("set<{}>", inner.name_en()),
            Type::Table => "table".to_string(),
            Type::Object => "object".to_string(),
            Type::Func(params, ret) => format!("fn({}) -> {}", join_types_en(params), ret.name_en()),
            Type::Option(inner) => format!("option<{}>", inner.name_en()),
            Type::Result(ok, err) => format!("result<{}, {}>", ok.name_en(), err.name_en()),
            Type::Union(items) => items.iter().map(|t| t.name_en()).collect::<Vec<_>>().join(" | "),
            Type::Dynamic => "dynamic".to_string(),
            Type::Named(name) => name.clone(),
        }
    }

    /// Every type form, in a stable order for lookup tables and tests.
    pub(crate) fn all() -> Vec<Type> {
        vec![
            Type::Int,
            Type::Uint,
            Type::Float,
            Type::Bool,
            Type::Str,
            Type::Null,
            Type::List(Box::new(Type::Int)),
            Type::Tuple(vec![Type::Int, Type::Str]),
            Type::Dict(Box::new(Type::Str), Box::new(Type::Int)),
            Type::Set(Box::new(Type::Str)),
            Type::Table,
            Type::Object,
            Type::Func(vec![Type::Int], Box::new(Type::Str)),
            Type::Option(Box::new(Type::Int)),
            Type::Result(Box::new(Type::Int), Box::new(Type::Str)),
            Type::Dynamic,
            Type::Named("Point".to_string()),
        ]
    }
}

fn join_types_mm(items: &[Type]) -> String {
    items
        .iter()
        .map(Type::name_mm)
        .collect::<Vec<_>>()
        .join(", ")
}

fn join_types_en(items: &[Type]) -> String {
    items
        .iter()
        .map(Type::name_en)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Split a type-argument list on its top-level commas (angle brackets nest).
fn split_top_level_type_parts(text: &str) -> Result<Vec<&str>, String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth < 0 {
                    return Err(format!("unmatched `>` in type \"{}\"", text));
                }
            }
            ',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("unclosed `<` in type \"{}\"", text));
    }
    let tail = text[start..].trim();
    if !tail.is_empty() || !parts.is_empty() {
        parts.push(tail);
    }
    if parts.iter().any(|part| part.is_empty()) {
        return Err(format!("empty type argument in \"{}\"", text));
    }
    Ok(parts)
}

fn matching_paren(text: &str) -> Option<usize> {
    // The opening paren was already stripped by the caller, so a `)` at
    // depth 0 closes the list.
    let mut depth = 0i32;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    return Some(index);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_round_trips_through_both_spellings() {
        for kind in Type::all() {
            assert_eq!(Type::parse(&kind.name_mm()).as_ref(), Ok(&kind));
            assert_eq!(Type::parse(&kind.name_en()).as_ref(), Ok(&kind));
        }
    }

    #[test]
    fn build_in_names_keep_their_old_simple_meaning() {
        assert_eq!(Type::named("int"), Some(Type::Int));
        assert_eq!(Type::named("float"), Some(Type::Float));
        assert_eq!(Type::named("str"), Some(Type::Str));
        assert_eq!(Type::named("bool"), Some(Type::Bool));
        assert_eq!(Type::named("list"), Some(Type::List(Box::new(Type::Dynamic))));
        assert_eq!(
            Type::named("dict"),
            Some(Type::Dict(Box::new(Type::Dynamic), Box::new(Type::Dynamic)))
        );
        assert_eq!(Type::named("set"), Some(Type::Set(Box::new(Type::Dynamic))));
        assert_eq!(Type::named("null"), Some(Type::Null));
        assert_eq!(
            Type::named("func"),
            Some(Type::Func(Vec::new(), Box::new(Type::Dynamic)))
        );
        assert_eq!(Type::named("object"), Some(Type::Object));
        assert_eq!(Type::named("uint"), Some(Type::Uint));
        assert_eq!(Type::named("table"), Some(Type::Table));
    }

    #[test]
    fn generic_annotations_parse_in_english_and_myanmar() {
        assert_eq!(
            Type::parse("list<int>"),
            Ok(Type::List(Box::new(Type::Int)))
        );
        assert_eq!(
            Type::parse("စာရင်း<ကိန်းပြည့်>"),
            Ok(Type::List(Box::new(Type::Int)))
        );
        assert_eq!(
            Type::parse("dict<str, list<int>>"),
            Ok(Type::Dict(
                Box::new(Type::Str),
                Box::new(Type::List(Box::new(Type::Int)))
            ))
        );
        assert_eq!(
            Type::parse("option<str>"),
            Ok(Type::Option(Box::new(Type::Str)))
        );
        assert_eq!(
            Type::parse("result<int, str>"),
            Ok(Type::Result(Box::new(Type::Int), Box::new(Type::Str)))
        );
        assert_eq!(
            Type::parse("tuple<int, str>"),
            Ok(Type::Tuple(vec![Type::Int, Type::Str]))
        );
        assert_eq!(
            Type::parse("fn(int, str) -> bool"),
            Ok(Type::Func(
                vec![Type::Int, Type::Str],
                Box::new(Type::Bool)
            ))
        );
    }

    #[test]
    fn a_user_defined_type_is_a_named_type() {
        assert_eq!(Type::parse("Point"), Ok(Type::Named("Point".to_string())));
        assert_eq!(
            Type::parse("Point<number>"),
            Err("`Point` does not take type arguments in \"Point<number>\"".to_string())
        );
    }

    #[test]
    fn bad_generic_arity_is_rejected() {
        assert!(Type::parse("list<>").is_err());
        assert!(Type::parse("list<int, str>").is_err());
        assert!(Type::parse("dict<str>").is_err());
        assert!(Type::parse("list<int").is_err());
        assert!(Type::parse("").is_err());
    }

    #[test]
    fn an_unknown_bare_name_is_not_a_type() {
        assert_eq!(Type::named(""), None);
        assert_eq!(Type::named("ကိန်း"), None);
        assert_eq!(Type::named("integer"), None);
    }
}
